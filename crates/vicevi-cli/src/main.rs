use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use vicevi_assets::audio::AwcContainer;
use vicevi_assets::metadata::gxt::TextTable;
use vicevi_assets::metadata::psin::PsinContainer;
use vicevi_assets::metadata::rbf0::rbf0_to_xml;
use vicevi_assets::model::{
    build_vehicle_studio_glb, decode_drawable_or_dict, decode_fragment, encode_glb,
    StudioBuildParams, TextureCatalog,
};
use vicevi_assets::texture::codec::{encode_dds_dx10, encode_png_rgba};
use vicevi_assets::texture::ttpf::TtpfStore;
use vicevi_assets::texture::ztd::ZtdDictionary;
use vicevi_crypto::{
    load_external_tables_and_keys, scan_pe64_key_material, KeyProvider, MemoryKeyProvider,
    NoKeyProvider, PlatformProfile,
};
use vicevi_fixtures::generate_synthetic_game_dir;
use vicevi_index::{
    auto_detect_installations, run_harvest, run_index, run_retail_diagnostic, search_entries,
    HarvestConfig, HarvestHandle, IndexConfig, IndexDb, IndexHandle, IndexProgress,
    NoopHarvestSink, ProfileStore, ProgressSink, SearchQuery,
};
use vicevi_mods::{DeployOptions, DeployTargetMode, ModManager, ModManifest};
use vicevi_names::NameRegistry;
use vicevi_rpf9::{name64, verify_archive, Archive, LooseResourceHeader};
use walkdir::WalkDir;

#[derive(Parser)]
#[command(
    name = "vicevi",
    version,
    about = "ViceVI — Clean-room GTA VI RPF9 explorer, verifier & mod toolkit"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Generate or manage zero-copyright synthetic GTA VI fixtures.
    Fixtures {
        #[command(subcommand)]
        action: FixtureCmd,
    },
    /// Auto-detect GTA VI installations on this machine.
    Detect,
    /// Manage saved game installation profiles.
    Profile {
        #[command(subcommand)]
        action: ProfileCmd,
    },
    /// Index a saved profile into its persistent SQLite WAL + FTS5 database.
    Index {
        profile: String,
        #[arg(long)]
        full: bool,
        #[arg(long, default_value_t = 8)]
        max_depth: usize,
    },
    /// Harvest matching entry names locally from the profile's executable and indexed archives.
    Harvest {
        profile: String,
        #[arg(long)]
        no_exe: bool,
        #[arg(long)]
        no_archives: bool,
        #[arg(long)]
        export: Option<PathBuf>,
        #[arg(long)]
        tsv: bool,
    },
    /// List entries inside an RPF9 archive (supports nested archives).
    Ls {
        archive: PathBuf,
        #[arg(short, long)]
        recursive: bool,
        #[arg(short, long)]
        long: bool,
        #[arg(long)]
        exe: Option<PathBuf>,
        #[arg(long)]
        dict: Option<PathBuf>,
    },
    /// Search a profile's SQLite index globally (FTS5, hash prefix, fuzzy fallback).
    Search {
        profile: String,
        query: String,
        #[arg(long)]
        ext: Option<String>,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Print header & TOC metadata for an RPF9 archive.
    Info {
        archive: PathBuf,
        #[arg(long)]
        exe: Option<PathBuf>,
    },
    /// Verify an RPF9 archive or an entire game directory.
    Verify {
        target: PathBuf,
        #[arg(long)]
        deep: bool,
        #[arg(long)]
        exe: Option<PathBuf>,
    },
    /// Run a zero-key-leak diagnostic report on a retail or synthetic GTA VI directory.
    DiagnoseRetail {
        dir: PathBuf,
        #[arg(long)]
        exe: Option<PathBuf>,
        #[arg(long)]
        bcpack: Option<PathBuf>,
        #[arg(long)]
        json: bool,
        #[arg(long, default_value_t = 200)]
        max_archives: usize,
    },
    /// Extract an entry from an RPF9 archive (`archive.rpf` + entry name or `0xhash`).
    Extract {
        archive: PathBuf,
        entry: String,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        exe: Option<PathBuf>,
    },
    /// Convert a decoded asset file (`.ttpf`, `.ztd`, `.zdr`, `.zmt`/PSIN/RBF0, `.zldbmt`/0DRP, `.awc`).
    Convert {
        input: PathBuf,
        #[arg(long)]
        to: String,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long, default_value_t = 0)]
        virtual_size: usize,
    },
    /// Mod package authoring, preflight check, install/deploy, and rollback.
    Mod {
        #[command(subcommand)]
        action: ModCmd,
    },
}

