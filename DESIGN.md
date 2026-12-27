---
name: "ViceVI — Apple Pro Dark"
description: "Dark-first desktop archive explorer and mod studio design system for ViceVI (GTA VI RPF9/RAGE 9), pairing carbon macOS-style studio surfaces with high-contrast acid-lime accents, warm-carbon Edit Mode sandbox cues, Inter UI typography, and JetBrains Mono tabular metadata."
---

# ViceVI Design System

## Overview

ViceVI is a precision desktop archive explorer, asset previewer, and mod studio for Grand Theft Auto VI
(`RPF9` / `RAGE 9` archives). The interface pairs familiar Windows desktop ergonomics—an integrated dark
`28px` menu bar (`File | Edit | View | Tools | Help`) and native OS file pickers—with Apple Pro studio surfaces
(Finder, Xcode, Logic Pro): matte carbon tonal layers, crisp 1px hairlines, a translucent `48px` unified action
toolbar (`Explorer | Mods`), a 3-pane workbench (`Sidebar | Explorer Table | Inspector`), and a singular
unmistakable **Acid-Lime (`#D8E32F`)** accent reserved for primary actions, active row selections, focus rings,
and Edit Mode sandbox controls.

- **Target audience:** Modders, 3D artists, audio/texture creators, and RAGE 9 archive researchers browsing RPF packages, inspecting assets, and managing non-destructive mod deployments.
- **Design style:** **Apple Pro Dark Precision Workbench + Classic Desktop Ergonomics** — low-glare neutral carbon surfaces (`#161618` to `#2C2C30`), subtle 1px structural borders (`#323236`), refined `6px`–`12px` corners, dense tabular lists, offline-bundled typography (`Inter` + `JetBrains Mono`), and zero decorative clutter.
- **Profile & Onboarding Flow:** Game profiles are configured on **First-Run Onboarding** (which can be skipped into a helpful **Explorer Empty State** when no game folder is selected) and managed or switched anytime inside **Settings** (or via `File → Switch / Manage Profiles` and the clickable Status Bar profile badge), keeping the main toolbar focused exclusively on **`Explorer | Mods`**.
- **Theme polarity:** Dark mode is the primary and default workspace polarity. Entering **Edit Mode**
  (`[data-edit-mode="true"]`) smoothly shifts the entire workspace—including the menu bar, toolbar, sidebar,
  table, and inspector—to a **Warm-Carbon Olive** surface ramp (`#1C1C12` to `#353427`) paired with a persistent
  sandbox banner so the user always knows edits are mirrored safely in `mods/workspace/` without touching
  original archives.

## Colors

Neutral carbon layers establish clear hierarchy between the main canvas (`#161618`), translucent chrome &
sidebars (`#1E1E20`), cards/table headers (`#1A1A1C`), elevated controls (`#262629`), and hover states
(`#2C2C30`). Acid-Lime (`#D8E32F`) is strictly reserved for primary CTAs, selected file rows/cards (with
`#161618` foreground for high contrast), active switches, focus rings, and waveform playheads.

- **Primary:** Acid-Lime (`#D8E32F` in dark mode, `#161618` foreground) for primary actions, selected explorer rows/cards, focus rings, progress fill, and Edit Mode indicators.
- **Semantic Status:**
  - **Verified / Success:** Apple Pro Green (`#30D158` on `#0D2E1A`) for `verified` spec coverage, `ok` archives, `in_place_signed` deploy mode, and diff additions.
  - **Partial / Warning:** Signal Amber (`#FFD60A` on `#2E2605`) for `partial` coverage, `full_rebuild` deploy mode, warnings, and JSON numeric tokens.
  - **Error / Refused / Corrupt:** Coral Red (`#FF6961` on `#3A1210`) for `corrupt`/`locked` archives, `refused` deploys, destructive hover states, and diff removals.
  - **Metadata / Shader Accent:** Soft Purple (`#DA8FFF` on `rgba(218,143,255,0.12)`) for syntax attributes/keys and special format badges.
- **Edit Mode Surface Shift (`[data-edit-mode="true"]`):** Background `#1C1C12`, Sidebar `#242419`, Surface `#212116`, Elevated `#2D2C20`, Hover `#353427`, Border `#3D3C2E`.

