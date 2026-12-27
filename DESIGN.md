---
name: "ViceVI — Apple Pro Dark"
description: "Dark-first desktop archive explorer and mod studio design system for ViceVI (GTA VI RPF9/RAGE 9), pairing carbon macOS-style studio surfaces with high-contrast acid-lime accents, warm-carbon Edit Mode sandbox cues, Inter UI typography, and JetBrains Mono tabular metadata."
---

## Overview

ViceVI is a precision desktop archive explorer, asset previewer, and mod studio for Grand Theft Auto VI (`RPF9` / `RAGE 9` archives). The interface takes inspiration from Apple Pro desktop apps (Finder, Xcode, Logic Pro) adapted for high-density reverse-engineering and modding workflows: matte carbon tonal surfaces, crisp 1px hairlines, a translucent 48px unified top toolbar, a 3-pane workbench (`Sidebar | Explorer Table | Inspector`), and a singular unmistakable **Acid-Lime (`#D8E32F`)** accent reserved for primary actions, active row selections, focus rings, and Edit Mode sandbox controls.

- **Target audience:** Modders, 3D artists, audio/texture creators, and RAGE 9 archive researchers browsing RPF packages, inspecting assets, and managing non-destructive mod deployments.
- **Design style:** **Apple Pro Dark Precision Workbench** — low-glare neutral carbon surfaces (`#161618` to `#2C2C30`), subtle 1px structural borders (`#323236`), refined `6px`–`12px` corners, dense tabular lists, and zero decorative clutter.
- **Theme polarity:** Dark mode is the primary and default workspace polarity. Entering **Edit Mode** (`[data-edit-mode="true"]`) smoothly shifts the entire workspace to a **Warm-Carbon Olive** surface ramp (`#1C1C12` to `#353427`) paired with a persistent sandbox banner so the user always knows edits are mirrored safely in `mods/workspace/` without touching original archives.

## Colors

Neutral carbon layers establish clear hierarchy between the main canvas (`#161618`), translucent chrome & sidebars (`#1E1E20`), cards/table headers (`#1A1A1C`), elevated controls (`#262629`), and hover states (`#2C2C30`). Acid-Lime (`#D8E32F`) is strictly reserved for primary CTAs, selected file rows/cards (with `#161618` foreground for high contrast), active switches, focus rings, and waveform playheads.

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
1. **Top Toolbar (`48px`):** Translucent blurred chrome (`backdrop-filter: blur(12px)`), brand mark (`VI`), breadcrumb pill, segmented view switcher, profile selector, Spotlight-style search bar (`204px`, `⌘K` keycap), and Edit Mode toggle.
2. **Optional Sandbox Banner:** Appears directly below the toolbar in Edit Mode (`--accent-soft` fill + `--accent-border` bottom edge) showing the mirrored `mods/workspace/` path and quick Revert/Export controls.
3. **3-Pane Finder-Style Workbench:**
   - **Left Sidebar (`242px`, `220px` ≤ 1220px):** Archive VFS tree with collapsible nested `.rpf` nodes, status dots, quick asset-kind filter tabs, and bottom summary card.
   - **Center Main Pane (`minmax(0, 1fr)`):** Sticky sub-header + dense virtualized file table (or responsive `176px` card grid) + optional bottom **Staged Changes Drawer** (`max-height: 210px`).
   - **Right Inspector / Pre-Flight Pane (`372px` in Explorer, `344px` in Mods):** Collapsible previewer dispatching by asset type (Texture gallery with checkerboard & RGBA channels, 3D WebGL viewport with dark radial studio backdrop, 200-bin Audio waveform scrubber, syntax-highlighted XML/JSON editor, or Raw Hex & Shannon entropy meter).
4. **Bottom Status Bar (`30px`):** Profile/key-source status on the left, non-blocking live indexing progress strip (`110px` track + Pause/Resume/Cancel + warnings popover) in the center, and entry counts on the right.

```yaml
spacing:
  gutter-xs: 4px
  gutter-sm: 8px
  gutter-md: 12px
  gutter-lg: 16px
  gutter-xl: 24px
  section: 32px
  toolbar-height: 48px
  statusbar-height: 30px
  sidebar-width: 242px
  inspector-width: 372px
  preflight-width: 344px
```

## Elevation & Depth

