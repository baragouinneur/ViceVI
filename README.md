# ViceVI

Clean-room, open-source (**MIT**) OpenIV-style archive explorer, asset workbench, and mod manager for Grand Theft Auto VI (`RPF9` / RAGE 9).

## Legal & Clean-Room Hygiene

- **Zero copyrighted content.** This repository contains no game assets, executables, encryption keys, cipher tables, or copyrighted hash wordlists.
- **User-supplied key material.** Decryption tables and keys are discovered at runtime from your own legally obtained executable (`game_scarlett_master.exe` for Xbox Series X|S, cached locally in your OS app-data folder) or loaded from external `forge9`-compatible `tables.bin` / `keys.bin` files.
- **Original fixtures only.** All automated tests synthesize zero-copyright archives, keys, and assets in memory or temporary directories.
- **Non-destructive modding.** Edit Mode operates strictly on a mirrored `mods/` workspace. Original game files are never modified without explicit confirmation and a verified SHA-256 backup.

## Workspace Architecture

| Crate | Purpose |
|---|---|
| `crates/vicevi-crypto` | Platform abstractions, table-form AES-256, striped AES-256-CTR, RSA-2048 double-SHA-256 verifier, PE64 shape scanner, `tables.bin`/`keys.bin` loader |
| `crates/vicevi-rpf9` | Clean-room `RPF9` (`9FPR`) container reader, lazy positioned I/O, chunk formats 2/3/4, 4 storage forms (including 16-byte resource lead), `RSC8` loose resources, verification, size-preserving in-place patching, and full archive rebuild |
| `crates/vicevi-names` | Dual-source MurmurHash3-64 / JOAAT-32 hash registry: importable dictionaries, local string harvester, and custom user labels |
| `crates/vicevi-assets` | Verified-only asset pipelines: `.ttpf`/`RDS5`/`ETPF` & `.ztd` textures, `PSIN`/`RBF0`/XML/GXT text & metadata, `.zdr`/`.zdd` → glTF 2.0/GLB models, `AWC`/`ADAT` audio, and strict `UnverifiedRaw` hex fallback |
| `crates/vicevi-index` | Frontend-independent game discovery, multi-profile management, moved-directory relink, persistent per-profile SQLite WAL + FTS5 indexer with pause/resume/cancel and fuzzy search |
| `crates/vicevi-mods` | Edit Mode `ChangeSet` workspace, `mod.toml` v2 manifest + SHA-256-guarded structural patches (`text`, `xml`, `json`, `gxt`, `bytes`), conflict detection, pre-flight check, atomic deploy & rollback |
| `crates/vicevi-fixtures` | Zero-copyright synthetic GTA VI directory generator (PE64 exe, signed+encrypted RPF9s, textures, PSIN, GXT, RBF0, drawable, AWC) |
| `crates/vicevi-cli` | Standalone CLI (`fixtures`, `detect`, `profile`, `index`, `ls`, `search`, `info`, `verify`, `extract`, `convert`, `mod`) |
| `apps/desktop` | Tauri 2 Rust IPC backend + minimal unstyled TypeScript/React contract harness (awaiting Figma designs for Phase 2) |

## Quickstart (Synthetic Demo — No Game Files Needed)

```bash
cargo run -p vicevi-cli -- fixtures generate /tmp/vicevi-smoke
cargo run -p vicevi-cli -- verify /tmp/vicevi-smoke --deep
cargo run -p vicevi-cli -- profile add smoke /tmp/vicevi-smoke
cargo run -p vicevi-cli -- index smoke
cargo run -p vicevi-cli -- search smoke "version"
```

## Testing Against Real Xbox Series Files (2-Week Verification Checklist)

1. Build `cargo build --release -p vicevi-cli` (or run the desktop app).
2. `vicevi verify "/path/to/GTA6" --exe "/path/to/GTA6/game_scarlett_master.exe"` — verifies runtime PE64 key discovery, TOC decryption, RSA-2048 signatures, chunk round-trips, and resource memory block maps.
3. `vicevi profile add xbox "/path/to/GTA6"` and `vicevi index xbox`.
4. Test read-only extraction and conversion on sample `.ztd`, `.ttpf`, `.zmt`, `.zdr`, and `.awc` entries before staging any mod.
5. Check every edit with `vicevi mod check` prior to deploying into your compatibility layer's `mods/` folder.

## License

MIT — see [LICENSE](LICENSE).