```yaml
colors:
  accent-lime: "#D8E32F"
  accent-fg: "#161618"
  success: "#30D158"
  on-success: "#0D2E1A"
  warning: "#FFD60A"
  on-warning: "#2E2605"
  danger: "#FF6961"
  on-danger: "#3A1210"
  purple-accent: "#DA8FFF"
  edit-mode-bg: "#1C1C12"
  edit-mode-sidebar: "#242419"
  edit-mode-surface: "#212116"
  edit-mode-elevated: "#2D2C20"
  edit-mode-hover: "#353427"
  edit-mode-border: "#3D3C2E"
  dark:
    primary: "#D8E32F"
    on-primary: "#161618"
    primary-container: "#353712"
    on-primary-container: "#D8E32F"
    secondary: "#DA8FFF"
    on-secondary: "#240B33"
    secondary-container: "#342042"
    on-secondary-container: "#F0D6FF"
    tertiary: "#30D158"
    on-tertiary: "#0D2E1A"
    tertiary-container: "#0D2E1A"
    on-tertiary-container: "#30D158"
    error: "#FF6961"
    on-error: "#3A1210"
    error-container: "#3A1210"
    on-error-container: "#FF6961"
    background: "#161618"
    on-background: "#F5F5F7"
    surface: "#1A1A1C"
    surface-dim: "#161618"
    surface-bright: "#2C2C30"
    surface-container-lowest: "#141417"
    surface-container-low: "#1A1A1C"
    surface-container: "#1E1E20"
    surface-container-high: "#262629"
    surface-container-highest: "#2C2C30"
    on-surface: "#F5F5F7"
    surface-variant: "#262629"
    on-surface-variant: "#A1A1A6"
    outline: "#8E8E93"
    outline-variant: "#323236"
    inverse-surface: "#F5F5F7"
    inverse-on-surface: "#161618"
    inverse-primary: "#5B6100"
  light:
    primary: "#5B6100"
    on-primary: "#FFFFFF"
    primary-container: "#E8F060"
    on-primary-container: "#1C1E00"
    secondary: "#7B32A8"
    on-secondary: "#FFFFFF"
    secondary-container: "#F3D9FF"
    on-secondary-container: "#2D0844"
    tertiary: "#127A2E"
    on-tertiary: "#FFFFFF"
    tertiary-container: "#C8F5D2"
    on-tertiary-container: "#062B10"
    error: "#C42B23"
    on-error: "#FFFFFF"
    error-container: "#FFDAD6"
    on-error-container: "#410002"
    background: "#F5F5F7"
    on-background: "#161618"
    surface: "#FFFFFF"
    surface-dim: "#E8E8ED"
    surface-bright: "#FFFFFF"
    surface-container-lowest: "#FFFFFF"
    surface-container-low: "#F5F5F7"
    surface-container: "#EEEEF2"
    surface-container-high: "#E4E4EA"
    surface-container-highest: "#D8D8E0"
    on-surface: "#161618"
    surface-variant: "#E4E4EA"
    on-surface-variant: "#515156"
    outline: "#76767C"
    outline-variant: "#D0D0D6"
    inverse-surface: "#161618"
    inverse-on-surface: "#F5F5F7"
    inverse-primary: "#D8E32F"
```

## Typography

ViceVI pairs **Inter** for crisp, legible desktop chrome and data tables with **JetBrains Mono** (using `font-variant-numeric: tabular-nums`) for RPF9/Murmur3/JOAAT hashes, byte offsets, hex dumps, file sizes, version tags, and keyboard shortcuts.

- **UI Sans (`Inter`):** Weights `400`, `500`, `600`, `700`. Base body size is `13px` (`line-height: 1.45`) for high desktop information density with antialiasing enabled.
- **Technical Mono (`JetBrains Mono`):** Weights `400`, `500`, `600`. Used at `10px`–`12px` for hex dumps, code/XML/JSON previews, hash columns, status counts, and `kbd` keycaps.