#[derive(Subcommand)]
enum FixtureCmd {
    Generate { dir: PathBuf },
}

#[derive(Subcommand)]
enum ProfileCmd {
    Add {
        name: String,
        dir: PathBuf,
    },
    List,
    Validate {
        name_or_id: String,
    },
    Relink {
        name_or_id: String,
        new_dir: PathBuf,
    },
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum CliDeployMode {
    Rpf9Rebuild,
    ViseLoose,
    OpenrageLoose,
    Hybrid,
}

impl From<CliDeployMode> for DeployTargetMode {
    fn from(m: CliDeployMode) -> Self {
        match m {
            CliDeployMode::Rpf9Rebuild => Self::Rpf9Rebuild,
            CliDeployMode::ViseLoose => Self::ViseLoose,
            CliDeployMode::OpenrageLoose => Self::OpenRageLoose,
            CliDeployMode::Hybrid => Self::Hybrid,
        }
    }
}

#[derive(Subcommand)]
enum ModCmd {
    Init {
        name: String,
        #[arg(long, default_value = "common.rpf")]
        target_archive: String,
        #[arg(short, long, default_value = "mod.toml")]
        out: PathBuf,
    },
    Check {
        profile: String,
        #[arg(long, value_enum, default_value_t = CliDeployMode::Rpf9Rebuild)]
        mode: CliDeployMode,
    },
    Install {
        profile: String,
        package_dir: PathBuf,
    },
    Deploy {
        profile: String,
        #[arg(short, long)]
        target_dir: PathBuf,
        #[arg(long)]
        confirm_original_mutation: bool,
        #[arg(long, value_enum, default_value_t = CliDeployMode::Rpf9Rebuild)]
        mode: CliDeployMode,
    },
    Rollback {
        profile: String,
        receipt_id: String,
    },
}

struct CliProgressSink;

impl ProgressSink for CliProgressSink {
    fn on_progress(&self, p: &IndexProgress) {
        if let Some(ref cur) = p.current_archive {
            eprintln!(
                "[{:?}] {}/{} ({} entries, {} skipped, {} failed) -> {}",
                p.state,
                p.archives_done,
                p.archives_total,
                p.entries_indexed,
                p.archives_skipped_unchanged,
                p.archives_failed,
                cur
            );
        }
    }
}

fn load_keys_for_path(
    target: &Path,
    exe_override: Option<&Path>,
    tables_override: Option<&Path>,
    keys_override: Option<&Path>,
) -> Result<Arc<dyn KeyProvider>> {
    if let (Some(t), Some(k)) = (tables_override, keys_override) {
        return Ok(load_external_tables_and_keys(t, k, None)?.into_arc());
    }
    if let Some(exe) = exe_override {
        let mat = scan_pe64_key_material(exe)?;
        return Ok(MemoryKeyProvider::from_discovered("cli-exe", mat).into_arc());
    }
    // Auto-check directory and parent for executable.
    let base = if target.is_dir() {
        target
    } else {
        target.parent().unwrap_or(target)
    };
    for candidate_name in ["game_scarlett_master.exe", "eboot.bin", "GTA6.exe"] {
        let cand = base.join(candidate_name);
        if cand.is_file() {
            let mat = scan_pe64_key_material(&cand)?;
            return Ok(MemoryKeyProvider::from_discovered("auto-exe", mat).into_arc());
        }
    }
    Ok(Arc::new(NoKeyProvider))
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let cli = Cli::parse();
    match cli.cmd {
        Commands::Fixtures { action } => match action {
            FixtureCmd::Generate { dir } => {
                let fx = generate_synthetic_game_dir(&dir)?;
                println!("{}", serde_json::to_string_pretty(&fx)?);
            }
        },
        Commands::Detect => {
            let found = auto_detect_installations();
            println!("{}", serde_json::to_string_pretty(&found)?);
        }
        Commands::Profile { action } => {
            let mut store = ProfileStore::load_default()?;
            match action {
                ProfileCmd::Add { name, dir } => {
                    let p = store.add_profile(name, dir, None)?;
                    // Auto-import synthetic demo dictionary if present.
                    let demo_dict = p.game_dir.join("vicevi_demo_names.txt");
                    if demo_dict.exists() {
                        let mut reg = NameRegistry::new();
                        let _ = reg.import_dictionary_file(&demo_dict);
                        let _ = reg.save_json(&store.profile_names_path(&p.id));
                    }
                    println!("{}", serde_json::to_string_pretty(&p)?);
                }
                ProfileCmd::List => {
                    println!("{}", serde_json::to_string_pretty(&store.data)?);
                }
                ProfileCmd::Validate { name_or_id } => {
                    let p = store
                        .find(&name_or_id)
                        .with_context(|| format!("profile '{name_or_id}' not found"))?;
                    let v = store.validate(p);
                    println!("{}", serde_json::to_string_pretty(&v)?);
                }
                ProfileCmd::Relink {
                    name_or_id,
                    new_dir,
                } => {
                    let p = store.relink_profile(&name_or_id, new_dir)?;
                    println!("{}", serde_json::to_string_pretty(&p)?);
                }
            }
        }
        Commands::Index {
            profile,
            full,
            max_depth,
        } => {
            let mut store = ProfileStore::load_default()?;
            let prof = store
                .find(&profile)
                .with_context(|| format!("profile '{profile}' not found"))?
                .clone();
            let keys = load_keys_for_path(
                &prof.game_dir,
                prof.exe_path.as_deref(),
                prof.external_tables_path.as_deref(),
                prof.external_keys_path.as_deref(),
            )?;
            let names_path = store.profile_names_path(&prof.id);
            let mut names = if names_path.exists() {
                NameRegistry::load_json(&names_path).unwrap_or_default()
            } else {
                NameRegistry::new()
            };
            let demo_dict = prof.game_dir.join("vicevi_demo_names.txt");
            if demo_dict.exists() {
                let _ = names.import_dictionary_file(&demo_dict);
            }
            let db_path = store.profile_db_path(&prof.id);
            let handle = IndexHandle::new(prof.id.clone());
            let prog = run_index(
                prof.game_dir.clone(),
                db_path,
                PlatformProfile::for_kind(prof.platform),
                keys,
                Arc::new(Mutex::new(names)),
                IndexConfig {
                    max_nested_depth: max_depth,
                    full_reindex: full,
                    ..Default::default()
                },
                handle,
                Arc::new(CliProgressSink),
            )
            .await?;
            if let Some(p_mut) = store.find_mut(&prof.id) {
                p_mut.last_indexed_at = Some(jiff::Timestamp::now());
            }
            store.save()?;
            println!("{}", serde_json::to_string_pretty(&prog)?);
        }
        Commands::Harvest {
            profile,
            no_exe,
            no_archives,
            export,
            tsv,
        } => {
            let store = ProfileStore::load_default()?;
            let prof = store
                .find(&profile)
                .with_context(|| format!("profile '{profile}' not found"))?
                .clone();
            let keys = load_keys_for_path(
                &prof.game_dir,
                prof.exe_path.as_deref(),
                prof.external_tables_path.as_deref(),
                prof.external_keys_path.as_deref(),
            )?;
            let names_path = store.profile_names_path(&prof.id);
            let mut names = if names_path.exists() {
                NameRegistry::load_json(&names_path).unwrap_or_default()
            } else {
                NameRegistry::new()
            };
            let mut db = IndexDb::open(&store.profile_db_path(&prof.id))?;
            let cfg = HarvestConfig {
                scan_exe: !no_exe,
                scan_archives: !no_archives,
                ..Default::default()
            };
            let handle = HarvestHandle::new();
            let stats = run_harvest(
                &prof,
                &mut db,
                &mut names,
                keys.as_ref(),
                &cfg,
                &handle,
                &NoopHarvestSink,
            )?;
            names.save_json(&names_path)?;
            let exported_count = if let Some(out_path) = export {
                Some(names.export_harvested_dictionary(&out_path, tsv)?)
            } else {
                None
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "sources_scanned": stats.sources_scanned,
                    "bytes_scanned": stats.bytes_scanned,
                    "names_discovered": stats.names_discovered,
                    "entries_updated": stats.entries_updated,
                    "cancelled": stats.cancelled,
                    "exported_count": exported_count,
                }))?
            );
        }
        Commands::Ls {
            archive,
            recursive,
            long,
            exe,
            dict,
        } => {
            let keys = load_keys_for_path(&archive, exe.as_deref(), None, None)?;
            let mut names = NameRegistry::new();
            if let Some(d) = dict {
                names.import_dictionary_file(&d)?;
            }
            let arch = Archive::open_file(&archive, keys.as_ref())?;
            let plat = PlatformProfile::xbox_series();
            print_entries(&arch, "", recursive, long, keys.as_ref(), &names, &plat);
        }
        Commands::Search {
            profile,
            query,
            ext,
            kind,
            limit,
        } => {
            let store = ProfileStore::load_default()?;
            let prof = store
                .find(&profile)
                .with_context(|| format!("profile '{profile}' not found"))?;
            let db = IndexDb::open(&store.profile_db_path(&prof.id))?;
            let res = search_entries(
                &db,
                &SearchQuery {
                    text: query,
                    extension: ext,
                    asset_kind: kind,
                    limit,
                    ..Default::default()
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Info { archive, exe } => {
            let keys = load_keys_for_path(&archive, exe.as_deref(), None, None)?;
            let arch = Archive::open_file(&archive, keys.as_ref())?;
            println!("{}", serde_json::to_string_pretty(arch.header())?);
        }
        Commands::Verify { target, deep, exe } => {
            let keys = load_keys_for_path(&target, exe.as_deref(), None, None)?;
            let mut reports = Vec::new();
            let mut failed = false;
            if target.is_dir() {
                let mut paths: Vec<PathBuf> = WalkDir::new(&target)
                    .into_iter()
                    .filter_map(Result::ok)
                    .filter(|e| {
                        e.file_type().is_file()
                            && e.path()
                                .extension()
                                .is_some_and(|x| x.eq_ignore_ascii_case("rpf"))
                    })
                    .map(|e| e.path().to_path_buf())
                    .collect();
                paths.sort();
                for p in paths {
                    let arch = Archive::open_file(&p, keys.as_ref())?;
                    let rep = verify_archive(&arch, keys.as_ref(), deep);
                    if !rep.is_ok() {
                        failed = true;
                    }
                    reports.push(rep);
                }
            } else {
                let arch = Archive::open_file(&target, keys.as_ref())?;
                let rep = verify_archive(&arch, keys.as_ref(), deep);
                if !rep.is_ok() {
                    failed = true;
                }
                reports.push(rep);
            }
            println!("{}", serde_json::to_string_pretty(&reports)?);
            if failed {
                bail!("verification reported errors");
            }
        }
        Commands::DiagnoseRetail {
            dir,
            exe,
            bcpack,
            json,
            max_archives,
        } => {
            let report =
                run_retail_diagnostic(&dir, exe.as_deref(), bcpack.as_deref(), max_archives);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("ViceVI Retail Diagnostic (zero raw key material exported)");
                println!("  Directory:  {}", report.game_dir);
                println!("  Platform:   {:?}", report.platform);
                println!("  Status:     {:?}", report.overall_status);
                println!(
                    "  Executable: found={} scan_ok={} dec_keys={} enc_keys={} rsa_keys={} table_sets={} dec_settled={} enc_settled={}",
                    report.executable.found,
                    report.executable.scan_ok,
                    report.executable.decrypt_key_count,
                    report.executable.encrypt_key_count,
                    report.executable.rsa_key_count,
                    report.executable.candidate_table_sets,
                    report.executable.decrypt_tables_settled,
                    report.executable.encrypt_tables_settled
                );
                if let Some(ref sha) = report.executable.sha256 {
                    println!("  Exe SHA256: {sha}");
                }
                println!(
                    "  Archives:   {}/{} opened ({} failed) | RSA valid={} failed={}",
                    report.archives_opened,
                    report.archives_total,
                    report.archives_failed,
                    report.rsa_verified,
                    report.rsa_failed
                );
                println!(
                    "  Entries:    {} total ({} CTR-encrypted, {} .zft fragments)",
                    report.total_entries, report.encrypted_entries, report.zft_fragments_found
                );
                println!(
                    "  TTPF/BCPack: {} store(s) ({} BCPack) | tables_found={} valid={} sample_ok={:?}",
                    report.ttpf_stores_found,
                    report.ttpf_with_bcpack,
                    report.bcpack.found,
                    report.bcpack.valid,
                    report.bcpack_sample_decode_ok
                );
                if !report.recommendations.is_empty() {
                    println!("  Recommendations:");
                    for rec in &report.recommendations {
                        println!("    - {rec}");
                    }
                }
            }
            if report.overall_status == vicevi_index::DiagnosticStatus::Error {
                bail!("retail diagnostic reported error status");
            }
        }
        Commands::Extract {
            archive,
            entry,
            out,
            exe,
        } => {
            let keys = load_keys_for_path(&archive, exe.as_deref(), None, None)?;
            let arch = Archive::open_file(&archive, keys.as_ref())?;
            let (lookup_name, preferred_type): (&str, Option<u8>) =
                if let Some(stem) = entry.strip_suffix(".zft") {
                    (stem, Some(3))
                } else if let Some(stem) = entry.strip_suffix(".zdr") {
                    (stem, Some(2))
                } else if let Some(stem) = entry.strip_suffix(".zdd") {
                    (stem, Some(4))
                } else if let Some(stem) = entry.strip_suffix(".ztd") {
                    (stem, Some(5))
                } else {
                    (entry.as_str(), None)
                };
            let h = if let Some(hx) = lookup_name
                .strip_prefix("0x")
                .or_else(|| lookup_name.strip_prefix("0X"))
            {
                u64::from_str_radix(hx, 16)?
            } else {
                name64(lookup_name)
            };
            let found = preferred_type
                .and_then(|tid| {
                    arch.entries()
                        .iter()
                        .find(|e| e.name64 == h && e.location.type_id == tid)
                })
                .or_else(|| arch.find_entry_by_name64(h))
                .with_context(|| format!("entry '{entry}' (0x{h:016x}) not found"))?;
            let bytes = arch.read_entry(found, keys.as_ref())?;
            if let Some(p) = out.parent() {
                fs::create_dir_all(p)?;
            }
            fs::write(&out, bytes)?;
            if let Some(vw) = found.location.virtual_word {
                let vs = vw & 0x7FFF_FFF0;
                println!(
                    "Extracted {} to {} (virtual_size={vs})",
                    entry,
                    out.display()
                );
            } else {
                println!("Extracted {} to {}", entry, out.display());
            }
        }
        Commands::Convert {
            input,
            to,
            out,
            virtual_size,
        } => {
            let data = fs::read(&input)?;
            let ext = input
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let converted = match (ext.as_str(), to.to_ascii_lowercase().as_str()) {
                ("ttpf", "png") => {
                    let store = TtpfStore::from_bytes(data)?;
                    let texs = store.textures()?;
                    let rgba = store.decode_texture_rgba(&texs[0], None)?;
                    encode_png_rgba(&rgba, texs[0].width, texs[0].height)?
                }
                ("ttpf", "dds") => {
                    let store = TtpfStore::from_bytes(data)?;
                    let texs = store.textures()?;
                    let (lin, w, h) = store.decode_texture_mip(&texs[0], 0, None)?;
                    encode_dds_dx10(&[lin], w, h, texs[0].dxgi)?
                }
                ("ztd", "png") => {
                    let (payload, vs) = unwrap_rsc8_payload(&data, virtual_size, 0x200);
                    let dict = ZtdDictionary::parse(payload, vs)?;
                    let rgba = dict.decode_rgba(payload, 0)?;
                    encode_png_rgba(
                        &rgba,
                        dict.textures[0].width as u32,
                        dict.textures[0].height as u32,
                    )?
                }
                ("zdr", "glb") | ("zdd", "glb") => {
                    let (payload, vs) = unwrap_rsc8_payload(&data, virtual_size, 0x500);
                    let mesh = decode_drawable_or_dict(payload, vs, ext == "zdd")?;
                    encode_glb(&mesh)?.0
                }
                ("zft", "glb") => {
                    let (payload, vs) = if let Ok(hdr) = LooseResourceHeader::parse(&data) {
                        (&data[16..], hdr.virtual_size() as usize)
                    } else if virtual_size > 0 {
                        (&data[..], virtual_size)
                    } else {
                        bail!("pass --virtual-size <bytes> for raw .zft resources (or use an RSC8-wrapped file)");
                    };
                    let frag = decode_fragment(payload, vs)?;
                    let mut catalog = TextureCatalog::default();
                    for d in &frag.drawables {
                        catalog.add_embedded(&d.embedded_textures);
                    }
                    build_vehicle_studio_glb(StudioBuildParams {
                        drawables: &frag.drawables,
                        catalog: &catalog,
                        bcpack_tables: None,
                        lod_index: 0,
                        has_hi_variant: false,
                        using_hi_variant: false,
                        available_rims: Vec::new(),
                        rim_override: None,
                        export_options: None,
                        collision: None,
                    })?
                    .0
                }
                ("awc", "wav") | ("awc", "opus") => {
                    let awc = AwcContainer::parse(data)?;
                    awc.export_stream(0)?.0
                }
                (_, "xml") if data.starts_with(b"PSIN") => {
                    PsinContainer::parse(&data)?.to_xml(None).into_bytes()
                }
                (_, "xml") if data.starts_with(b"RBF0") => rbf0_to_xml(&data)?.into_bytes(),
                (_, "json") if data.len() >= 0x14 && &data[0x10..0x14] == b"0DRP" => {
                    TextTable::parse(&data)?.to_json_pretty()?.into_bytes()
                }
                _ => bail!("unsupported conversion: .{ext} -> {to}"),
            };
            if let Some(p) = out.parent() {
                fs::create_dir_all(p)?;
            }
            fs::write(&out, converted)?;
            println!("Converted {} -> {}", input.display(), out.display());
        }
        Commands::Mod { action } => match action {
            ModCmd::Init {
                name,
                target_archive,
                out,
            } => {
                let m = ModManifest::template(&name, &target_archive);
                m.save(&out)?;
                println!("Wrote mod template to {}", out.display());
            }
            ModCmd::Check { profile, mode } => {
                let store = ProfileStore::load_default()?;
                let prof = store
                    .find(&profile)
                    .with_context(|| format!("profile '{profile}' not found"))?;
                let keys = load_keys_for_path(
                    &prof.game_dir,
                    prof.exe_path.as_deref(),
                    prof.external_tables_path.as_deref(),
                    prof.external_keys_path.as_deref(),
                )?;
                let mgr = ModManager::open(&store.profile_dir(&prof.id))?;
                let pf = mgr.check_deploy_with_options(
                    &prof.game_dir,
                    keys.as_ref(),
                    prof.max_nested_depth,
                    mode.into(),
                )?;
                println!("{}", serde_json::to_string_pretty(&pf)?);
                if !pf.ok {
                    bail!("preflight check refused deployment");
                }
            }
            ModCmd::Install {
                profile,
                package_dir,
            } => {
                let store = ProfileStore::load_default()?;
                let prof = store
                    .find(&profile)
                    .with_context(|| format!("profile '{profile}' not found"))?;
                let mut mgr = ModManager::open(&store.profile_dir(&prof.id))?;
                let rec = if package_dir
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
                {
                    mgr.install_zip(&package_dir)?
                } else {
                    mgr.install_folder(&package_dir)?
                };
                println!("{}", serde_json::to_string_pretty(&rec)?);
            }
            ModCmd::Deploy {
                profile,
                target_dir,
                confirm_original_mutation,
                mode,
            } => {
                let store = ProfileStore::load_default()?;
                let prof = store
                    .find(&profile)
                    .with_context(|| format!("profile '{profile}' not found"))?;
                let keys = load_keys_for_path(
                    &prof.game_dir,
                    prof.exe_path.as_deref(),
                    prof.external_tables_path.as_deref(),
                    prof.external_keys_path.as_deref(),
                )?;
                let mut mgr = ModManager::open(&store.profile_dir(&prof.id))?;
                let rec = mgr.deploy_with_options(
                    &prof.game_dir,
                    &target_dir,
                    keys.as_ref(),
                    &DeployOptions {
                        confirm_original_mutation,
                        max_nested_depth: prof.max_nested_depth,
                        deploy_mode: mode.into(),
                        ..Default::default()
                    },
                )?;
                println!("{}", serde_json::to_string_pretty(&rec)?);
            }
            ModCmd::Rollback {
                profile,
                receipt_id,
            } => {
                let store = ProfileStore::load_default()?;
                let prof = store
                    .find(&profile)
                    .with_context(|| format!("profile '{profile}' not found"))?;
                let mut mgr = ModManager::open(&store.profile_dir(&prof.id))?;
                let ok = mgr.rollback(&receipt_id)?;
                println!("rollback: {ok}");
            }
        },
    }
    Ok(())
}

fn unwrap_rsc8_payload(data: &[u8], virtual_size: usize, fallback_vs: usize) -> (&[u8], usize) {
    if let Ok(hdr) = LooseResourceHeader::parse(data) {
        (&data[16..], hdr.virtual_size() as usize)
    } else if virtual_size > 0 {
        (data, virtual_size)
    } else {
        (data, fallback_vs)
    }
}

fn print_entries(
    archive: &Archive,
    prefix: &str,
    recursive: bool,
    long: bool,
    keys: &dyn KeyProvider,
    names: &NameRegistry,
    plat: &PlatformProfile,
) {
    for e in archive.entries() {
        let res = names.resolve(e.name64, e.joaat, e.location.type_id, plat);
        let full = if prefix.is_empty() {
            res.display_name.clone()
        } else {
            format!("{prefix}/{}", res.display_name)
        };
        if long {
            println!(
                "{:10} {:10} {:?} {}",
                e.location.stored_size,
                e.location.decoded_size,
                e.storage_form(),
                full
            );
        } else {
            println!("{full}");
        }
        if recursive && e.is_nested_rpf() {
            if let Ok(sub) = archive.open_nested(e, keys) {
                print_entries(&sub, &full, true, long, keys, names, plat);
            }
        }
    }
}
