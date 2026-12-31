# ViceVI Roadmap (`v0.5.0` to `v1.0.0`)

Living roadmap tracking ViceVI's category-by-category progression toward a complete OpenIV-style explorer, asset studio, and mod toolkit for **Grand Theft Auto VI** (`RPF9` / RAGE 9).

See [SPEC_COVERAGE.md](SPEC_COVERAGE.md) for the verified format matrix and [README.md](../README.md) for architecture and build instructions.

---

## Vision & Principles

- **Clean-room MIT & zero `unsafe` Rust:** No copyrighted assets, keys, cipher tables, or proprietary SDKs; zero `unsafe` Rust blocks enforced in CI.
- **Offline-first CSP:** Local fonts and zero unexpected external network calls.
- **Verified-only parsing & writing:** Undocumented fields degrade cleanly to read-only inspection (`UnverifiedRaw`) instead of guessing layouts.
- **Xbox Series X|S first (`game_scarlett_master.exe`):** Finish core explorer, texture, 3D, audio, metadata, and authoring workflows on Xbox Series before activating PC (`GTA6.exe`) and PS5 (`eboot.bin`) profiles once verified builds are available.
- **One category at a time:** Close each category cleanly before starting the next, prioritizing simpler high-visual-impact features ahead of complex 3D compilation and add-on metadata writing.

---

## Current Baseline — `v0.5.0` (Completed)

- [x] **Explorer & Workbench:** 3-pane desktop studio (`EN`/`FR`), virtualized list and grid views, SQL sorting/filtering (including **Vehicles** filter), FTS5/fuzzy global search, right-click context menus, favorites/recents, async batch extraction, and offline Dev Sandbox.
- [x] **Retail `RPF9` Crypto & Repack:** Retail PE64 `.rdata` key scanner, external `tables.bin`/`keys.bin` + `enc_tables.bin`/`toc_ivs.json` loaders, zero-key-leak Retail Diagnostic modal, streaming AES-256-CTR pass-through, preserved `COL_GROUP_TAG`/inline/array columns and Section B chunks, nested `.rpf` repack (`a.rpf::b.rpf`), and `virtual_word`/`physical_word` updates.
- [x] **Textures (Core):** `.ztd` dictionary and `.ttpf` (`RDS5`/`ETPF`) viewing, RGBA channel toggles, PNG & DX10 `.dds` export, `bcpack-tables.bin` integration for Xbox BCPack decoding, pure-Rust PNG encoders for BC1/BC3/BC4/BC5/BC7 + uncompressed formats with box-filtered mipmaps, and sandbox replacement with opt-in auto-resize.
- [x] **3D & Vehicle Studio (Read / Export):** `.zdr`, `.zdd`, and `.zft` fragment/skeleton/shader/LOD0–3 parsing, automatic companion `.ztd` + `.ttpf` PBR texture resolution, Studio 3D / Vehicle Garage (rim swap, paint recipes, liveries), and raw/assembled glTF 2.0 (`.glb`) export.
- [x] **External Native Import, 3D Diff & Hybrid Deploy:** Pre-import Studio 3D preview for external `.zft`/`.zdr`/`.zdd`/`.ztd`/`.rpf`/`.zip` packs (with `RSC8` auto-unwrap), 1-click **Replace Mode**, non-destructive `[[addon]]` packages in `mod.toml`, lazy synchronized side-by-side 3D Diff (`ModelDiffViewer.tsx`), and 4 deploy modes (`rpf9_rebuild`, `vise_loose`, `openrage_loose`, `hybrid`) with SHA-256 backups and 1-click rollback.
- [x] **Audio, Metadata, Harvester & Research Mode:** `AWC` PCM16/Opus preview, export & WAV replacement (plus XMA2 extract), `RBF0`/`0DRP` GXT/XML/JSON edit + structural auto-diff, `PSIN` read-only XML view, local PE64 + archive string harvester, and opt-in read-only Research Mode.