```yaml
typography:
  display-lg:
    fontFamily: "Inter"
    fontSize: 28px
    fontWeight: 700
    lineHeight: 34px
    letterSpacing: -0.02em
  headline-lg:
    fontFamily: "Inter"
    fontSize: 20px
    fontWeight: 600
    lineHeight: 26px
    letterSpacing: -0.015em
  headline-md:
    fontFamily: "Inter"
    fontSize: 15px
    fontWeight: 600
    lineHeight: 20px
    letterSpacing: -0.01em
  title-md:
    fontFamily: "Inter"
    fontSize: 13.5px
    fontWeight: 600
    lineHeight: 18px
    letterSpacing: -0.01em
  body-md:
    fontFamily: "Inter"
    fontSize: 13px
    fontWeight: 400
    lineHeight: 19px
    letterSpacing: 0px
  body-sm:
    fontFamily: "Inter"
    fontSize: 12.5px
    fontWeight: 400
    lineHeight: 18px
    letterSpacing: 0px
  label-lg:
    fontFamily: "Inter"
    fontSize: 12.5px
    fontWeight: 600
    lineHeight: 16px
    letterSpacing: 0px
  label-sm:
    fontFamily: "Inter"
    fontSize: 11.5px
    fontWeight: 500
    lineHeight: 15px
    letterSpacing: 0px
  mono-md:
    fontFamily: "JetBrains Mono"
    fontSize: 11.5px
    fontWeight: 400
    lineHeight: 17px
    letterSpacing: 0px
  mono-sm:
    fontFamily: "JetBrains Mono"
    fontSize: 11px
    fontWeight: 500
    lineHeight: 15px
    letterSpacing: 0px
  hex-xs:
    fontFamily: "JetBrains Mono"
    fontSize: 10px
    fontWeight: 400
    lineHeight: 15.5px
    letterSpacing: 0px
```

## Layout & Spacing

ViceVI uses a locked-viewport desktop shell (`100vw × 100vh`) composed of:
1. **Integrated Menu Bar (`28px`):** Classic dark Windows-style desktop menu bar (`File | Edit | View | Tools | Help`) docked flush at the top edge (`#1A1A1C` surface / `#212116` in Edit Mode, `1px solid` bottom border) with keyboard-accessible dropdown popovers (`Ctrl+O`, `F6`, `Ctrl+K`, `Ctrl+,`, `F5`) and a subtle right-aligned active profile / shortcut indicator.
2. **Top Action Toolbar (`48px`):** Translucent blurred chrome (`backdrop-filter: blur(12px)`), brand mark
   (`VI` + `ViceVI v0.2.0`), streamlined 2-tab workspace switcher (**`Explorer | Mods`** — `Profiles` is no
   longer a top-level tab), Explorer nav + breadcrumb pill, Spotlight-style search bar (`Ctrl+K` / `⌘K`),
   contextual primary action (`Extract` / `Install Mod`), canonical 2-state `Edit Mode` button, Inspector
   toggle, and Settings gear.
3. **Optional Sandbox Banner:** Appears directly below the toolbar in Edit Mode (`--accent-soft` fill + `--accent-border` bottom edge) showing the mirrored `mods/workspace/` path and quick Revert/Export controls.
4. **3-Pane Finder-Style Workbench (or Explorer Empty State):**
   - **Left Sidebar (`242px`, `220px` ≤ 1220px):** Archive VFS tree with collapsible nested `.rpf` nodes, status dots, quick asset-kind filter tabs, and bottom summary card (shows `0 RPF` / `No folder mounted` in Empty State).
   - **Center Main Pane (`minmax(0, 1fr)`):** Sticky sub-header + sortable virtualized file table with
     multi-select checkboxes (or responsive `176px` card grid) + optional bottom **Staged Changes Drawer**
     (`max-height: 210px`). When no GTA VI game folder is selected, renders the **Explorer Empty State** card
     with direct CTAs (*Select Game Folder*, auto-detected installs quick-pick, *Launch Dev Sandbox*,
     *Open Settings*).
   - **Right Inspector / Pre-Flight Pane (`372px` in Explorer, `344px` in Mods):** Collapsible previewer
     dispatching by asset type (Texture gallery with checkerboard, RGBA channels, `Export DDS` & `Replace PNG/DDS`
     dropzone; 3D WebGL viewport with dark radial studio backdrop; 200-bin Audio waveform scrubber with
     `Replace WAV`; syntax-highlighted XML/JSON editor; or Raw Hex & Shannon entropy meter).
