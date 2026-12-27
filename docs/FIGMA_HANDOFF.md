# ViceVI — Figma Handoff Specification (Phase 2 UI)

Phase 1 backend, CLI, synthetic fixtures, SQLite indexer, mod engine, and Tauri 2 IPC contracts (`apps/desktop/ui/src/types/vicevi.ts` and `apps/desktop/ui/src/api/vicevi.ts`) are complete and verified.

This document lists every **screen**, **panel**, **state**, and **component** needed in your Figma files so Phase 2 can implement the visual desktop UI directly against the typed Tauri IPC client.

---

## 1. Core Screens & Views

1. **First-Run / Profile Onboarding**
   - Auto-detected GTA VI installations list (`detectInstallations()`)
   - Manual folder picker (`addProfile()`) + platform selector (`xbox_series`, `ps5`, `pc_future`)
   - "Create Synthetic Demo Workspace" action (`createDemoProfile()`) for testing without game files
   - Multi-profile switcher dropdown in top bar (`getProfiles()`, `setActiveProfile()`)

2. **Moved-Directory / Missing Executable Banner & Relink Dialog**
   - Triggered when `validateProfile()` returns `moved_or_missing`, `missing_executable`, or `no_archives`
   - Relink folder picker (`relinkProfile()`)
   - Optional external `tables.bin` / `keys.bin` file inputs

3. **Persistent Indexing Progress Bar / Drawer**
   - Driven by live `vicevi://index-progress` events (`IndexProgress` DTO)
   - Shows: state pill (`running`, `paused`, `cancelled`, `completed`, `failed`), phase, current archive path, archives done/total, skipped unchanged count, entries indexed, ETA seconds, warnings expandable list
   - Controls: **Pause**, **Resume**, **Cancel**, **Full Reindex**
   - Must stay non-blocking so users can browse already-indexed archives while scanning runs

4. **Main Explorer Workspace (3-Pane Recommended Layout)**
   - **Left Sidebar:** Archive/VFS tree (`listArchives()`), status badges (`ok`, `corrupt`, `locked`), encryption lock icon, nested `.rpf` expansion, quick filter tabs (`All`, `Textures`, `Models`, `Audio`, `Metadata`, `Mods`)
   - **Center Virtualized Table:** File entries (`listArchiveEntries()`, `searchEntries()`), instant global
     search bar (supports filename, extension, asset kind, coverage filter, and `0x...` Murmur3/JOAAT hashes,
     plus fuzzy fallback indicator badge), columns: Name, Kind, Coverage Badge (`verified` / `partial` /
     `unverified_raw`), Storage Form, Stored Size, Decoded Size, Name Source (`custom_label` / `harvested` /
     `dictionary` / `unresolved`)
   - **Right Inspector / Preview Pane** (collapsible / pop-out option): dispatches by `AssetPreview.payload.type`

5. **Asset Previewers & Editors**
   - **Texture Gallery & Inspector (`type: "textures"`):** Grid/list of textures inside `.ztd` or `.ttpf`, RGBA / R / G / B / A channel selector, mip dropdown, dimensions/DXGI/tile mode metadata, PNG/DDS export & drop-to-replace actions
   - **Metadata & Text Editor (`type: "text"`):** Syntax-highlighted XML/JSON/text viewer, read-only banner when `editable === false` (e.g., PSIN with unverified sections), inline edit + line diff preview + stage change action (`stageTextEdit()`)
   - **Text Table / GXT Editor (`type: "text_table"`):** Searchable hash/label key-value table with inline value editing
   - **3D Model Viewport (`type: "model"`):** Interactive Three.js WebGL orbit viewport consuming `glb_base64` (wireframe/solid toggle, bounding box, vertex/triangle counts, read-only v1 badge, Export `.glb`)
   - **Audio Bank Player (`type: "audio"`):** Stream list (`PCM16`, `Opus`, `Fourier IR`, `XMA2`), 200-bin peak waveform scrubber (`waveform_peaks`), play/pause/loop controls, duration/rate metadata, export WAV/Opus/XMA & replace with WAV
   - **Unverified / Raw Hex Inspector (`type: "raw"`):** Spec-coverage warning banner, SHA-256, magic ASCII/hex, Shannon entropy meter, paginated hex dump (`hex_lines`), raw extract button

6. **Edit Mode Bar & Changeset Drawer**
   - Prominent **Edit Mode** toggle bar (`setEditMode()`) indicating mirrored `mods/workspace/` safety guarantee (originals untouched)
   - Drawer listing `StagedChange[]` (`getEditWorkspace()`), per-item Revert (`revertStagedChange()`), Export as `mod.toml` package

7. **Mod Manager & Pre-Flight / Conflict Dialog**
   - Installed mod list (`listMods()`), drag/button load-order reordering, enable/disable toggles (`setModEnabled()`), Install Folder/Zip (`installModFolder()`)
   - **Pre-Flight Check (`checkDeploy()`):** Per-archive mode pill (`in_place_signed`, `full_rebuild`, `refused`), conflict list distinguishing `auto_merge_structural` vs `last_mod_wins`, detailed refusal diagnostics
   - **Deploy & Rollback (`deployMods()`, `rollbackDeploy()`):** Target folder selector (ViceVI mods / compatibility layer mods dir / custom dir), explicit confirmation modal if mutating originals, deployment receipts & 1-click rollback

8. **Settings & Hash Dictionaries**
   - Profile paths, key-source status (`runtime-exe`, `external-tables-keys`, `none`), indexing depth limit
   - Import community hash dictionary (`importNameDictionary()`), custom label manager (`setCustomLabel()`)

---

## 2. IPC Contract & Key Types

All commands and TypeScript DTOs live in:
- `apps/desktop/ui/src/types/vicevi.ts`
- `apps/desktop/ui/src/api/vicevi.ts`
- `apps/desktop/src-tauri/src/commands.rs`

## 3. Recommended Design Tokens & States to Include in Figma
- Dark theme primary (with optional light theme)
- Semantic badge colors for:
  - Spec coverage: `verified` (green), `partial` (amber), `unverified_raw` (muted slate/red-outline)
  - Edit Mode active indicator (unmistakable accent strip)
  - Archive status: `ok`, `corrupt`, `locked`, `encrypted`
  - Mod deploy mode: `in_place_signed`, `full_rebuild`, `refused`
- Empty, loading, paused-indexing, error, and confirmation-modal variants.
