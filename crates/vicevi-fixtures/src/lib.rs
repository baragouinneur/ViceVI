//! Zero-copyright synthetic GTA VI game directory generator.
//!
//! Generates freshly synthesized keys, a minimal PE64 executable carrying `VICEVI_KEYMAT_V1`,
//! encrypted + RSA-2048-signed RPF9 archives (including nested `.rpf`, resources with 16 zero lead
//! bytes, chunked files, raw deflate, textures, PSIN, RBF0, 0DRP text table, drawable, and AWC).

use flate2::write::DeflateEncoder;
use flate2::Compression;
use rsa::pkcs8::EncodePublicKey;
use rsa::PrivateKey;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use thiserror::Error;
use vicevi_assets::audio::awc::{CODEC_OPUS, CODEC_PCM16};
use vicevi_assets::audio::AwcContainer;
use vicevi_assets::metadata::gxt::TextTable;
use vicevi_assets::metadata::psin::PsinContainer;
use vicevi_assets::metadata::rbf0::xml_to_rbf0;
use vicevi_assets::model::collision::{build_synthetic_bounds_zbd, build_synthetic_vehicle_zbn};
use vicevi_assets::model::drawable::build_synthetic_zdr;
use vicevi_assets::model::fragment::{
    build_synthetic_vehicle_zft, build_synthetic_wheel_zdr, SyntheticWheelStyle,
};
use vicevi_assets::texture::codec::{gfx10_mip_chain, retile_level};
use vicevi_assets::texture::ttpf::TtpfStore;
use vicevi_assets::texture::ztd::ZtdDictionary;
use vicevi_crypto::exe_scanner::{encode_synthetic_manifest, DiscoveredKeyMaterial};
use vicevi_crypto::{KeyBlob, MemoryKeyProvider, TableSet, TOC_KEY_ALT, TOC_KEY_DEFAULT};
use vicevi_rpf9::{
    build_rpf9_bytes, encode_chunks, encode_resource_payload, joaat, name64, RebuildCryptoOptions,
    WriteItem,
};