5. **Bottom Status Bar (`30px`):** Engine/index status on the left, non-blocking live indexing progress strip (`110px` track + Pause/Resume/Cancel + warnings popover) in the center, and a **clickable active Profile badge** (opens Settings → Profiles; shows `No Profile Selected` in Empty State) + `Engine Status | Scan Status` on the right.

```yaml
spacing:
  gutter-xs: 4px
  gutter-sm: 8px
  gutter-md: 12px
  gutter-lg: 16px
  gutter-xl: 24px
  section: 32px
  menubar-height: 28px
  toolbar-height: 48px
  statusbar-height: 30px
  sidebar-width: 242px
  inspector-width: 372px
  preflight-width: 344px
```

## Elevation & Depth

Hierarchy is driven primarily by tonal surface stepping (`#161618` → `#1A1A1C` → `#1E1E20` → `#262629` → `#2C2C30`) separated by crisp `1px` borders (`#323236` and `rgba(50, 50, 54, 0.62)`). Drop shadows are reserved for floating layers (menu dropdowns, segmented active pills, toasts, warnings popover, and modals):
- **Small (`shadow-sm`):** `0 1px 2px rgba(0, 0, 0, 0.28)` — brand badge, active segmented buttons.
- **Medium (`shadow-md`):** `0 8px 24px rgba(0, 0, 0, 0.44)` — menu bar dropdowns, toast notifications.
- **Large (`shadow-lg`):** `0 20px 56px rgba(0, 0, 0, 0.60)` — modal dialogs, warnings popovers, overlay inspector drawer on narrow viewports.
- **Backdrop Blur:** `blur(12px)` on the unified top toolbar; `blur(4px)` over `rgba(0, 0, 0, 0.68)` on modal scrims.

## Shapes

Refined macOS-style corner radii scale cleanly from compact pills, menu items, and icon buttons (`5px`–`6px`) through buttons and inputs (`8px`) up to inspector frames (`10px`) and cards/modals (`12px`). Switches, status dots, progress tracks, and scrollbars use full pill rounding (`999px`).

```yaml
rounded:
  sm: 6px
  DEFAULT: 8px
  md: 8px
  lg: 10px
  xl: 12px
  full: 9999px
```

## Components & Interactive Patterns

- **Integrated Windows Menu Bar (`28px`, identical across all views):**
  - Flush top bar (`#1A1A1C` normal / `#212116` Edit Mode, `1px solid` bottom border) with 5 top-level menus (`12px` Inter medium, `4px 9px` padding, `5px` radius hover `#262629`):
    - **File:** Open Game Folder… (`Ctrl+O`), Switch / Manage Profiles…, Launch Dev Sandbox, Export Mod Package…, Exit.
    - **Edit:** Toggle Edit Mode (`F6`), Stage Asset Replacement…, Revert Staged Changes, Select All (`Ctrl+A`), Clear Selection.
    - **View:** Explorer (`Ctrl+1`), Mod Manager (`Ctrl+2`), List / Grid View, Toggle Inspector (`Ctrl+I`), Rescan & Refresh Index (`F5`).
    - **Tools:** Hash Dictionaries…, Pre-Flight Conflict Check, Verify Archive Integrity, Settings (`Ctrl+,`).
    - **Help:** Keyboard Shortcuts, Check for Updates (SHA-256 Verified), About ViceVI `v0.2.0`.
