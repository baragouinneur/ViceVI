# ViceVI Roadmap (`v0.5.0` to `v1.0.0` and Beyond)

Living roadmap tracking ViceVI's category-by-category progression toward a complete OpenIV-style explorer, asset studio, and mod toolkit for **Grand Theft Auto VI** (`RPF9` / RAGE 9).

See [SPEC_COVERAGE.md](SPEC_COVERAGE.md) for the verified format matrix and [README.md](../README.md) for architecture and build instructions.

---

## Vision & Principles

- **Clean-room MIT & zero `unsafe` Rust:** No copyrighted assets, keys, cipher tables, or proprietary SDKs; zero `unsafe` Rust blocks enforced in CI.
- **Offline-first CSP:** Local fonts and zero unexpected external network calls.
- **Verified-only parsing & writing:** Undocumented fields degrade cleanly to read-only inspection (`UnverifiedRaw`) instead of guessing layouts.
- **Xbox Series X|S first (`game_scarlett_master.exe`):** `v1.0.0` targets a complete OpenIV-style workflow on Xbox Series X|S, validated per milestone against a real Xbox Series dump (`exe + .rpf + .ttpf + bcpack-tables.bin`). PC (`GTA6.exe`) and PS5 (`eboot.bin`) move to **`v1.1+`** once real builds exist.
- **Hybrid-first deployment:** First-class support for both loose overrides (`vise_loose` / `openrage_loose` for add-ons and fast iteration) and `rpf9_rebuild` (for classic archive replacements).
- **3D asset priority:** Vehicles (`.zft`) and props/objects (`.zdr`/`.zdd`) first; peds/characters (skinning/animations) are secondary.
- **One category at a time & release cadence:** Close each category cleanly before starting the next (simpler high-visual-impact features ahead of 3D compilation and add-on metadata writing). **1 completed category = CI-green PR(s) + updated `docs/ROADMAP.md` checkboxes + 1 tagged GitHub Release** (`v0.6.0`, `v0.7.0`, ...).

---

## Current Baseline — `v0.8.0` (Completed)

- [x] **Explorer & Workbench:** 3-pane desktop studio (`EN`/`FR`), virtualized list and grid views, SQL sorting/filtering (including **Vehicles** filter), FTS5/fuzzy global search, right-click context menus, favorites/recents, async batch extraction, and offline Dev Sandbox.
- [x] **Retail `RPF9` Crypto & Repack:** Retail PE64 `.rdata` key scanner, external `tables.bin`/`keys.bin` + `enc_tables.bin`/`toc_ivs.json` loaders, zero-key-leak Retail Diagnostic modal, streaming AES-256-CTR pass-through, preserved `COL_GROUP_TAG`/inline/array columns and Section B chunks, nested `.rpf` repack (`a.rpf::b.rpf`), and `virtual_word`/`physical_word` updates.
- [x] **Textures (Complete Pipeline — `v0.7.0`):** `.ztd` dictionary and `.ttpf` (`RDS5`/`ETPF`) viewing, RGBA channel toggles, pan/zoom viewport (`0.25x..8x`, pixelated zoom `>=2x`), mipmap selector (`Mip 0..N`), PNG/DX10 `.dds` export, 1-click **Export All (PNG / DDS)**, `bcpack-tables.bin` integration for Xbox BCPack decoding (BCPack `.ttpf` strictly read + export only), DXGI preview decoders for BC1–BC7 (incl. BC2 & BC6H_TYPELESS), RGBA8/BGRA8/R8/A8/R8G8/R16/R10G10B10A2, and tone-mapped HDR (`R16G16B16A16_FLOAT`, `R16G16F`, `R32F`), pure-Rust encoders (BC1/BC2/BC3/BC4/BC5/BC7 + uncompressed), full `.ztd` virtual+physical rebuild (resolution change, add/remove) with safe retail in-place fallback, and loose non-BCPack `.ttpf` (`<= 256 MiB`) ModManager deploy, SHA-256 backups & 1-click rollback.
- [x] **3D & Vehicle Studio (Read / Export / Polish — `v0.8.0`):** `.zdr`, `.zdd`, and `.zft` fragment/skeleton/shader/LOD0–3 parsing, read-only `.zbn`/`.zbd` (`phBound`) collision decoding and wireframe overlay toggle in Studio 3D + standalone `.zbn`/`.zbd` preview/GLB export, automatic companion `.ztd` + `.ttpf` PBR texture resolution, direct **Materials → Inspect / Replace Texture** jump with Studio reload, and raw/assembled glTF 2.0 (`.glb`) export. [VehicleStudioModal.tsx](../apps/desktop/ui/src/components/VehicleStudioModal.tsx) includes bone overlay (`showBones`), collision overlay (`showCollision`), live bone posing, studio lighting presets, PBR/normals/wireframe render modes, rim swap, paint recipes, liveries, and the **Materials** tab.
- [x] **External Native Import, 3D Diff & Hybrid Deploy:** Pre-import Studio 3D preview for external `.zft`/`.zdr`/`.zdd`/`.ztd`/`.rpf`/`.zip` packs (with `RSC8` auto-unwrap), 1-click **Replace Mode**, non-destructive `[[addon]]` packages in `mod.toml`, lazy synchronized side-by-side 3D Diff (`ModelDiffViewer.tsx`), and 4 deploy modes (`rpf9_rebuild`, `vise_loose`, `openrage_loose`, `hybrid`) with SHA-256 backups and 1-click rollback.
- [x] **Audio, Metadata, Harvester & Research Mode (`v0.8.0`):** `AWC` PCM16/Opus preview, volume/mute control (persisted), 1-click **Export All streams**, export & WAV replacement (plus XMA2 extract), `RBF0`/`0DRP` GXT/XML/JSON edit + structural auto-diff + in-editor `Ctrl+F`/`Ctrl+H` Find/Replace, `PSIN` read-only XML/schema view with automatic local harvester hash resolution (`psin_stats`), local PE64 + archive string harvester, and opt-in read-only Research Mode.