---

## `v0.6.0` — Category 1: Windows / OpenIV-Style Explorer

Finish navigation and visual browsing so exploring game archives feels like Windows Explorer.

- [ ] **Breadcrumb path bar & navigation history:** Clickable archive/folder path segments with Back, Forward, and Up-folder controls (`Alt+Left`, `Alt+Right`, `Backspace`).
- [ ] **Virtual subfolders inside `.rpf` archives:** Automatically group entries whose resolved path contains `/` into navigable virtual folders in [ExplorerView.tsx](../apps/desktop/ui/src/components/ExplorerView.tsx).
- [ ] **Index loose non-archive files in `game_dir`:** Extend [indexer.rs](../crates/vicevi-index/src/indexer.rs) to discover and browse loose `.xml`, `.meta`, `.cfg`, `.json`, `.bk2`, and other files alongside `.rpf` and `.ttpf` stores.
- [ ] **Real thumbnails in Grid View:** Cache decoded preview thumbnails for `.ztd`/`.ttpf` entries instead of generic file icons, with a quick-preview shortcut.

---

## `v0.7.0` — Category 2: Complete Textures Pipeline (100%)

Finish texture reading, inspection UX, DDS/PNG exporting, and safe editing across `.ztd` and loose `.ttpf`.

- [ ] **Remaining DXGI RGBA preview decoders:** Implement RGBA preview decoding for `BC2`, tone-mapped `R16G16B16A16_FLOAT`, `R10G10B10A2`, `R16G16F`, `R32F`, `R8G8`, and `R16` in [codec.rs](../crates/vicevi-assets/src/texture/codec.rs).
- [ ] **Texture Inspector UX:** Add pan/zoom, a mipmap level selector (`Mip 0..N`), and a 1-click **Export All (PNG / DDS)** button in [TextureInspector.tsx](../apps/desktop/ui/src/components/inspector/TextureInspector.tsx).
- [ ] **Advanced `.ztd` editing:** Support resolution-changing texture replacement (for example `512` to `2048`) and adding a brand-new texture entry inside an existing `.ztd` dictionary in [ztd.rs](../crates/vicevi-assets/src/texture/ztd.rs).
- [ ] **Loose `.ttpf` deployment & rollback:** Add full [ModManager](../crates/vicevi-mods/src/manager.rs) deployment, SHA-256 backups, and rollback for modified loose `.ttpf` stores.

---

## `v0.8.0` — Category 3: Complete 3D Inspection, Audio & Metadata Polish

Close remaining read-only viewing and day-to-day inspector ergonomics gaps.

- [ ] **3D skeleton overlay:** Optional `SkeletonHelper` bone visualization toggle in the 3D viewport for `.zdr`/`.zft` assets with `crSkeletonData`.
- [ ] **Collision wireframe overlay:** Read-only `.zbn`/`.zbd` collision decoding and wireframe overlay toggle in Studio 3D.
- [ ] **Detailed material & shader inspector:** Per-mesh material list showing shader name, parameter bindings, and linked texture previews.
- [ ] **Audio inspector polish:** Volume control and 1-click batch export of all streams inside an `AWC` bank in [AudioInspector.tsx](../apps/desktop/ui/src/components/inspector/AudioInspector.tsx).
- [ ] **Metadata & `PSIN` polish:** In-editor find/replace (`Ctrl+F`) for large XML/JSON/GXT files and improved automatic `PSIN` hash resolution via the local harvester.

---

## `v0.9.0` — Category 4: Custom 3D Import (`.glb` -> `.zdr` / `.zdd` / `.zft`)

Compile custom 3D models created in Blender or other DCC tools back into verified RAGE 9 binary formats.