- **Top Action Toolbar Canonical Chrome (`48px`, identical across Explorer & Mods):**
  - **Brand mark:** Solid `#D8E32F` `26×26px` rounded square (`6px` radius) with `#161618` bold `VI` monogram + single-line `ViceVI` (`13.5px`, `700`, `#F5F5F7`) + subtle mono `v0.2.0` (`11px`, `#A1A1A6`), `white-space: nowrap`.
  - **Workspace Segmented Switcher:** Left-aligned after a `1px × 18px` vertical divider inside a `#1A1A1C` bordered container (`1px solid #323236`, `7px` radius) containing strictly **2 tabs: `Explorer` and `Mods`** (`Profiles` is managed at First-Run Onboarding and inside Settings). Active tab uses `#262629` fill + `#D8E32F` text.
  - **First-Run Onboarding Header:** Uses the same `28px` Menu Bar + `48px` toolbar shell with brand mark + subtle `First-Run Setup` badge on the left and a `Skip to Explorer` link + Settings gear on the right (no workspace switcher clutter during setup).
  - **Edit Mode Button (strictly 2 states, identical Lucide `pencil` SVG icon, never a pill or toggle switch, never wraps onto 2 lines):**
    - **OFF (default across Explorer & Mods, cool neutral carbon `#161618` surfaces):** Single-line `30px` height button (`6px` radius, `padding: 0 12px`), **solid `#D8E32F` yellow fill**, `#161618` dark `pencil` icon + `Edit Mode` bold label. (Disabled at `45%` opacity when no game folder is selected.)
    - **ON (Edit Mode Sandbox active, warm-carbon `#1C1C12` background shift + sandbox banner):** Identical geometry (`30px` height, `6px` radius, `padding: 0 11px`), **yellow outline only (`2px solid #D8E32F`)**, transparent background, `#D8E32F` `pencil` icon + `Edit Mode` bold label.
- **Explorer Empty State (No Game Folder Selected):**
  - Displayed when the user skips first-run onboarding or removes/unlinks their active profile without mounting a game folder.
  - Left sidebar shows empty VFS tree (`0 RPF` / `No folder mounted`). Center pane renders a clean `#1A1A1C`
    card (`12px` radius, `1px solid #323236`, max-width `520px`) with folder icon badge, title *"No GTA VI Game
    Folder Selected"*, concise guidance, primary Acid-Lime CTA **`Select Game Folder…`** (native OS dialog),
    quick-pick list of auto-detected installations (if any), and secondary actions **`Launch Dev Sandbox`**
    and **`Open Settings`**.
- **Profile Management Inside Settings Modal:**
  - Profiles are no longer a separate main tab; **Settings (`Ctrl+,`)** opens with a dedicated **Game Profiles
    & Active Installation** section at the top showing saved/detected profile cards (instant radio switch,
    status badge, native `Browse…` folder picker, `Relink`, `+ Add Profile`, and `Launch Dev Sandbox`),
    followed by **Key Source & Depth**, **Hash Dictionaries** (with Drag & Drop `.txt`/`.csv` import), and
    **Application Updates** (GitHub Releases with mandatory `SHA256SUMS.txt` verification).
- **Buttons:**
  - **Primary (`.btn-primary`):** Solid `#D8E32F` fill with `#161618` bold text (`600`), `8px` radius, `6px 12px` padding.
  - **Secondary (`.btn-secondary`):** `#262629` fill, `1px solid #323236`, `#F5F5F7` text, `#2C2C30` on hover.
  - **Outline Accent (`.btn-outline-accent`):** Transparent fill, `2px solid #D8E32F`, `#D8E32F` text (used for secondary high-visibility Edit Mode/sandbox triggers).
  - **Danger Ghost (`.btn-danger-ghost`):** Neutral `#262629` resting state that shifts to `#3A1210` fill + `#FF6961` text/border on hover.
  - **Icon Button (`.btn-icon`):** `28px × 28px`, `6px` radius, transparent resting, `#2C2C30` hover.
- **Segmented Controls:** Inset `#1A1A1C` track with `1px solid #323236`, `2px` padding; active segment rises to `#262629` with `shadow-sm`.
- **Explorer Table & Grid Selection:** Hover rows highlight with `#2C2C30`. Selected rows/cards invert to solid `#D8E32F` with `#161618` text/icons and translucent dark pill overrides (`rgba(22, 22, 24, 0.14)`). Supports sortable column headers, multi-select checkboxes (`Ctrl+Click`, `Shift+Click`), and batch extraction preserving archive paths.
- **Semantic Pills & Status Dots:** `6px` radius (`2px 7px` padding) with tinted background + translucent semantic border for coverage (`verified`, `partial`, `unverified_raw`), archive state (`ok`, `corrupt`, `locked`), and deploy mode (`in_place_signed`, `full_rebuild`, `refused`).
- **Apple Switches:** `36px × 20px` pill track (`#262629` off → `#D8E32F` on) with `14px` circular knob (`#8E8E93` → `#161618`).
- **Asset Viewers:**
  - **Textures:** `16px` dark transparency checkerboard (`#18181B` / `#232326`) with RGBA channel toggles, 3-column thumbnail strip, `Export DDS`, and `Replace PNG / DDS` dropzone (auto-enables Edit Mode).
  - **3D Models:** `210px` (expandable to `62vh`) WebGL orbit canvas with radial studio gradient (`#242429` → `#141417`).
  - **Audio:** `68px` 200-bin peak bar waveform scrubber transitioning from `rgba(161,161,166,0.35)` to `#D8E32F` as played, plus `Replace WAV` dropzone.
  - **Code & Hex:** `#161618` recessed box with line numbers, syntax highlights (tags `#D8E32F`, attrs/keys `#DA8FFF`, strings `#30D158`, numbers `#FFD60A`), and Shannon entropy bar.