---

## `v0.6.0` — Category 1: Windows / OpenIV-Style Explorer (Completed)

Finish navigation and visual browsing so exploring Xbox Series game files feels like Windows Explorer.

- [x] **Breadcrumb path bar & navigation history:** Clickable archive/folder path segments with Back, Forward, and Up-folder controls (`Alt+Left`, `Alt+Right`, `Backspace`).
- [x] **Virtual subfolders inside `.rpf` archives (Tree / Flat toggle):** Default **Virtual Folder Tree** in [ExplorerView.tsx](../apps/desktop/ui/src/components/ExplorerView.tsx) grouping entries whose resolved path contains `/` into navigable folders (with an option to group unresolved `0x...` hashes into a dedicated virtual folder), plus a quick **Tree / Flat View toggle**.
- [x] **Browse & edit loose non-archive files in `game_dir`:** Extend [indexer.rs](../crates/vicevi-index/src/indexer.rs) to discover loose non-`.rpf`/non-`.ttpf` files (`.xml`, `.meta`, `.cfg`, `.json`, `.bk2`, etc.) with preview and sandbox text/XML/JSON editing (hybrid/loose deploy with SHA-256 backup), keeping unverified binaries strictly read-only.
- [x] **On-demand lazy thumbnails in Grid View:** Render the 1st texture or a 2x2 mosaic only for visible viewport items inside a size-bounded per-profile disk cache; show a generic icon for large `.ttpf` stores until opened.

---

## `v0.7.0` — Category 2: Complete Textures Pipeline (100% — Completed)

Finish texture reading, inspection UX, DDS/PNG exporting, and safe editing across `.ztd` and loose `.ttpf`.

- [x] **Remaining DXGI RGBA preview decoders:** Implement RGBA preview decoding for `BC2`, tone-mapped `R16G16B16A16_FLOAT`, `R10G10B10A2`, `R16G16F`, `R32F`, `R8G8`, and `R16` in [codec.rs](../crates/vicevi-assets/src/texture/codec.rs).
- [x] **Texture Inspector UX:** Add pan/zoom, a mipmap level selector (`Mip 0..N`), and a 1-click **Export All (PNG / DDS)** button in [TextureInspector.tsx](../apps/desktop/ui/src/components/inspector/TextureInspector.tsx).
- [x] **Advanced `.ztd` editing with safe fallback:** Support resolution-changing replacement (for example `512` to `2048`) plus adding/removing textures via full virtual + physical rebuild in [ztd.rs](../crates/vicevi-assets/src/texture/ztd.rs), falling back safely to in-place mode whenever a retail `.ztd` contains unknown fields or `tile_mode != 5`.
- [x] **`.ttpf` scope & loose deployment:** Keep **BCPack-compressed `.ttpf` stores strictly read + export (PNG / DDS / Export All) only**; add full [ModManager](../crates/vicevi-mods/src/manager.rs) deployment, SHA-256 backups, and rollback for non-BCPack loose `.ttpf` stores `<= 256 MiB`.

---

## `v0.8.0` — Category 3: Complete 3D Inspection, Audio & Metadata Polish (Completed)

Close remaining read-only viewing gaps and daily inspector ergonomics without duplicating features already shipped in `v0.5.0`.

- [x] **Collision wireframe overlay (`.zbn` / `.zbd`):** Read-only collision decoding and wireframe overlay toggle in Studio 3D.
- [x] **Direct Material -> Texture jump:** Jump directly from an entry in the Studio 3D **Materials** tab to inspect or replace the linked texture.
- [x] **Audio inspector polish (`AWC`):** Volume control and 1-click **Export All streams** for an `AWC` bank in [AudioInspector.tsx](../apps/desktop/ui/src/components/inspector/AudioInspector.tsx).
- [x] **Metadata & `PSIN` polish:** In-editor find/replace (`Ctrl+F`) for large XML/JSON/GXT files and richer automatic `PSIN` hash resolution via the local harvester.