- [ ] **Phase 4a — `.glb` -> `.zdr` / `.zdd` compiler:** Quantize vertex attributes (format 66/99, octahedral normals, `snorm16x2` UVs), generate clustered meshlet index buffers, recompute AABB and bounding spheres, and wire shader groups plus embedded `.ztd` dictionaries.
- [ ] **Phase 4b — `.glb` -> `.zft` compiler:** Compile custom vehicles and fragments including `crSkeletonData` bone hierarchies, damage groups, wheel attachments, LOD0–3, and PBR materials.
- [ ] **Post-`v0.9` comfort tool (optional):** Lightweight companion Blender add-on exposing RAGE 9 custom properties (shader names, LOD slots, collision/bone flags) over `.glb` export.

### 3D Interchange Format Decision: glTF 2.0 (`.glb`) vs `.fbx` vs `.obj`

| Format | Role in ViceVI | Rationale |
|:-------|:---------------|:----------|
| **glTF 2.0 (`.glb`)** | **Primary interchange format** | Open Khronos standard; self-contained binary carrying geometry, skeleton, skinning, native metallic-roughness PBR, and embedded textures; lossless round-trip symmetry with ViceVI's existing `.glb` exporter; standard JSON `extras` preserve RAGE 9 shader/LOD/bone metadata as Blender Custom Properties; clean-room MIT / zero-`unsafe` Rust parsing via `gltf`. |
| **`.fbx`** | **Optional secondary import bridge** | Proprietary Autodesk format whose official C++ SDK conflicts with ViceVI's clean-room MIT / zero-`unsafe` Rust policy; multiple incompatible versions; recurring axis/scale (`cm` vs `m`, Y-up vs Z-up) and legacy Phong/Lambert PBR conversion pitfalls. Only useful as an optional import bridge (normalized into the same internal scene IR via a pure-Rust parser or an optional local Blender CLI step) for legacy 3ds Max / Maya / ZModeler3 workflows. |
| **`.obj`** | **Not recommended as main format** | Too limited: lacks skeletons, skinning, object hierarchy, and modern PBR material definitions. |

---

## `v1.0.0` — Category 5: Full Add-ons (`PSIN` Writing, Retail `.rpf` Add) & PC Support

Complete end-to-end native add-on authoring and prepare multi-platform parity once PC/PS5 builds are verifiable.

- [ ] **Verified `PSIN` binary writer:** Re-encode `.ztyp`/`.zmap`/`.zmt` files once unverified sections (`LSNS`, `LGID`, `LRSC`, `CHKS`) are proven, enabling automatic archetype and vehicle registration for add-ons.
- [ ] **Retail `.rpf` entry addition from UI & ModManager:** Extend [write.rs](../crates/vicevi-rpf9/src/write.rs) and [manager.rs](../crates/vicevi-mods/src/manager.rs) to safely add brand-new entries into retail archives carrying indexed Section B chunks or preserved TOC columns, complementing the `vise_loose`/`openrage_loose` modes shipped in `v0.5.0`.
- [ ] **Add-on / DLC pack wizard:** Guided creation of standalone add-on `.rpf` packs plus registration metadata.
- [ ] **PC (`GTA6.exe`) profile activation:** Enable `PlatformKind::PcFuture` (linear texture layout, PC keys/extension prefixes) once a real PC build is available for verification.
- [ ] **PS5 (`eboot.bin`) exploration (optional):** Verify PS5 tiling and archive headers once real samples are available.

---

## Cross-Session Handoff Guide

When starting a new development session or conversation:

1. Read this file (`docs/ROADMAP.md`) and [SPEC_COVERAGE.md](SPEC_COVERAGE.md) first to confirm the current shipped baseline and next unchecked milestone.
2. Pick one category/milestone at a time, implement it on a feature branch, and keep `docs/ROADMAP.md` checkboxes and `docs/SPEC_COVERAGE.md` grades updated in the same PR.
3. Run all workspace verification gates before committing or opening a PR:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm --dir apps/desktop/ui run test
pnpm --dir apps/desktop/ui run build
```