- **v0.3.0 Desktop Comfort Additions:**
  - **Right-Click Context Menu (`ContextMenu`):** Viewport-clamped floating menu (`#262629`, `1px solid #323236`, `shadow-lg`, `z-index: 160`) on both VFS archives and Explorer rows/cards with icons, shortcuts, separators, clipboard hash copy, custom label rename, favorite pinning, sandbox replacement, diff comparison, and scoped OS file manager reveal.
  - **VFS Favorites & Recents:** Compact per-profile pinned Favorites (`Star` icon + hover unpin) and Recent archives (`Clock` icon) above the VFS tree inside the existing left sidebar — zero extra horizontal tab bar chrome.
  - **Original vs Staged Diff Modal (`DiffCompareModal`):** Wide (`980px`) modal comparing untouched archive payloads against `mods/workspace/` edits, supporting Split / Unified text diff (`+` green `#30D158` / `-` red `#FF453A` with line numbers) and Before / After interactive curtain slider (`#D8E32F` divider & knob) + Side-by-Side texture comparison.
  - **Bilingual FR / EN Interface:** OS-auto-detected locale with an instant `Auto (OS) | English | Français` segmented selector inside `Settings & Profiles`.
  - **Automatic Background Updates (VS Code / Discord style):** Silent background check and download at
    startup with mandatory `SHA256SUMS.txt` verification and zero GitHub secrets. When ready, a discreet
    Emerald pill (`.menubar-update-pill` — `Restart for vX.Y.Z` / `Redémarrer pour vX.Y.Z`) appears on the
    right of the `28px` Menu Bar alongside a `6px` green notification dot on the Settings gear icon
    (`.settings-update-dot`). Clicking applies the update automatically (`NSIS /S`, MSI `/passive`, Windows
    portable swap, or Linux AppImage/portable atomic swap) and relaunches ViceVI, controllable via the
    *Automatic background updates* switch in `Settings & Profiles`.

## Motion & Micro-interaction

Fast, tactile desktop transitions keep browsing and toggling effortless without feeling sluggish:
- **Button Press:** `scale(0.98)` over `80ms ease`.
- **Row / Waveform Feedback:** `80ms`–`90ms ease`.
- **Hover / Focus / Border:** `110ms`–`120ms ease`.
- **Switches:** `140ms ease` knob translation and fill change.
- **Edit Mode Theme Shift & Progress Bars:** `180ms ease`.

```yaml
motion:
  press:
    duration: 80ms
    delay: 0ms
    timingFunction: ease
  state-change:
    duration: 120ms
    delay: 0ms
    timingFunction: ease
  switch-toggle:
    duration: 140ms
    delay: 0ms
    timingFunction: ease
  surface-shift:
    duration: 180ms
    delay: 0ms
    timingFunction: ease
```

## Voice & Content Strategy

Concise, factual engineering copy suited for power users inspecting game archives. Prefer exact technical labels over marketing prose:
- **Branding:** `ViceVI` with `VI` square monogram mark (`#161618` fill, `#D8E32F` stroke & text).
- **Domain terminology:** `RPF9`, `RAGE 9`, `Verified`, `Partial`, `Unverified Raw`, `Edit Mode`, `Sandbox (mods/workspace/)`, `Pre-Flight Check`, `In-Place Signed`, `Full Rebuild`, `Refused`, `Stage Change`, `Deploy`, `Rollback`, `Hash Dictionary`.
- **Safety clarity:** Always distinguish non-destructive mirrored sandbox edits from actions that modify original archives.