---

## `v0.9.0` — Category 4: Custom 3D Import (`.glb` -> `.zdr` / `.zdd` / `.zft`)

Compile custom 3D models created in Blender or other DCC tools back into verified RAGE 9 binary formats. `v0.9.0` focuses **100% on glTF 2.0 (`.glb`) + RAGE 9 JSON `extras`**, prioritizing vehicles (`.zft`) and props/objects (`.zdr`/`.zdd`) ahead of peds/characters.

- [ ] **Donor / Template compiler first (Phase 4a):** Start from a verified retail `.zdr` / `.zft` donor (preserving verified shaders, flags, `crSkeletonData`, and physics) and inject quantized geometry (format 66/99, octahedral normals, `snorm16x2` UVs), clustered meshlet index buffers, recomputed AABB/bounding spheres, and embedded `.ztd` textures from `.glb`.
- [ ] **From-scratch compilation (Phase 4b):** Expand validated `.glb` compilation toward standalone `.zdr` / `.zdd` and `.zft` generation once donor round-trips are proven on retail Xbox Series dumps.

### 3D Interchange Format Decision: glTF 2.0 (`.glb`) vs `.fbx` vs OpenUSD vs `.obj`

| Format | Role in ViceVI | Rationale |
|:-------|:---------------|:----------|
| **glTF 2.0 (`.glb`)** | **Primary format (`v0.9.0`)** | Open Khronos standard; self-contained binary carrying geometry, skeleton, skinning, native metallic-roughness PBR, and embedded textures; lossless round-trip symmetry with ViceVI's existing `.glb` exporter; standard JSON `extras` preserve RAGE 9 shader/LOD/bone metadata as Blender Custom Properties; clean-room MIT / zero-`unsafe` Rust parsing via `gltf`. |
| **`.fbx`** | **Post-`v1.0` optional bridge (`v1.1+`)** | Proprietary Autodesk format whose official C++ SDK conflicts with ViceVI's clean-room MIT / zero-`unsafe` Rust policy; multiple incompatible versions; recurring axis/scale (`cm` vs `m`, Y-up vs Z-up) and legacy Phong/Lambert PBR conversion pitfalls. Deferred to an optional secondary bridge (pure-Rust parser or local Blender CLI) for 3ds Max / Maya / ZModeler3 workflows. |
| **OpenUSD (`.usd` / `.usdz`)** | **Post-`v1.0` map/scene option (`v1.1+`)** | Heavy C++ runtime (poor fit for lightweight Tauri + zero-`unsafe` Rust) with incomplete pure-Rust `UsdSkel`/material tooling. Best reserved for future large multi-instance map/scene exports (`.zmap`), not single vehicles or props. |
| **`.obj`** | **Not recommended** | Too limited: lacks skeletons, skinning, object hierarchy, and modern PBR material definitions. |

---

## `v1.0.0` — Category 5: Full Xbox Series Add-ons

Complete end-to-end native Xbox Series add-on authoring alongside the hybrid deployment pipeline shipped in `v0.5.0`.

- [ ] **Add-on / DLC pack wizard & metadata generation:** Guided creation of standalone add-on packs with verified XML, `RBF0`, and `0DRP`/GXT registration files.
- [ ] **Retail `.rpf` entry addition from UI & `ModManager`:** Extend [write.rs](../crates/vicevi-rpf9/src/write.rs) and [manager.rs](../crates/vicevi-mods/src/manager.rs) to safely add brand-new entries into retail archives carrying indexed Section B chunks or preserved TOC columns, complementing `vise_loose` / `openrage_loose`.
- [ ] **Strict `verified-only` gate on `PSIN` writing:** Enable `PSIN` binary writing (`.ztyp`/`.zmap`/`.zmt`) in `v1.0.0` *only* if `LSNS`, `LGID`, `LRSC`, and `CHKS` are 100% proven on retail Xbox; otherwise `v1.0.0` ships cleanly without unverified `PSIN` writing.

---

## `v1.1+` — Post-`v1.0` Expansion

- [ ] **PC (`GTA6.exe`) profile activation:** Enable `PlatformKind::PcFuture` (linear texture layout, PC keys/extension prefixes) once a real PC build is available for verification.
- [ ] **PS5 (`eboot.bin`) exploration (optional):** Verify PS5 tiling and archive headers once real samples are available.
- [ ] **Optional `.fbx` import bridge:** Normalize `.fbx` assets into the same internal scene IR via a pure-Rust parser or optional local Blender CLI step.
- [ ] **Companion Blender add-on:** Lightweight Blender panel exposing RAGE 9 `extras` (shader names, LOD slots, collision/bone flags) on top of `.glb` export.
- [ ] **Optional OpenUSD (`.usd` / `.usdz`) map/scene export:** Explore scene-scale `.zmap` export for Blender, Unreal, or Omniverse once core modding is complete.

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