Hierarchy is driven primarily by tonal surface stepping (`#161618` → `#1A1A1C` → `#1E1E20` → `#262629` → `#2C2C30`) separated by crisp `1px` borders (`#323236` and `rgba(50, 50, 54, 0.62)`). Drop shadows are reserved for floating layers (segmented active pills, toasts, warnings popover, and modals):
- **Small (`shadow-sm`):** `0 1px 2px rgba(0, 0, 0, 0.28)` — brand badge, active segmented buttons.
- **Medium (`shadow-md`):** `0 8px 24px rgba(0, 0, 0, 0.44)` — toast notifications.
- **Large (`shadow-lg`):** `0 20px 56px rgba(0, 0, 0, 0.60)` — modal dialogs, warnings popovers, overlay inspector drawer on narrow viewports.
- **Backdrop Blur:** `blur(12px)` on the unified top toolbar; `blur(4px)` over `rgba(0, 0, 0, 0.68)` on modal scrims.

## Shapes

Refined macOS-style corner radii scale cleanly from compact pills and icon buttons (`6px`) through buttons and inputs (`8px`) up to inspector frames (`10px`) and cards/modals (`12px`). Switches, status dots, progress tracks, and scrollbars use full pill rounding (`999px`).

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

- **Top Toolbar Canonical Chrome (`48px`, identical across all views):**
  - **Brand mark:** Solid `#D8E32F` `26×26px` rounded square (`6px` radius) with `#161618` bold `VI` monogram + single-line `ViceVI` (`13.5px`, `600`, `#F5F5F7`) + subtle mono `v0.1.5` (`11px`, `#A1A1A6`), `white-space: nowrap`.
  - **Workspace Segmented Switcher:** Always left-aligned after a `1px × 18px` vertical divider inside a `#1A1A1C` bordered container (`1px solid #323236`, `6px` radius) with `Profiles`, `Explorer`, and `Mods`; active tab uses `#262629` fill + `#D8E32F` text (never underlined bare text).
  - **Edit Mode Button (strictly 2 states, identical Lucide `pencil` SVG icon, never a pill or toggle switch, never wraps onto 2 lines):**
    - **OFF (default across Explorer & Mods, cool neutral carbon `#161618` surfaces):** Single-line `30px` height button (`6px` radius, `padding: 0 12px`), **solid `#D8E32F` yellow fill**, `#161618` dark `pencil` icon + `Edit Mode` bold label.
    - **ON (Edit Mode Sandbox active, warm-carbon `#1C1C12` background shift + sandbox banner):** Identical geometry (`30px` height, `6px` radius, `padding: 0 11px`), **yellow outline only (`2px solid #D8E32F`)**, transparent background, `#D8E32F` `pencil` icon + `Edit Mode` bold label.
- **Buttons:**
  - **Primary (`.btn-primary`):** Solid `#D8E32F` fill with `#161618` bold text (`600`), `8px` radius, `6px 12px` padding.
  - **Secondary (`.btn-secondary`):** `#262629` fill, `1px solid #323236`, `#F5F5F7` text, `#2C2C30` on hover.
  - **Outline Accent (`.btn-outline-accent`):** Transparent fill, `2px solid #D8E32F`, `#D8E32F` text (used for secondary high-visibility Edit Mode/sandbox triggers).
  - **Danger Ghost (`.btn-danger-ghost`):** Neutral `#262629` resting state that shifts to `#3A1210` fill + `#FF6961` text/border on hover.
  - **Icon Button (`.btn-icon`):** `28px × 28px`, `6px` radius, transparent resting, `#2C2C30` hover.
- **Segmented Controls:** Inset `#1A1A1C` track with `1px solid #323236`, `2px` padding; active segment rises to `#262629` with `shadow-sm`.
- **Explorer Table & Grid Selection:** Hover rows highlight with `#2C2C30`. Selected rows/cards invert to solid `#D8E32F` with `#161618` text/icons and translucent dark pill overrides (`rgba(22, 22, 24, 0.14)`).
- **Semantic Pills & Status Dots:** `6px` radius (`2px 7px` padding) with tinted background + translucent semantic border for coverage (`verified`, `partial`, `unverified_raw`), archive state (`ok`, `corrupt`, `locked`), and deploy mode (`in_place_signed`, `full_rebuild`, `refused`).
- **Apple Switches:** `36px × 20px` pill track (`#262629` off → `#D8E32F` on) with `14px` circular knob (`#8E8E93` → `#161618`).
- **Asset Viewers:**
  - **Textures:** `16px` dark transparency checkerboard (`#18181B` / `#232326`) with RGBA channel toggles and 3-column thumbnail strip.
  - **3D Models:** `210px` (expandable to `62vh`) WebGL orbit canvas with radial studio gradient (`#242429` → `#141417`).
  - **Audio:** `68px` 200-bin peak bar waveform scrubber transitioning from `rgba(161,161,166,0.35)` to `#D8E32F` as played.
  - **Code & Hex:** `#161618` recessed box with line numbers, syntax highlights (tags `#D8E32F`, attrs/keys `#DA8FFF`, strings `#30D158`, numbers `#FFD60A`), and Shannon entropy bar.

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
