//! End-to-end integration tests & hostile-input resilience tests.

use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use vicevi_assets::audio::AwcContainer;
use vicevi_assets::metadata::gxt::TextTable;
use vicevi_assets::metadata::psin::PsinContainer;
use vicevi_assets::metadata::rbf0::rbf0_to_xml;
use vicevi_assets::model::{decode_drawable_or_dict, encode_glb};
use vicevi_assets::texture::ttpf::TtpfStore;
use vicevi_assets::texture::ztd::ZtdDictionary;
use vicevi_crypto::{scan_pe64_key_material, MemoryKeyProvider, NoKeyProvider};
use vicevi_fixtures::generate_synthetic_game_dir;
use vicevi_index::{
    run_index, search_entries, IndexConfig, IndexDb, IndexHandle, IndexState, NoopProgressSink,
    ProfileStatus, ProfileStore, SearchQuery,
};
use vicevi_mods::{sha256_hex, EditWorkspace, ModManager, ModManifest, ModMeta, ModPatch, PatchOp};
use vicevi_names::NameRegistry;
use vicevi_rpf9::{name64, verify_archive, Archive};

#[tokio::test]
async fn full_end_to_end_pipeline() {
    let tmp = TempDir::new().unwrap();
    let game_dir = tmp.path().join("game");
    let data_dir = tmp.path().join("appdata");
    let mods_out = tmp.path().join("deployed_mods");

    let fx = generate_synthetic_game_dir(&game_dir).expect("fixture generation failed");

    // 1. Runtime PE64 key discovery.
    let keymat = scan_pe64_key_material(&fx.exe_path).expect("exe key scan failed");
    let keys: Arc<dyn vicevi_crypto::KeyProvider> =
        MemoryKeyProvider::from_discovered("pe64-scan", keymat).into_arc();

    // 2. Verify all top-level + nested encrypted/signed RPF9 archives deeply.
    for rel in &fx.archives {
        let arch = Archive::open_file(&game_dir.join(rel), keys.as_ref()).expect("open failed");
        let rep = verify_archive(&arch, keys.as_ref(), true);
        assert_eq!(
            rep.signature_status, "valid",
            "{rel} signature should be valid"
        );
        assert!(rep.is_ok(), "{rel} verify issues: {:?}", rep.issues);
    }

    // 3. Verify asset decoders on every synthetic archive.
    let data_arch = Archive::open_file(&game_dir.join("data.rpf"), keys.as_ref()).unwrap();
    let psin_raw = data_arch
        .read_entry(
            data_arch
                .find_entry_by_name64(name64("meta/demo_config"))
                .unwrap(),
            keys.as_ref(),
        )
        .unwrap();
    let psin = PsinContainer::parse(&psin_raw).unwrap();
    assert_eq!(psin.nodes.len(), 1);
    assert_eq!(psin.attrs.len(), 3);
    assert!(psin.to_xml(None).contains("42.5"));

    let rbf_raw = data_arch
        .read_entry(
            data_arch
                .find_entry_by_name64(name64("meta/ui_config"))
                .unwrap(),
            keys.as_ref(),
        )
        .unwrap();
    let rbf_xml = rbf0_to_xml(&rbf_raw).unwrap();
    assert!(rbf_xml.contains("ViceVI Demo"));

    let gxt_raw = data_arch
        .read_entry(
            data_arch
                .find_entry_by_name64(name64("lang/american_demo"))
                .unwrap(),
            keys.as_ref(),
        )
        .unwrap();
    let gxt = TextTable::parse(&gxt_raw).unwrap();
    assert_eq!(gxt.entries.len(), 2);
    assert!(gxt.entries.iter().any(|e| e.text == "Welcome to ViceVI!"));

    let tex_arch = Archive::open_file(&game_dir.join("textures.rpf"), keys.as_ref()).unwrap();
    let ztd_entry = tex_arch
        .find_entry_by_name64(name64("textures/demo_checker"))
        .unwrap();
    let ztd_raw = tex_arch.read_entry(ztd_entry, keys.as_ref()).unwrap();
    let v_sz = (ztd_entry.location.virtual_word.unwrap() & 0x7FFF_FFF0) as usize;
    let ztd = ZtdDictionary::parse(&ztd_raw, v_sz).unwrap();
    assert_eq!(ztd.textures[0].width, 32);
    let rgba = ztd.decode_rgba(&ztd_raw, 0).unwrap();
    assert_eq!(rgba.len(), 32 * 32 * 4);
    assert_eq!(&rgba[0..4], &[255, 80, 180, 255]);

    let ttpf = TtpfStore::open(&game_dir.join("data/ttdb/demo.ttpf")).unwrap();
    let ttexs = ttpf.textures().unwrap();
    assert_eq!(ttexs.len(), 1);
    let ttpf_rgba = ttpf.decode_texture_rgba(&ttexs[0], None).unwrap();
    assert_eq!(ttpf_rgba, rgba);

    let mod_arch = Archive::open_file(&game_dir.join("models.rpf"), keys.as_ref()).unwrap();
    let zdr_entry = mod_arch
        .find_entry_by_name64(name64("models/demo_pyramid"))
        .unwrap();
    let zdr_raw = mod_arch.read_entry(zdr_entry, keys.as_ref()).unwrap();
    let zv = (zdr_entry.location.virtual_word.unwrap() & 0x7FFF_FFF0) as usize;
    let mesh = decode_drawable_or_dict(&zdr_raw, zv, false).unwrap();
    let (glb, summary) = encode_glb(&mesh).unwrap();
    assert!(glb.starts_with(b"glTF"));
    assert_eq!(summary.vertex_count, 4);
    assert_eq!(summary.triangle_count, 4);

    let veh_arch = Archive::open_file(&game_dir.join("vehicles.rpf"), keys.as_ref()).unwrap();
    let zft_entry = veh_arch
        .entries()
        .iter()
        .find(|e| e.name64 == name64("vehicles/vice_gt") && e.location.type_id == 3)
        .expect("missing vehicles/vice_gt.zft");
    let zft_raw = veh_arch.read_entry(zft_entry, keys.as_ref()).unwrap();
    let zft_v = (zft_entry.location.virtual_word.unwrap() & 0x7FFF_FFF0) as usize;
    let frag = vicevi_assets::model::decode_fragment(&zft_raw, zft_v).unwrap();
    assert_eq!(frag.drawables[0].bones.len(), 11);
    assert_eq!(frag.drawables[0].lods.len(), 2);

    let vztd_entry = veh_arch
        .entries()
        .iter()
        .find(|e| e.name64 == name64("vehicles/vice_gt") && e.location.type_id == 5)
        .expect("missing vehicles/vice_gt.ztd");
    let vztd_raw = veh_arch.read_entry(vztd_entry, keys.as_ref()).unwrap();
    let vztd_v = (vztd_entry.location.virtual_word.unwrap() & 0x7FFF_FFF0) as usize;
    let vztd = ZtdDictionary::parse(&vztd_raw, vztd_v).unwrap();
    assert_eq!(vztd.textures.len(), 5);
    assert!(vztd.decode_rgba(&vztd_raw, 0).is_ok()); // BC7
    assert!(vztd.decode_rgba(&vztd_raw, 3).is_ok()); // BC5
    assert!(vztd.decode_rgba(&vztd_raw, 4).is_ok()); // BC4

    let diag = vicevi_index::run_retail_diagnostic(&game_dir, None, None, 10);
    assert!(diag.zft_fragments_found >= 2);

    let aud_arch = Archive::open_file(&game_dir.join("audio.rpf"), keys.as_ref()).unwrap();
    let pcm_raw = aud_arch
        .read_entry(
            aud_arch
                .find_entry_by_name64(name64("audio/demo_tone.awc"))
                .unwrap(),
            keys.as_ref(),
        )
        .unwrap();
    let awc = AwcContainer::parse(pcm_raw).unwrap();
    let (wav_bytes, ext) = awc.export_stream(0).unwrap();
    assert_eq!(ext, "wav");
    assert!(wav_bytes.starts_with(b"RIFF"));

    let opus_raw = aud_arch
        .read_entry(
            aud_arch
                .find_entry_by_name64(name64("audio/demo_opus.awc"))
                .unwrap(),
            keys.as_ref(),
        )
        .unwrap();
    let awc_op = AwcContainer::parse(opus_raw).unwrap();
    let (ogg_bytes, op_ext) = awc_op.export_stream(0).unwrap();
    assert_eq!(op_ext, "opus");
    assert!(ogg_bytes.starts_with(b"OggS"));

    // 4. Profile management + SQLite async indexing + incremental skip + fuzzy search.
    let mut store = ProfileStore::load_from(data_dir.clone()).unwrap();
    let profile = store
        .add_profile("demo".into(), game_dir.clone(), None)
        .unwrap();
    assert!(matches!(
        store.validate(&profile).status,
        ProfileStatus::Valid
    ));

    let mut names = NameRegistry::new();
    names.import_dictionary_file(&fx.dictionary_path).unwrap();
    let names_arc = Arc::new(Mutex::new(names));
    let db_path = store.profile_db_path(&profile.id);

    let handle1 = IndexHandle::new(profile.id.clone());
    let prog1 = run_index(
        game_dir.clone(),
        db_path.clone(),
        vicevi_crypto::PlatformProfile::xbox_series(),
        Arc::clone(&keys),
        Arc::clone(&names_arc),
        IndexConfig::default(),
        handle1,
        Arc::new(NoopProgressSink),
    )
    .await
    .unwrap();
    assert_eq!(prog1.state, IndexState::Completed);
    assert_eq!(prog1.archives_failed, 0);
    assert!(prog1.entries_indexed >= 12);

    // Second run must skip all unchanged top-level archives.
    let handle2 = IndexHandle::new(profile.id.clone());
    let prog2 = run_index(
        game_dir.clone(),
        db_path.clone(),
        vicevi_crypto::PlatformProfile::xbox_series(),
        Arc::clone(&keys),
        Arc::clone(&names_arc),
        IndexConfig::default(),
        handle2,
        Arc::new(NoopProgressSink),
    )
    .await
    .unwrap();
    assert_eq!(prog2.archives_skipped_unchanged, fx.archives.len() + 1);

    let db = IndexDb::open(&db_path).unwrap();
    assert!(db.integrity_check().unwrap());
    let hits = search_entries(
        &db,
        &SearchQuery {
            text: "version".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(hits.items.len(), 1);
    assert_eq!(hits.items[0].display_name, "data/version.txt");

    let loose_hits = search_entries(
        &db,
        &SearchQuery {
            text: "startup".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(loose_hits.items.len(), 1);
    assert_eq!(
        loose_hits.items[0].archive_path,
        vicevi_index::LOOSE_FILES_ARCHIVE
    );
    assert_eq!(loose_hits.items[0].display_name, "config/startup.xml");

    let bk2_hits = search_entries(
        &db,
        &SearchQuery {
            text: "intro_demo".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(bk2_hits.items.len(), 1);
    assert_eq!(bk2_hits.items[0].asset_kind, "video_bk2");
    assert_eq!(bk2_hits.items[0].spec_coverage, "unverified_raw");

    // 5. Edit Mode workspace + multi-mod structural auto-merge + preflight + deploy + rollback.
    let profile_dir = store.profile_dir(&profile.id);
    let mut ws = EditWorkspace::open(&profile_dir).unwrap();
    ws.set_edit_mode(true).unwrap();
    let common_arch = Archive::open_file(&game_dir.join("common.rpf"), keys.as_ref()).unwrap();
    let h_entry = common_arch
        .find_entry_by_name64(name64("data/handling.meta"))
        .unwrap();
    let h_orig = common_arch.read_entry(h_entry, keys.as_ref()).unwrap();
    let h_sha = sha256_hex(&h_orig);

    // Two mods both structurally patch different XML nodes in `data/handling.meta`.
    let mod1_dir = tmp.path().join("mod1");
    ModManifest {
        meta: ModMeta {
            name: "mass-tweak".into(),
            version: "1.0.0".into(),
            description: "Lighter demo car".into(),
            author: "tester".into(),
            target_archive: "common.rpf".into(),
            mode: None,
        },
        patch: vec![ModPatch {
            path: "data/handling.meta".into(),
            display_path: None,
            archive: None,
            type_id: None,
            virtual_size: None,
            base_sha256: Some(h_sha.clone()),
            file: None,
            op: vec![PatchOp::Xml {
                path: "CHandlingDataMgr/HandlingData/Item/fMass".into(),
                attr: Some("value".into()),
                value: "1100.000000".into(),
                expect: Some("1450.000000".into()),
            }],
        }],
        addon: Vec::new(),
    }
    .save(&mod1_dir.join("mod.toml"))
    .unwrap();

    let mod2_dir = tmp.path().join("mod2");
    ModManifest {
        meta: ModMeta {
            name: "speed-tweak".into(),
            version: "1.0.0".into(),
            description: "Faster demo car".into(),
            author: "tester".into(),
            target_archive: "common.rpf".into(),
            mode: None,
        },
        patch: vec![ModPatch {
            path: "data/handling.meta".into(),
            display_path: None,
            archive: None,
            type_id: None,
            virtual_size: None,
            base_sha256: Some(h_sha),
            file: None,
            op: vec![PatchOp::Xml {
                path: "CHandlingDataMgr/HandlingData/Item/fInitialDriveMaxFlatVel".into(),
                attr: Some("value".into()),
                value: "210.000000".into(),
                expect: Some("155.000000".into()),
            }],
        }],
        addon: Vec::new(),
    }
    .save(&mod2_dir.join("mod.toml"))
    .unwrap();

    let mut mgr = ModManager::open(&profile_dir).unwrap();
    mgr.install_folder(&mod1_dir).unwrap();
    mgr.install_folder(&mod2_dir).unwrap();

    let preflight = mgr.check_deploy(&game_dir, keys.as_ref()).unwrap();
    assert!(preflight.ok, "preflight failed: {:?}", preflight.errors);
    assert_eq!(preflight.conflicts.len(), 1);
    assert_eq!(preflight.conflicts[0].resolution, "auto_merge_structural");

    // Safety refusal if targeting game_dir without confirmation.
    assert!(mgr
        .deploy(&game_dir, &game_dir, keys.as_ref(), false)
        .is_err());

    let receipt = mgr
        .deploy(&game_dir, &mods_out, keys.as_ref(), false)
        .unwrap();
    let patched_arch = Archive::open_file(&mods_out.join("common.rpf"), keys.as_ref()).unwrap();
    let patched_xml = String::from_utf8(
        patched_arch
            .read_entry(
                patched_arch
                    .find_entry_by_name64(name64("data/handling.meta"))
                    .unwrap(),
                keys.as_ref(),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(patched_xml.contains("1100.000000"));
    assert!(patched_xml.contains("210.000000"));

    // Original archive untouched.
    let orig_xml = String::from_utf8(h_orig).unwrap();
    assert!(orig_xml.contains("1450.000000"));

    // Rollback cleans deployed file.
    drop(patched_arch);
    assert!(mgr.rollback(&receipt.id).unwrap());
    assert!(!mods_out.join("common.rpf").exists());

    // Moved-directory detection (release all open handles into game_dir for Windows).
    drop((
        data_arch,
        tex_arch,
        ttpf,
        mod_arch,
        veh_arch,
        aud_arch,
        common_arch,
    ));
    let moved = tmp.path().join("moved_game");
    std::fs::rename(&game_dir, &moved).unwrap();
    assert!(matches!(
        store.validate(&profile).status,
        ProfileStatus::MovedOrMissing
    ));
    let relinked = store.relink_profile(&profile.id, moved).unwrap();
    assert!(matches!(
        store.validate(&relinked).status,
        ProfileStatus::Valid
    ));
}

#[test]
fn hostile_corrupt_archives_fail_cleanly_without_panicking() {
    let keys = NoKeyProvider;
    let cases: Vec<Vec<u8>> = vec![
        vec![],
        b"NOT!".to_vec(),
        vec![0u8; 64],
        {
            // Valid magic, overflowing front_size/toc_end
            let mut b = vec![0u8; 128];
            b[0..4].copy_from_slice(b"9FPR");
            b[4..8].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            b[8..12].copy_from_slice(&0x8000_0000u32.to_le_bytes());
            b[0x2C] = 4;
            b
        },
        {
            // Invalid index width
            let mut b = vec![0u8; 128];
            b[0..4].copy_from_slice(b"9FPR");
            b[4..8].copy_from_slice(&128u32.to_le_bytes());
            b[8..12].copy_from_slice(&64u32.to_le_bytes());
            b[0x2C] = 7;
            b
        },
        {
            // Deterministic pseudo-random fuzz corpus over 500 damaged headers.
            let mut state = 0x1234_5678_9ABC_DEF0u64;
            for _ in 0..500 {
                let mut buf = vec![0u8; 256];
                buf[0..4].copy_from_slice(b"9FPR");
                for byte in &mut buf[4..] {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    *byte = state as u8;
                }
                let _ = Archive::open_bytes(buf, "fuzz.rpf", &keys);
            }
            vec![0u8; 4]
        },
    ];

    for (i, c) in cases.into_iter().enumerate() {
        let res = Archive::open_bytes(c, format!("bad_{i}.rpf"), &keys);
        assert!(res.is_err(), "hostile case {i} should fail cleanly");
    }

    // Also test corrupt PSIN / TTPF / AWC / ZTD / RBF0 fail without panicking.
    assert!(PsinContainer::parse(b"PSIN\xff\xff\xff\xff").is_err());
    assert!(TtpfStore::from_bytes(b"RDS5\x01\x00\x00\x00".to_vec()).is_err());
    assert!(
        AwcContainer::parse(b"ADAT\x00\x00\x00\x00\xff\xff\x00\x00\x00\x00\x00\x00".to_vec())
            .is_err()
    );
    assert!(ZtdDictionary::parse(&[0u8; 16], 16).is_err());
    assert!(rbf0_to_xml(b"RBF0\xff\xff").is_err());
}
