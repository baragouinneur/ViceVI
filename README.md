# ViceVI

Clean-room, open-source (**MIT**) OpenIV-style archive explorer, asset workbench, and non-destructive mod studio for **Grand Theft Auto VI** (`RPF9` / RAGE 9), built with **Rust + Tauri 2 + React**.

[![CI — Tests, Clippy & Security Checks](https://github.com/baragouinneur/ViceVI/actions/workflows/ci.yml/badge.svg)](https://github.com/baragouinneur/ViceVI/actions/workflows/ci.yml)
[![Build ViceVI Release Binaries](https://github.com/baragouinneur/ViceVI/actions/workflows/build.yml/badge.svg)](https://github.com/baragouinneur/ViceVI/actions/workflows/build.yml)

**Documentation:** [Roadmap (`v0.6`–`v1.0`)](docs/ROADMAP.md) · [Format Spec Coverage](docs/SPEC_COVERAGE.md) · [Design System](DESIGN.md)

---

## Screenshots

|                         RPF9 Explorer, Right-Click Context Menu & Favorites                         |             Compare Original vs Staged (Split / Unified & Texture Slider)              |
|:---------------------------------------------------------------------------------------------------:|:--------------------------------------------------------------------------------------:|
| ![ViceVI Explorer with Context Menu and Bookmarks](docs/screenshots/explorer-context-bookmarks.png) | ![Compare Original vs Staged Diff Modal](docs/screenshots/diff-original-vs-staged.png) |

|      Edit Mode Sandbox (Warm-Carbon Theme + Asset Replacement)      |              Explorer Empty State (No Folder Selected)              |
|:-------------------------------------------------------------------:|:-------------------------------------------------------------------:|
| ![ViceVI Edit Mode Sandbox](docs/screenshots/edit-mode-sandbox.png) | ![ViceVI Empty Explorer State](docs/screenshots/empty-explorer.png) |

---

## Key Features

### Desktop Workbench & Navigation
- **Native Windows Desktop Shell:** Integrated `28px` dark Menu Bar (`File | Edit | View | Tools | Help`), full keyboard shortcuts (`Ctrl+O`, `Ctrl+Shift+P`, `Ctrl+,`, `Ctrl+K`, `F6`, `F5`, `Ctrl+1/2`, `Ctrl+I`, `Ctrl+A`), native OS Open/Save/Folder pickers (`tauri-plugin-dialog`), and OS drag-and-drop (`.zip`, `.png`, `.dds`, `.wav`, `.txt`/`.csv`).
- **Right-Click Context Menus:** OpenIV-style context actions on VFS archives and Explorer rows/cards — Extract / Batch Extract, Replace in Sandbox, Compare Original vs Staged, Copy Name / Virtual Path / Murmur3-64 / JOAAT-32 hashes, Rename Custom Label, Pin/Unpin Favorites, and Reveal in OS Explorer / Finder.
- **VFS Favorites & Recents:** Per-profile pinned archives/entries and recent archive history directly in the sidebar.
- **Advanced Explorer:** Whitelisted SQL sorting (`Name`, `Kind`, `Coverage`, `Storage`, `Size`), paged loading, `34px` fixed-row virtualizer, multi-select (`Ctrl/Cmd+Click`, `Shift+Click`, `Ctrl+A`, checkboxes), and async batch extraction preserving internal archive hierarchy.
- **Windows / OpenIV-Style Explorer (`v0.6.0`):** Typed clickable archive/folder breadcrumbs with Back/Forward/Up history (`Alt+Left`, `Alt+Right`, `Backspace`), virtual subfolder Tree / Flat toggle with mixed-only `[Unresolved / Hashes]` grouping, pinned `@loose` browsing & sandbox editing for loose non-archive game files (read-only bounded hex preview for binaries), viewport-lazy 128×128 / 2×2 mosaic Grid thumbnails with a 64 MiB per-profile disk cache, and a `Space` Quick Preview lightbox.
- **Bilingual Interface (`EN` / `FR`):** Automatic OS locale detection with instant **Auto / English / Français** switching inside *Settings & Profiles*.

### Asset Inspection & Non-Destructive Edit Mode
- **Visual Mode Distinction:** Edit Mode shifts the entire workspace into Warm-Carbon (`#1C1C12`) with a `2px` `#D8E32F` outline toggle and a persistent Sandbox Banner. Every edit mirrors strictly into `mods/workspace/` — original archives are never modified without explicit confirmation and verified SHA-256 backups.
- **Compare Original vs Staged:** Dedicated diff modal comparing untouched archive payloads against sandbox edits with **Split / Unified** line diffing for text/XML/JSON/GXT and an interactive **Before / After Slider** + **Side-by-Side** view for textures.
- **Complete Asset Pipelines:**
  - **Textures (`.ztd` & loose `.ttpf` — `v0.7.0`):** RGBA channel viewer, pan/zoom (`0.25x..8x`, pixelated zoom `>=2x`), mipmap selector (`Mip 0..N`), PNG/DX10 `.dds` & `DXT3` export, 1-click **Export All (PNG / DDS)**, BC1–BC7 + tone-mapped HDR (`R16G16B16A16_FLOAT`/`R16G16F`/`R32F`) + `R10G10B10A2`/`R8G8`/`R16` preview, pure-Rust encoders (BC1/BC2/BC3/BC4/BC5/BC7 + uncompressed), full `.ztd` virtual+physical rebuild (resolution change, add/remove) with safe retail in-place fallback, and loose non-BCPack `.ttpf` (`<= 256 MiB`) ModManager deploy/backup/rollback (BCPack `.ttpf` strictly read + export only).
  - **3D Drawables, Fragments & Collisions (`.zdr` / `.zdd` / `.zft` / `.zbn` / `.zbd` — `v0.8.0`):** Interactive Three.js WebGL orbit viewport (wireframe + AABB), read-only `phBound` collision decoding & wireframe overlay toggle in Studio 3D (plus standalone `.zbn`/`.zbd` preview/export), direct **Materials → Inspect / Replace Texture** jump, and glTF 2.0 (`.glb`) export.
  - **Audio (`AWC` / `ADAT` — `v0.8.0`):** 200-bin peak waveform scrubber, persisted volume slider & mute toggle, WAV/Opus stream export, 1-click **Export All streams** for an entire bank, and WAV stream replacement.
  - **Metadata & Text (`PSIN`, `RBF0`, XML, JSON, `0DRP` GXT — `v0.8.0`):** Syntax-highlighted editor with in-editor Find/Replace (`Ctrl+F` / `Ctrl+H`), structured text table inspector, automatic local `PSIN` hash resolution via the harvester, and read-only hex + Shannon entropy fallback for unverified binaries.
- **Mod Manager & Pre-Flight:** Visual `mod.toml` creator/editor with live patch diff preview, named load-order presets (`mods/presets.json` with JSON import/export and missing-mod warnings), HTML5 drag-and-drop reordering, structural conflict auto-merge diagnostics, opt-in CTR/TOC re-encryption deploy flags, atomic deployment receipts, and rollback.
- **Retail `RPF9` Repack Engine (`v0.5.0`):** Preserves `COL_GROUP_TAG`, known inline/array columns, and Section B chunks (`3`, `4`, `11`) verbatim with locked entry order; keeps untouched AES-256-CTR entries bit-exact while edited entries default to cleartext (opt-in `reencrypt_ctr` / `reencrypt_toc`); supports recursive bottom-up nested `.rpf` repacking (`a.rpf::b.rpf`) up to `max_nested_depth`, and updates both `virtual_word` & `physical_word` when replacing native RAGE resources with a new `virtual_size`.
- **Studio 3D / Vehicle Garage & Pre-Import Native Preview (`v0.5.0` / `v0.8.0`):** Parses `.zft` fragments, skeletons, shader groups, and LOD0–3 with automatic companion `.ztd` + `.ttpf` PBR texture resolution, companion `.zbn`/`.zbd` collision wireframe overlay, Materials→Texture inspect/replace jump, rim swapping, paint recipes, liveries, and raw/assembled `.glb` export (export-only). Inspect external `.zft`/`.zdr`/`.zdd`/`.zbn`/`.zbd`/`.ztd`/`.rpf`/`.zip` packs or folders in Studio 3D *before* importing, stage 1-click **Replace Mode** mappings, or build non-destructive **`[[addon]]` packages**.
- **Side-by-Side 3D Diff & Hybrid VISE / OpenRage Deployment (`v0.5.0`):** Lazy-loaded synchronized dual Three.js diff in *Compare Original vs Staged* (`Δ tris`, `Δ verts`, `Δ bones`, `Δ mats`, `Δ LODs`, wireframe & AABB toggles), plus 4 deployment targets (`rpf9_rebuild`, `vise_loose` with `RSC8` loose headers in `mods/stream/`, `openrage_loose` with `mod.json`, and `hybrid`) with preflight, receipts, and 1-click rollback.
- **Local String Harvester & Structural Auto-Diff (`v0.5.0` / `v0.8.0`):** Streamed PE64 + archive harvester (text, XML, `PSIN`, `RBF0`, `GXT`) including mixed-case JOAAT / `hash64` `PSIN` target scanning with progress/cancel and TXT/TSV dictionary export (`Tools → Harvest Local Names…` or `vicevi harvest`); round-trip verified structural auto-diff export for GXT, JSON, and UTF-8 XML edits.
- **Read-Only Research / Experimental Mode (`v0.5.0`):** Opt-in Settings toggle (**OFF by default**) revealing a clickable amber `Research (RO)` status badge, read-only inspector dissectors (`PSIN`, `collision`, `BK2`, `SGD5`, `zscript`, `AWC` `0x02`/`0x05`, `.zdr`/`.zdd` LODs & shader group, generic binary fallback), and Section B/unknown TOC column hex samples. Never writes or repacks unverified formats.

---

## Security & Clean-Room Hygiene

- **Zero copyrighted content:** No game assets, executables, encryption keys, cipher tables, or copyrighted hash wordlists are distributed in this repository.
- **User-supplied key material:** Decryption tables/keys are discovered at runtime from your own legally obtained executable (`game_scarlett_master.exe` for Xbox Series X|S) or loaded from user-supplied `tables.bin` / `keys.bin`.
- **Zero `unsafe` Rust code:** Enforced automatically in CI on every commit and pull request.
- **Strict Offline CSP:** Inter and JetBrains Mono variable fonts are bundled locally (zero Google Fonts network requests) with a strict `'self'` Content Security Policy.
- **Automatic SHA-256 Verified Updates:** Silent background update checks and downloads at startup validate
  mandatory `SHA256SUMS.txt` digests from the compile-time official release repository (`baragouinneur/ViceVI`),
  delete mismatched files immediately, re-hash right before install (TOCTOU guard), auto-detect Windows
  (`NSIS /S`, `MSI /passive`, Portable swap) and Linux (`AppImage` / Portable atomic swap), and offer a discreet
  1-click **Restart for vX.Y.Z** pill with automatic relaunch (zero GitHub secrets required).
- **Path Containment:** Archive extraction, batch export, mod ZIP installation, and OS file manager reveal enforce strict canonical path containment against traversal (`..`) and Zip-Slip attacks.

---

## Workspace Architecture

| Crate / App                                        | Purpose                                                                                                                                                                           |
|:---------------------------------------------------|:----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| [`crates/vicevi-crypto`](crates/vicevi-crypto)     | Platform profiles, table-form AES-256, striped AES-256-CTR, RSA-2048 double-SHA-256 verifier, PE64 shape scanner, `tables.bin`/`keys.bin` loader                                  |
| [`crates/vicevi-rpf9`](crates/vicevi-rpf9)         | Clean-room `RPF9` (`9FPR`) reader, lazy positioned I/O, chunk formats 2/3/4, 4 storage forms, `RSC8` loose resources, integrity verification, in-place patching & archive rebuild |
| [`crates/vicevi-names`](crates/vicevi-names)       | Dual-source MurmurHash3-64 / JOAAT-32 hash registry (importable dictionaries, local string harvester, custom user labels)                                                         |
| [`crates/vicevi-assets`](crates/vicevi-assets)     | Asset codecs & viewers: `.ztd`/`.ttpf` textures (PNG/DX10 DDS), `PSIN`/`RBF0`/XML/JSON/GXT, `.zdr`/`.zdd` → `.glb` 3D models, `AWC` audio, and bounded raw hex inspector          |
| [`crates/vicevi-index`](crates/vicevi-index)       | Multi-profile management, moved-folder relinking, persistent SQLite WAL + FTS5 indexer with pause/resume/cancel, whitelisted SQL sorting, and fuzzy search                        |
| [`crates/vicevi-mods`](crates/vicevi-mods)         | Edit Mode `ChangeSet` sandbox (`mods/workspace/`), `mod.toml` v2 packaging, SHA-256 structural patching, conflict detection, pre-flight check, atomic deploy & rollback           |
| [`crates/vicevi-fixtures`](crates/vicevi-fixtures) | Zero-copyright synthetic GTA VI directory generator (PE64 exe, signed+encrypted RPF9s, textures, PSIN, GXT, RBF0, drawable, AWC)                                                  |
| [`crates/vicevi-cli`](crates/vicevi-cli)           | Standalone CLI (`fixtures`, `detect`, `profile`, `index`, `harvest`, `ls`, `search`, `info`, `verify`, `extract`, `convert`, `mod`)                                               |
| [`apps/desktop`](apps/desktop)                     | Tauri 2 Rust IPC backend + React/TypeScript desktop studio (see [DESIGN.md](DESIGN.md))                                                                                           |

---

## Quickstart & Development

### Download a Pre-Built Release
Pre-built installers and portable executables for **Windows (`x86_64`)**, **macOS**, and **Linux (`x86_64`)** along with `SHA256SUMS.txt` are published on [GitHub Releases](https://github.com/baragouinneur/ViceVI/releases).

### Build from Source

Prerequisites: **Rust 1.89+**, **Node.js 22+**, **pnpm 10+**, and Tauri 2 OS prerequisites.

```bash
# 1. Install UI dependencies & build the offline React bundle
pnpm --dir apps/desktop/ui install --frozen-lockfile
pnpm --dir apps/desktop/ui run build

# 2. Run strict clippy + full Rust workspace test suite
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 3. Launch the Tauri 2 desktop app in dev mode (or build release binary)
cargo run -p vicevi-desktop
```

### Synthetic Demo CLI Smoke Test (No Game Files Needed)

```bash
cargo run -p vicevi-cli -- fixtures generate /tmp/vicevi-smoke
cargo run -p vicevi-cli -- verify /tmp/vicevi-smoke --deep
cargo run -p vicevi-cli -- profile add smoke /tmp/vicevi-smoke
cargo run -p vicevi-cli -- index smoke
cargo run -p vicevi-cli -- search smoke "version"
```

You can also click **Launch Dev Sandbox** directly inside the desktop app on first run or from *File → Launch Dev Sandbox* to explore a complete zero-copyright synthetic RPF9 environment.

---

## License

MIT — see [LICENSE](LICENSE).