#[derive(Debug, Error)]
pub enum FixtureError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("RPF9 error: {0}")]
    Rpf(#[from] vicevi_rpf9::RpfError),
    #[error("asset error: {0}")]
    Asset(#[from] vicevi_assets::AssetError),
    #[error("crypto error: {0}")]
    Crypto(#[from] vicevi_crypto::CryptoError),
}

pub type FixtureResult<T> = Result<T, FixtureError>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedFixtures {
    pub root_dir: PathBuf,
    pub exe_path: PathBuf,
    pub dictionary_path: PathBuf,
    pub archives: Vec<String>,
}

/// Synthetic entry names written into `vicevi_demo_names.txt`.
pub const SYNTHETIC_NAMES: &[&str] = &[
    "data/version.txt",
    "data/handling.meta",
    "data/readme_deflated.txt",
    "nested/sub_archive",
    "sub/greeting.txt",
    "meta/demo_config",
    "meta/ui_config",
    "lang/american_demo",
    "raw/unknown_blob.bin",
    "textures/demo_checker",
    "models/demo_pyramid",
    "models/demo_bounds",
    "audio/demo_tone.awc",
    "audio/demo_opus.awc",
    "audio/demo_bank.awc",
    "vehicles/vice_gt",
    "vehicles/vice_gt_hi",
    "vehicles/vehshare",
    "vehicles/wheel_sport",
    "vehicles/wheel_deepdish",
    "vehicles/handling.meta",
];

/// Generate a complete minimal PE64 binary carrying the synthetic key manifest.
fn build_synthetic_pe64(manifest: &[u8]) -> Vec<u8> {
    let hdr_size = 0x200usize;
    let sec_len = manifest.len().next_multiple_of(0x200);
    let mut out = vec![0u8; hdr_size + sec_len];
    out[0..2].copy_from_slice(b"MZ");
    let pe_off = 0x80usize;
    out[0x3C..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
    out[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
    out[pe_off + 4..pe_off + 6].copy_from_slice(&0x8664u16.to_le_bytes()); // x64
    out[pe_off + 6..pe_off + 8].copy_from_slice(&1u16.to_le_bytes()); // 1 section
    let opt_size = 0xF0u16;
    out[pe_off + 20..pe_off + 22].copy_from_slice(&opt_size.to_le_bytes());
    let opt_off = pe_off + 24;
    out[opt_off..opt_off + 2].copy_from_slice(&0x020Bu16.to_le_bytes()); // PE32+
    out[opt_off + 24..opt_off + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes()); // ImageBase

    // 1 section header (.vkey)
    let sec = opt_off + opt_size as usize;
    out[sec..sec + 5].copy_from_slice(b".vkey");
    out[sec + 8..sec + 12].copy_from_slice(&(manifest.len() as u32).to_le_bytes());
    out[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes()); // VirtualAddress
    out[sec + 16..sec + 20].copy_from_slice(&(sec_len as u32).to_le_bytes()); // SizeOfRawData
    out[sec + 20..sec + 24].copy_from_slice(&(hdr_size as u32).to_le_bytes()); // PointerToRawData

    out[hdr_size..hdr_size + manifest.len()].copy_from_slice(manifest);
    out
}

/// Generate a complete zero-copyright synthetic GTA VI directory at `out_dir`.
pub fn generate_synthetic_game_dir(out_dir: &Path) -> FixtureResult<GeneratedFixtures> {
    fs::create_dir_all(out_dir.join("data/ttdb"))?;

    // Fresh ephemeral AES-256 test keys & RSA-2048 signing keypair (zero copyrighted constants).
    let outer_key = [0x11u8; 32];
    let inner_key = [0x22u8; 32];
    let outer_iv = [0x33u8; 16];
    let inner_iv = [0x44u8; 16];
    const INNER_KEY_ID: u32 = 0x1000_0002;

    let mut rng = rand::rng();
    let priv_key = PrivateKey::new(&mut rng, 2048)
        .map_err(|e| vicevi_crypto::CryptoError::InvalidRsaKey(e.to_string()))?;
    let pub_der = priv_key
        .to_public_key()
        .to_public_key_der()
        .map_err(|e| vicevi_crypto::CryptoError::InvalidRsaKey(e.to_string()))?
        .as_bytes()
        .to_vec();

    let mut decrypt_keys = HashMap::new();
    let mut encrypt_keys = HashMap::new();
    for (id, raw) in [
        (TOC_KEY_DEFAULT, &outer_key),
        (TOC_KEY_ALT, &outer_key),
        (INNER_KEY_ID, &inner_key),
    ] {
        decrypt_keys.insert(id, KeyBlob::from_standard_aes256_decrypt(raw));
        encrypt_keys.insert(id, KeyBlob::from_standard_aes256_encrypt(raw));
    }
    let mut toc_ivs = HashMap::new();
    toc_ivs.insert(4u8, outer_iv);
    toc_ivs.insert(1u8, outer_iv);
    let mut rsa_public_keys_der = HashMap::new();
    rsa_public_keys_der.insert(1u32, pub_der);

    let keymat = DiscoveredKeyMaterial {
        exe_sha256: String::new(),
        image_base: 0x1_4000_0000,
        decrypt_tables: Some(TableSet::standard_decrypt()),
        encrypt_tables: Some(TableSet::standard_encrypt()),
        decrypt_keys,
        encrypt_keys,
        toc_ivs,
        rsa_public_keys_der,
        candidate_table_sets: Vec::new(),
        rdata_bytes: None,
    };
    let exe_bytes = build_synthetic_pe64(&encode_synthetic_manifest(&keymat));
    let exe_path = out_dir.join("game_scarlett_master.exe");
    fs::write(&exe_path, exe_bytes)?;

    let keys = MemoryKeyProvider::from_discovered("synthetic", keymat);
    let crypto_opts = RebuildCryptoOptions {
        encrypt_toc: true,
        reencrypt_ctr: false,
        outer_iv,
        chunk1_key_id: INNER_KEY_ID,
        chunk1_iv: inner_iv,
        rsa_private_key: Some(&priv_key),
    };

    // --- 1. common.rpf (encrypted + signed, chunked files, raw deflate, nested RPF9) ---
    let sub_item = raw_item(
        "sub/greeting.txt",
        0xFF,
        b"Hello from nested synthetic RPF9!\n",
        false,
    );
    let nested_bytes = build_rpf9_bytes(0x9001, 0x7A00, vec![sub_item], &keys, None)?;
    let nested_item = WriteItem {
        name64: name64("nested/sub_archive"),
        joaat: None,
        type_id: 0, // rpf
        deflate_flag: 0,
        is_resource: false,
        virtual_word: None,
        physical_word: None,
        decoded_size: nested_bytes.len() as u64,
        stored_bytes: pad16(nested_bytes),
        chunk_format: None,
        chunks: Vec::new(),
    };

    let version_payload = b"1.0.2.1-synthetic\n";
    let (v_stored, v_chunks) = encode_chunks(version_payload, 3, 0x1_0000)?;
    let version_item = WriteItem {
        name64: name64("data/version.txt"),
        joaat: Some(joaat(b"data/version.txt")),
        type_id: 0xFF,
        deflate_flag: 0,
        is_resource: false,
        virtual_word: None,
        physical_word: None,
        decoded_size: version_payload.len() as u64,
        stored_bytes: v_stored,
        chunk_format: Some(3),
        chunks: v_chunks,
    };

    let handling_xml = br#"<?xml version="1.0" encoding="utf-8"?>
<CHandlingDataMgr>
  <HandlingData>
    <Item>
      <handlingName>VICE_DEMO</handlingName>
      <fMass value="1450.000000" />
      <fInitialDriveMaxFlatVel value="155.000000" />
    </Item>
  </HandlingData>
</CHandlingDataMgr>
"#;
    let (h_stored, h_chunks) = encode_chunks(handling_xml, 3, 0x1_0000)?;
    let handling_item = WriteItem {
        name64: name64("data/handling.meta"),
        joaat: Some(joaat(b"data/handling.meta")),
        type_id: 0xFF,
        deflate_flag: 0,
        is_resource: false,
        virtual_word: None,
        physical_word: None,
        decoded_size: handling_xml.len() as u64,
        stored_bytes: h_stored,
        chunk_format: Some(3),
        chunks: h_chunks,
    };

    let readme_plain = b"ViceVI synthetic raw-deflate payload! ViceVI synthetic raw-deflate payload! ViceVI synthetic raw-deflate payload!\n";
    let mut def_enc = DeflateEncoder::new(Vec::new(), Compression::best());
    def_enc.write_all(readme_plain)?;
    let deflated = def_enc.finish()?;
    let readme_item = WriteItem {
        name64: name64("data/readme_deflated.txt"),
        joaat: Some(joaat(b"data/readme_deflated.txt")),
        type_id: 0xFF,
        deflate_flag: 1,
        is_resource: false,
        virtual_word: None,
        physical_word: None,
        decoded_size: readme_plain.len() as u64,
        stored_bytes: pad16(deflated),
        chunk_format: None,
        chunks: Vec::new(),
    };

    let common_bytes = build_rpf9_bytes(
        0x1001,
        0x7A00,
        vec![version_item, handling_item, readme_item, nested_item],
        &keys,
        Some(&crypto_opts),
    )?;
    fs::write(out_dir.join("common.rpf"), common_bytes)?;

    // --- 2. data.rpf (PSIN DOM, RBF0, 0DRP text table, unknown binary) ---
    let psin_bytes = PsinContainer::build_synthetic_dom(
        joaat(b"DemoRoot"),
        &[
            (joaat(b"enabled"), 1, 4),
            (joaat(b"speed"), 42.5f32.to_bits(), 2),
            (joaat(b"count"), 7, 3),
        ],
        &[[1.0, 2.0, 3.0]],
        &[0xDEAD_BEEF_CAFE_BABEu64],
    );
    let rbf0_bytes = xml_to_rbf0(
        r#"<rbf version="1"><UiConfig active="bool:true" scale="float:1.25"><Label>ViceVI Demo</Label></UiConfig></rbf>"#,
    )?;
    let mut text_tbl = TextTable {
        groups: 1,
        string_pages: 1,
        entries: Vec::new(),
    };
    text_tbl.set_label("HELLO_MSG", "Welcome to ViceVI!".into());
    text_tbl.set_label("QUIT_BTN", "Exit".into());
    let gxt_virt = text_tbl.to_bytes()?;
    let gxt_item = resource_item("lang/american_demo", 111, &gxt_virt, &[], true)?;
    let unknown_blob = vec![
        0xDEu8, 0xAD, 0x00, 0xFF, 0x77, 0x88, 0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0, 0x11,
        0x22,
    ];

    let data_bytes = build_rpf9_bytes(
        0x1002,
        0x7A00,
        vec![
            raw_item("meta/demo_config", 11, &psin_bytes, true),
            raw_item("meta/ui_config", 11, &rbf0_bytes, true),
            gxt_item,
            raw_item("raw/unknown_blob.bin", 0xFF, &unknown_blob, true),
        ],
        &keys,
        Some(&crypto_opts),
    )?;
    fs::write(out_dir.join("data.rpf"), data_bytes)?;

    // --- 3. textures.rpf (.ztd texture dictionary) + loose data/ttdb/demo.ttpf ---
    let (w, h) = (32u32, 32u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let off = ((y * w + x) * 4) as usize;
            let checker = ((x / 4) + (y / 4)) % 2 == 0;
            if checker {
                rgba[off..off + 4].copy_from_slice(&[255, 80, 180, 255]); // Vice neon pink
            } else {
                rgba[off..off + 4].copy_from_slice(&[30, 200, 220, 255]); // Vice cyan
            }
        }
    }
    let (ztd_virt, ztd_phys) =
        ZtdDictionary::build_synthetic("demo_checker", w as u16, h as u16, 28, &rgba)?;
    let ztd_item = resource_item("textures/demo_checker", 5, &ztd_virt, &ztd_phys, false)?;
    let textures_bytes =
        build_rpf9_bytes(0x1003, 0x7A00, vec![ztd_item], &keys, Some(&crypto_opts))?;
    fs::write(out_dir.join("textures.rpf"), textures_bytes)?;

    let (places, total_sz) = gfx10_mip_chain(28, w, h, 1, false, 0)?;
    let mut tiled = vec![0u8; total_sz as usize];
    retile_level(&rgba, &mut tiled, &places[0], 28, false)?;
    let ttpf_bytes =
        TtpfStore::build_stored_store(&[(name64("demo_checker"), w, h, 1, 28, tiled)])?;
    fs::write(out_dir.join("data/ttdb/demo.ttpf"), ttpf_bytes)?;

    // --- 4. models.rpf (.zdr synthetic pyramid + .zbd collision dictionary) ---
    let (zdr_virt, zdr_phys) = build_synthetic_zdr("demo_pyramid");
    let zdr_item = resource_item("models/demo_pyramid", 2, &zdr_virt, &zdr_phys, false)?;
    let (zbd_virt, zbd_phys) = build_synthetic_bounds_zbd();
    let zbd_item = resource_item("models/demo_bounds", 7, &zbd_virt, &zbd_phys, false)?;
    let models_bytes = build_rpf9_bytes(
        0x1004,
        0x7A00,
        vec![zdr_item, zbd_item],
        &keys,
        Some(&crypto_opts),
    )?;
    fs::write(out_dir.join("models.rpf"), models_bytes)?;

    // --- 5. audio.rpf (AWC PCM16 + Opus streams + multi-stream bank) ---
    let sample_rate = 48000u32;
    let samples: Vec<i16> = (0..4800)
        .map(|i| {
            let t = i as f32 / sample_rate as f32;
            ((t * 440.0 * std::f32::consts::TAU).sin() * 12000.0) as i16
        })
        .collect();
    let samples_hi: Vec<i16> = (0..4800)
        .map(|i| {
            let t = i as f32 / sample_rate as f32;
            ((t * 660.0 * std::f32::consts::TAU).sin() * 10000.0) as i16
        })
        .collect();
    let awc_pcm = AwcContainer::build_synthetic_pcm(101, 48000, &samples);
    let awc_opus = AwcContainer::build_synthetic_opus(202, &samples)?;
    let awc_bank = AwcContainer::build_synthetic_bank(&[
        (301, CODEC_PCM16, 48000, &samples),
        (302, CODEC_PCM16, 48000, &samples_hi),
        (303, CODEC_OPUS, 48000, &samples),
    ])?;
    let audio_bytes = build_rpf9_bytes(
        0x1005,
        0x7A00,
        vec![
            raw_item("audio/demo_tone.awc", 0xFF, &awc_pcm, true),
            raw_item("audio/demo_opus.awc", 0xFF, &awc_opus, true),
            raw_item("audio/demo_bank.awc", 0xFF, &awc_bank, true),
        ],
        &keys,
        Some(&crypto_opts),
    )?;
    fs::write(out_dir.join("audio.rpf"), audio_bytes)?;

    // --- 5b. vehicles.rpf (articulated .zft vehicle, _hi.zft, BC7/BC5/BC4 .ztd, vehshare.ztd, 2 rims) ---
    let (vw, vh) = (64usize, 64usize);
    let mut body_rgba = vec![0u8; vw * vh * 4];
    let mut liv1_rgba = vec![0u8; vw * vh * 4];
    let mut liv2_rgba = vec![0u8; vw * vh * 4];
    let mut norm_rgba = vec![0u8; vw * vh * 4];
    let mut rough_rgba = vec![0u8; vw * vh * 4];
    let mut tire_rgba = vec![0u8; vw * vh * 4];
    let mut carbon_rgba = vec![0u8; vw * vh * 4];
    for y in 0..vh {
        for x in 0..vw {
            let o = (y * vw + x) * 4;
            // Subtle metallic panel texture for body
            let seam = x == 0 || y == 0 || x == 32 || y == 32;
            let shade: u8 = if seam {
                165
            } else {
                218u8.saturating_add(((x ^ y) & 7) as u8 * 2)
            };
            body_rgba[o..o + 4].copy_from_slice(&[shade, shade, shade.saturating_add(4), 255]);

            // Livery 1: Vice neon pink & cyan twin racing stripes (transparent background)
            if (18..=26).contains(&x) {
                liv1_rgba[o..o + 4].copy_from_slice(&[255, 58, 178, 238]);
            } else if (36..=44).contains(&x) {
                liv1_rgba[o..o + 4].copy_from_slice(&[28, 224, 240, 238]);
            } else if (28..=34).contains(&x) && (22..=40).contains(&y) && ((x + y) % 4 < 2) {
                liv1_rgba[o..o + 4].copy_from_slice(&[245, 245, 250, 230]);
            }

            // Livery 2: Sunset gold & midnight wave stripe
            let wave = ((x as f32 * 0.16).sin() * 6.0) as isize + 32;
            let dy = (y as isize - wave).abs();
            if dy <= 5 {
                liv2_rgba[o..o + 4].copy_from_slice(&[255, 180, 48, 235]);
            } else if dy <= 9 {
                liv2_rgba[o..o + 4].copy_from_slice(&[138, 46, 226, 215]);
            }

            // BC5 tangent-space normal map with panel seam bevels
            let nx: u8 = if x == 31 {
                96
            } else if x == 33 {
                160
            } else {
                128
            };
            let ny: u8 = if y == 31 {
                96
            } else if y == 33 {
                160
            } else {
                128
            };
            norm_rgba[o..o + 4].copy_from_slice(&[nx, ny, 255, 255]);

            // BC4 roughness (low clearcoat on panels, higher in seams)
            let rv: u8 = if seam {
                190
            } else {
                52 + ((x * 3 + y) % 24) as u8
            };
            rough_rgba[o..o + 4].copy_from_slice(&[rv, rv, rv, 255]);

            // Tire tread (dark rubber with grooves)
            let groove = (x % 8 < 2) || ((y + x / 8 * 4) % 12 < 2);
            let tv: u8 = if groove { 18 } else { 44 };
            tire_rgba[o..o + 4].copy_from_slice(&[tv, tv, tv + 2, 255]);

            // Carbon weave
            let weave = ((x / 2 + y / 2) % 2) == 0;
            let cv: u8 = if weave { 32 } else { 62 };
            carbon_rgba[o..o + 4].copy_from_slice(&[cv, cv, cv + 4, 255]);
        }
    }

    let (v_ztd_virt, v_ztd_phys) = ZtdDictionary::build_multi_synthetic(&[
        ("vice_gt_body", vw as u16, vh as u16, 98, &body_rgba), // BC7
        ("vice_gt_livery_1", vw as u16, vh as u16, 98, &liv1_rgba), // BC7
        ("vice_gt_livery_2", vw as u16, vh as u16, 98, &liv2_rgba), // BC7
        ("vice_gt_normal", vw as u16, vh as u16, 83, &norm_rgba), // BC5
        ("vice_gt_rough", vw as u16, vh as u16, 80, &rough_rgba), // BC4
    ])?;
    let (vs_ztd_virt, vs_ztd_phys) = ZtdDictionary::build_multi_synthetic(&[
        ("vehshare_tire", vw as u16, vh as u16, 98, &tire_rgba),
        ("vehshare_carbon", vw as u16, vh as u16, 98, &carbon_rgba),
    ])?;
    let (v_zft_virt, v_zft_phys) = build_synthetic_vehicle_zft("vice_gt", false);
    let (v_hi_virt, v_hi_phys) = build_synthetic_vehicle_zft("vice_gt_hi", true);
    let (ws_virt, ws_phys) =
        build_synthetic_wheel_zdr("wheel_sport", SyntheticWheelStyle::Sport5Spoke);
    let (wd_virt, wd_phys) =
        build_synthetic_wheel_zdr("wheel_deepdish", SyntheticWheelStyle::DeepDishRetro);

    let vice_gt_handling = br#"<?xml version="1.0" encoding="utf-8"?>
<CHandlingDataMgr>
  <HandlingData>
    <Item>
      <handlingName>VICE_GT</handlingName>
      <fMass value="1320.000000" />
      <fInitialDriveMaxFlatVel value="182.000000" />
      <fInitialDragCoeff value="3.400000" />
      <fDriveBiasFront value="0.250000" />
    </Item>
  </HandlingData>
</CHandlingDataMgr>
"#;
    let (vgh_stored, vgh_chunks) = encode_chunks(vice_gt_handling, 3, 0x1_0000)?;
    let vgh_item = WriteItem {
        name64: name64("vehicles/handling.meta"),
        joaat: Some(joaat(b"vehicles/handling.meta")),
        type_id: 0xFF,
        deflate_flag: 0,
        is_resource: false,
        virtual_word: None,
        physical_word: None,
        decoded_size: vice_gt_handling.len() as u64,
        stored_bytes: vgh_stored,
        chunk_format: Some(3),
        chunks: vgh_chunks,
    };

    let (v_zbn_virt, v_zbn_phys) = build_synthetic_vehicle_zbn();
    let vehicles_bytes = build_rpf9_bytes(
        0x1006,
        0x7A00,
        vec![
            resource_item("vehicles/vice_gt", 3, &v_zft_virt, &v_zft_phys, false)?,
            resource_item("vehicles/vice_gt_hi", 3, &v_hi_virt, &v_hi_phys, false)?,
            resource_item("vehicles/vice_gt", 5, &v_ztd_virt, &v_ztd_phys, false)?,
            resource_item("vehicles/vice_gt", 6, &v_zbn_virt, &v_zbn_phys, false)?,
            resource_item("vehicles/vehshare", 5, &vs_ztd_virt, &vs_ztd_phys, false)?,
            resource_item("vehicles/wheel_sport", 2, &ws_virt, &ws_phys, false)?,
            resource_item("vehicles/wheel_deepdish", 2, &wd_virt, &wd_phys, false)?,
            vgh_item,
        ],
        &keys,
        Some(&crypto_opts),
    )?;
    fs::write(out_dir.join("vehicles.rpf"), vehicles_bytes)?;

    // --- 6. Synthetic name dictionary ---
    let dict_path = out_dir.join("vicevi_demo_names.txt");
    fs::write(&dict_path, SYNTHETIC_NAMES.join("\n") + "\n")?;

    // --- 7. Synthetic loose non-archive files (v0.6.0 Explorer) ---
    fs::create_dir_all(out_dir.join("config"))?;
    fs::create_dir_all(out_dir.join("videos"))?;
    fs::write(
        out_dir.join("config/startup.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- PSIN local harvester tokens: DemoRoot enabled speed count -->\n<StartupConfig>\n  <WindowTitle>ViceVI Dev Sandbox</WindowTitle>\n  <TargetFps>60</TargetFps>\n  <Language>auto</Language>\n  <DemoRoot enabled=\"true\" speed=\"42.5\" count=\"7\" />\n</StartupConfig>\n",
    )?;
    fs::write(
        out_dir.join("config/graphics.json"),
        "{\n  \"preset\": \"high\",\n  \"hdr\": true,\n  \"anisotropic_filtering\": 16,\n  \"ray_tracing\": false\n}\n",
    )?;
    let mut bk2 = vec![0u8; 48];
    bk2[0..4].copy_from_slice(b"KB2j");
    bk2[4..8].copy_from_slice(&40u32.to_le_bytes());
    bk2[8..12].copy_from_slice(&120u32.to_le_bytes());
    bk2[20..24].copy_from_slice(&1920u32.to_le_bytes());
    bk2[24..28].copy_from_slice(&1080u32.to_le_bytes());
    bk2[28..32].copy_from_slice(&60u32.to_le_bytes());
    bk2[32..36].copy_from_slice(&1u32.to_le_bytes());
    bk2[40..44].copy_from_slice(&2u32.to_le_bytes());
    fs::write(out_dir.join("videos/intro_demo.bk2"), &bk2)?;

    Ok(GeneratedFixtures {
        root_dir: out_dir.to_path_buf(),
        exe_path,
        dictionary_path: dict_path,
        archives: vec![
            "common.rpf".into(),
            "data.rpf".into(),
            "textures.rpf".into(),
            "models.rpf".into(),
            "audio.rpf".into(),
            "vehicles.rpf".into(),
        ],
    })
}

fn pad16(mut b: Vec<u8>) -> Vec<u8> {
    let rem = b.len() % 16;
    if rem != 0 {
        b.resize(b.len() + (16 - rem), 0);
    }
    b
}

fn raw_item(name: &str, type_id: u8, payload: &[u8], with_joaat: bool) -> WriteItem {
    WriteItem {
        name64: name64(name),
        joaat: with_joaat.then(|| joaat(name.as_bytes())),
        type_id,
        deflate_flag: 0,
        is_resource: false,
        virtual_word: None,
        physical_word: None,
        decoded_size: payload.len() as u64,
        stored_bytes: pad16(payload.to_vec()),
        chunk_format: None,
        chunks: Vec::new(),
    }
}

fn resource_item(
    name: &str,
    type_id: u8,
    virt: &[u8],
    phys: &[u8],
    with_joaat: bool,
) -> FixtureResult<WriteItem> {
    let (stored, chunks) = encode_resource_payload(virt, phys, 2)?;
    let vw = (virt.len() as u32) | 1;
    let pw = if phys.is_empty() {
        0
    } else {
        (phys.len() as u32) | 1
    };
    Ok(WriteItem {
        name64: name64(name),
        joaat: with_joaat.then(|| joaat(name.as_bytes())),
        type_id,
        deflate_flag: 0,
        is_resource: true,
        virtual_word: Some(vw),
        physical_word: Some(pw),
        decoded_size: (virt.len() + phys.len()) as u64,
        stored_bytes: stored,
        chunk_format: Some(2),
        chunks,
    })
}
