---
version: "1.0"
name: Moss Console
description: Low-glare botanical-slate desktop design system for RepoPilot (Windows 11 x64, Rust, egui/eframe). Selected from Concept 6 on 2026-12-17.
colors:
  primary: "{colors.light-accent}"
  surface: "{colors.light-surface}"
  on-surface: "{colors.light-ink}"
  error: "{colors.light-error}"
  light-canvas: "#F2F4F0"
  light-surface: "#FCFDFA"
  light-rail: "#E7EBE3"
  light-hover: "#ECEFE8"
  light-selected: "#E0ECE4"
  light-divider: "#CDD4C8"
  light-control-border: "#717D73"
  light-ink: "#1A221C"
  light-muted: "#4A564D"
  light-accent: "#245E3E"
  light-accent-hover: "#1B482F"
  light-accent-fg: "#FFFFFF"
  light-accent-text: "#1E5235"
  light-focus: "#245E3E"
  light-focus-selected: "#1E5235"
  light-error: "#A3261F"
  light-error-tint: "#F9EAE8"
  light-error-on-tint: "#8F1F18"
  light-warning: "#855000"
  light-warning-tint: "#F7F0DF"
  light-warning-on-tint: "#6E4100"
  light-ok: "#1B6136"
  light-ok-tint: "#E3F1E7"
  light-ok-on-tint: "#17522E"
  light-disabled-bg: "#E4E8E0"
  light-disabled-fg: "#59635B"
  dark-canvas: "#121714"
  dark-surface: "#1A211C"
  dark-rail: "#0E120F"
  dark-hover: "#232C26"
  dark-selected: "#1B3325"
  dark-divider: "#313D35"
  dark-control-border: "#6C786E"
  dark-ink: "#E8ECE8"
  dark-muted: "#A3AEA5"
  dark-accent: "#70C896"
  dark-accent-hover: "#8ED5AD"
  dark-accent-fg: "#071F12"
  dark-accent-text: "#80D4A4"
  dark-focus: "#70C896"
  dark-focus-selected: "#80D4A4"
  dark-error: "#F48F86"
  dark-error-tint: "#341C1B"
  dark-error-on-tint: "#F7A199"
  dark-warning: "#F0BC63"
  dark-warning-tint: "#302615"
  dark-warning-on-tint: "#F4CA7D"
  dark-ok: "#76CFA0"
  dark-ok-tint: "#172E21"
  dark-ok-on-tint: "#8AD9AF"
  dark-disabled-bg: "#222A24"
  dark-disabled-fg: "#8C988E"
typography:
  headline-lg:
    fontFamily: "Segoe UI Variable Display, Segoe UI, sans-serif"
    fontSize: 20px
    fontWeight: 600
    lineHeight: 1.25
    letterSpacing: -0.01em
  headline-md:
    fontFamily: "Segoe UI Variable Display, Segoe UI, sans-serif"
    fontSize: 15px
    fontWeight: 600
    lineHeight: 1.3
    letterSpacing: 0em
  body-md:
    fontFamily: "Segoe UI Variable Text, Segoe UI, sans-serif"
    fontSize: 13px
    fontWeight: 400
    lineHeight: 1.45
    letterSpacing: 0em
  body-sm:
    fontFamily: "Segoe UI Variable Text, Segoe UI, sans-serif"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 1.4
    letterSpacing: 0em
  label-md:
    fontFamily: "Segoe UI Variable Text, Segoe UI, sans-serif"
    fontSize: 12px
    fontWeight: 600
    lineHeight: 1.3
    letterSpacing: 0em
  label-sm:
    fontFamily: "Segoe UI Variable Text, Segoe UI, sans-serif"
    fontSize: 12px
    fontWeight: 500
    lineHeight: 1.3
    letterSpacing: 0em
  mono-code:
    fontFamily: "Consolas, Cascadia Mono, monospace"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 1.4
    letterSpacing: 0em
  mono-table:
    fontFamily: "Consolas, Cascadia Mono, monospace"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 1.35
    letterSpacing: 0em
    fontFeature: "tnum"
  num-tabular:
    fontFamily: "Segoe UI Variable Text, Segoe UI, sans-serif"
    fontSize: 12px
    fontWeight: 500
    lineHeight: 1.35
    letterSpacing: 0em
    fontFeature: "tnum"
rounded:
  none: 0px
  xs: 2px
  sm: 4px
  md: 8px
spacing:
  xs: 4px
  sm: 8px
  md: 12px
  lg: 16px
  xl: 20px
  xxl: 24px
components:
  shell-frame:
    backgroundColor: "{colors.light-canvas}"
    rounded: "{rounded.md}"
    padding: 16px
  segmented-nav:
    backgroundColor: "{colors.light-surface}"
    textColor: "{colors.light-ink}"
    typography: "{typography.label-md}"
    rounded: "{rounded.sm}"
    padding: 6px
    height: 30px
  segmented-nav-active:
    backgroundColor: "{colors.light-accent}"
    textColor: "{colors.light-accent-fg}"
    typography: "{typography.label-md}"
    rounded: "{rounded.sm}"
    padding: 6px
    height: 30px
  button-primary:
    backgroundColor: "{colors.light-accent}"
    textColor: "{colors.light-accent-fg}"
    typography: "{typography.label-md}"
    rounded: "{rounded.sm}"
    padding: 8px
    height: 30px
  button-primary-hover:
    backgroundColor: "{colors.light-accent-hover}"
    textColor: "{colors.light-accent-fg}"
    typography: "{typography.label-md}"
    rounded: "{rounded.sm}"
    padding: 8px
    height: 30px
  button-secondary:
    backgroundColor: "{colors.light-surface}"
    textColor: "{colors.light-ink}"
    typography: "{typography.label-md}"
    rounded: "{rounded.sm}"
    padding: 8px
    height: 30px
  filter-toggle:
    backgroundColor: "{colors.light-surface}"
    textColor: "{colors.light-ink}"
    typography: "{typography.label-sm}"
    rounded: "{rounded.sm}"
    padding: 6px
    height: 28px
  filter-toggle-active:
    backgroundColor: "{colors.light-accent}"
    textColor: "{colors.light-accent-fg}"
    typography: "{typography.label-sm}"
    rounded: "{rounded.sm}"
    padding: 6px
    height: 28px
  input-search:
    backgroundColor: "{colors.light-surface}"
    textColor: "{colors.light-ink}"
    typography: "{typography.body-sm}"
    rounded: "{rounded.sm}"
    padding: 6px
    height: 28px
  table-row:
    backgroundColor: "{colors.light-surface}"
    textColor: "{colors.light-ink}"
    typography: "{typography.body-sm}"
    rounded: "{rounded.none}"
    height: 34px
  table-row-hover:
    backgroundColor: "{colors.light-hover}"
    textColor: "{colors.light-ink}"
    typography: "{typography.body-sm}"
    rounded: "{rounded.none}"
    height: 34px
  table-row-selected:
    backgroundColor: "{colors.light-selected}"
    textColor: "{colors.light-ink}"
    typography: "{typography.body-sm}"
    rounded: "{rounded.none}"
    height: 34px
  context-dock:
    backgroundColor: "{colors.light-surface}"
    textColor: "{colors.light-ink}"
    typography: "{typography.body-sm}"
    rounded: "{rounded.sm}"
    padding: 12px
  push-dialog:
    backgroundColor: "{colors.light-surface}"
    textColor: "{colors.light-ink}"
    typography: "{typography.body-md}"
    rounded: "{rounded.md}"
    padding: 20px
---

# RepoPilot: Moss Console Design System

## Overview

- **Status:** Drafted from approved Concept 6 (Moss Console); awaiting final token confirmation before `M0-08` UI implementation.
- **Dial:** `ENERGY 2 / RHYTHM 2 / MOTION 1`
- **Design Read:** Full-width maintainer workspace for desktop developers on Windows 11 x64, in a calm mineral-sage studio style, dial `ENERGY 2 / RHYTHM 2 / MOTION 1`.
- **Audience & job:** A developer or maintainer managing 50 to 500 GitHub repositories and 25 to 100 local checkouts who needs to spot what changed on GitHub, what is waiting locally, and what can be safely pushed, without fatigue across morning scans or late-night sessions.
- **Theme policy:** Both **Light** and **Dark** themes are first-class and required. Respect the OS theme by default and provide an explicit Light / Dark / System switch in Settings (no forced dark-only default).
- **Identity motif:** Zero left sidebar so all 8 PRD dashboard columns breathe on a 1280x720 window; stepped corner geometry (`8px` shell/dialogs, `4px` controls/dock, `2px` focus frames); organic sage-slate neutrals anchored by one deliberate deep-pine accent.

## Colors

Active palette is constrained to **mineral sage-slate neutrals** + **one primary accent (deep pine)** + **three semantic state hues** reserved strictly for real Git/monitoring state (never decoration). No blue-purple gradients, neon tones, or glowing orbs.

### Light Theme (62-pair verified)

| Role | Token | Hex | Verified Contrast | Purpose |
| --- | --- | --- | --- | --- |
| Canvas | `light-canvas` | `#F2F4F0` | 14.71:1 (`light-ink`) | Outer app background behind table & dock |
| Surface | `light-surface` | `#FCFDFA` | 15.95:1 (`light-ink`) | Table rows, inputs, Context Dock, dialogs |
| Rail / Chrome | `light-rail` | `#E7EBE3` | 13.49:1 (`light-ink`) | Title strip, dock tab bar, quiet framing |
| Row hover | `light-hover` | `#ECEFE8` | 14.02:1 (`light-ink`) | Pointer hover on rows and secondary buttons |
| Row selected | `light-selected` | `#E0ECE4` | 13.41:1 (`light-ink`) | Active selected repository row |
| Divider | `light-divider` | `#CDD4C8` | structural | Hairline table row & panel separators |
| Control border | `light-control-border` | `#717D73` | 4.21:1 (`surface`), 3.89:1 (`canvas`) | Input, button, and filter toggle boundaries |
| Primary ink | `light-ink` | `#1A221C` | 15.95:1 (`surface`) | Primary labels, repo names, body text |
| Muted ink | `light-muted` | `#4A564D` | 7.54:1 (`surface`), 6.33:1 (`selected`) | Owner prefixes, timestamps, secondary prose |
| Accent fill | `light-accent` | `#245E3E` | 7.65:1 (`light-accent-fg`) | Primary push CTA, active nav/filter state |
| Accent hover | `light-accent-hover` | `#1B482F` | 10.42:1 (`light-accent-fg`) | Hover/press on primary controls |
| Accent text | `light-accent-text` | `#1E5235` | 8.89:1 (`surface`), 7.47:1 (`selected`) | Ahead state text, newly detected tags, links |
| Focus ring | `light-focus` | `#245E3E` | 7.49:1 (`surface`), 6.33:1 (`rail`) | Keyboard focus indicator (`2px` stroke) |
| Focus on selected | `light-focus-selected` | `#1E5235` | 7.47:1 (`selected`) | Keyboard focus inside selected row |
| Error | `light-error` | `#A3261F` | 7.21:1 (`surface`), 6.06:1 (`selected`) | Diverged, rejected push, access lost, offline |
| Error tint / text | `light-error-tint` / `light-error-on-tint` | `#F9EAE8` / `#8F1F18` | 7.56:1 | Subtle inline alert strip for critical errors |
| Warning | `light-warning` | `#855000` | 6.54:1 (`surface`), 5.50:1 (`selected`) | Modified working tree, stale check, excluded files |
| Warning tint / text | `light-warning-tint` / `light-warning-on-tint` | `#F7F0DF` / `#6E4100` | 7.64:1 | Push review excluded-files warning strip |
| Success | `light-ok` | `#1B6136` | 7.32:1 (`surface`) | Synced and post-push verified outcomes |
| Success tint / text | `light-ok-tint` / `light-ok-on-tint` | `#E3F1E7` / `#17522E` | 7.89:1 | Verified push confirmation strip |
| Disabled bg / fg | `light-disabled-bg` / `light-disabled-fg` | `#E4E8E0` / `#59635B` | 5.03:1 | Unavailable controls (blocked push, zero unread) |

### Dark Theme (62-pair verified)

| Role | Token | Hex | Verified Contrast | Purpose |
| --- | --- | --- | --- | --- |
| Canvas | `dark-canvas` | `#121714` | 15.19:1 (`dark-ink`) | Outer app background behind table & dock |
| Surface | `dark-surface` | `#1A211C` | 13.76:1 (`dark-ink`) | Table rows, inputs, Context Dock, dialogs |
| Rail / Chrome | `dark-rail` | `#0E120F` | 15.82:1 (`dark-ink`) | Title strip, dock tab bar, quiet framing |
| Row hover | `dark-hover` | `#232C26` | 12.05:1 (`dark-ink`) | Pointer hover on rows and secondary buttons |
| Row selected | `dark-selected` | `#1B3325` | 11.37:1 (`dark-ink`) | Active selected repository row |
| Divider | `dark-divider` | `#313D35` | structural | Hairline table row & panel separators |
| Control border | `dark-control-border` | `#6C786E` | 3.56:1 (`surface`), 3.93:1 (`canvas`) | Input, button, and filter toggle boundaries |
| Primary ink | `dark-ink` | `#E8ECE8` | 13.76:1 (`surface`) | Primary labels, repo names, body text |
| Muted ink | `dark-muted` | `#A3AEA5` | 7.16:1 (`surface`), 5.92:1 (`selected`) | Owner prefixes, timestamps, secondary prose |
| Accent fill | `dark-accent` | `#70C896` | 8.56:1 (`dark-accent-fg` `#071F12`) | Primary push CTA, active nav/filter state |
| Accent hover | `dark-accent-hover` | `#8ED5AD` | 10.11:1 (`dark-accent-fg` `#071F12`) | Hover/press on primary controls |
| Accent text | `dark-accent-text` | `#80D4A4` | 9.29:1 (`surface`), 7.67:1 (`selected`) | Ahead state text, newly detected tags, links |
| Focus ring | `dark-focus` | `#70C896` | 8.13:1 (`surface`), 9.34:1 (`rail`) | Keyboard focus indicator (`2px` stroke) |
| Focus on selected | `dark-focus-selected` | `#80D4A4` | 7.67:1 (`selected`) | Keyboard focus inside selected row |
| Error | `dark-error` | `#F48F86` | 7.13:1 (`surface`), 5.90:1 (`selected`) | Diverged, rejected push, access lost, offline |
| Error tint / text | `dark-error-tint` / `dark-error-on-tint` | `#341C1B` / `#F7A199` | 7.92:1 | Subtle inline alert strip for critical errors |
| Warning | `dark-warning` | `#F0BC63` | 9.45:1 (`surface`), 7.81:1 (`selected`) | Modified working tree, stale check, excluded files |
| Warning tint / text | `dark-warning-tint` / `dark-warning-on-tint` | `#302615` / `#F4CA7D` | 9.61:1 | Push review excluded-files warning strip |
| Success | `dark-ok` | `#76CFA0` | 8.76:1 (`surface`) | Synced and post-push verified outcomes |
| Success tint / text | `dark-ok-tint` / `dark-ok-on-tint` | `#172E21` / `#8AD9AF` | 8.71:1 | Verified push confirmation strip |
| Disabled bg / fg | `dark-disabled-bg` / `dark-disabled-fg` | `#222A24` / `#8C988E` | 4.91:1 | Unavailable controls (blocked push, zero unread) |

## Typography

- **UI sans (`Segoe UI Variable Display` / `Segoe UI Variable Text`, fallback `Segoe UI`):** Chosen for native Windows 11 rendering clarity across 100%, 150%, and 200% DPI scaling without harsh visual contrast against OS window chrome.
- **Monospace (`Consolas`, fallback `Cascadia Mono`):** Reserved strictly for Git object IDs (SHAs), branch/upstream refs, remote HTTPS URLs, filesystem paths, and aligned numeric diffs. Never used for decorative headings or marketing-style eyebrows.
- **Minimum readable size:** `12px` at 100% scale (`18px` at 150%, `24px` at 200%). Never render micro-text below `12px`.
- **Tabular numerals:** Enable `tnum` on ahead/behind counts, timestamps, repository totals, and commit counts so vertical columns align cleanly during live refreshes.
- **`egui` font loading note (`M0-08`):** Load Windows system fonts at runtime only after verifying glyph coverage and licensing; if bundling fonts inside the portable `.zip`, use a redistributable open-license sans/mono pair rather than copying proprietary Windows font files. Record the final choice in `docs/architecture.md` during `M0-08`.

## Layout

- **Full-width no-sidebar shell:** Maximizes horizontal room on a 1280x720 desktop window so all 8 PRD columns fit cleanly without horizontal cramming.
- **Vertical band hierarchy:**
  1. **Compact title/status strip (`light-rail` / `dark-rail`):** Wordmark `RepoPilot`, connection/freshness summary, offline indicator when applicable, and theme/keyboard hint access.
  2. **Top segmented workspace bar:** Primary screen switch (`Dashboard`, `Activity (N)`, `Operations`, `Settings`) on the left; live monitored count summary on the right (plain text, zero decorative badges).
  3. **Interactive filter & command strip:** Selectable filter buttons (`All`, `Ahead`, `Diverged`, `Modified`, `Stale`, `Attention`) with live counts on the left; `Ctrl+K` search input and `F5` Refresh button on the right.
  4. **Primary virtualized table (`egui_extras::TableBuilder`):** Fills remaining height above the dock. Default 8 columns: Repository, Checkout / Branch, Working tree, Remote comparison, Latest observed commit, Recent tag, Last checked, Action. Expandable repository rows reveal individual linked worktrees.
  5. **Collapsible tabbed bottom Context Dock:** Tabs for `Selected detail` (path, upstream, OIDs, reason, quick open/review actions), `Recent activity` (unread count), and `Operations` (recent push intent/results). Collapses cleanly when the user wants maximum table rows at 150% or 200% scaling.
- **Reflow & scaling (`NFR-06`):** At 150%/200% Windows scaling or narrow widths (< 1080 logical px), keep horizontal table scrolling clean, allow the filter strip to wrap cleanly without overlapping controls, and let the Context Dock switch to a scrollable lower panel without clipping text.

## Elevation & Depth

- **Flat tonal hierarchy:** Separate chrome, table canvas, and Context Dock using subtle tonal steps (`rail` -> `canvas` -> `surface`) and `1px` `divider` hairlines. Avoid nested bordered boxes where whitespace and alignment already group content.
- **Shadow dose cap:** Drop shadows are reserved exclusively for modal overlays (`push-dialog` and blocking recovery prompts) to signal focus interruption above the table.
- **No glassmorphism, no glow:** Keep all surfaces matte and opaque so text contrast stays predictable across every theme and DPI level.

## Shapes

Deliberate stepped radius scale (avoid uniform pill shapes everywhere):

- **`rounded.md` (`8px`):** Main window inner frame (if framed) and modal dialogs (`push-dialog`).
- **`rounded.sm` (`4px`):** Segmented nav container, buttons, filter toggle buttons, search input, Context Dock container, alert tint strips.
- **`rounded.xs` (`2px`):** Keyboard focus outline corner radius and compact inline indicators.
- **`rounded.none` (`0px`):** Virtualized table rows and flush hairline dividers.

## Components

- **Segmented top navigation:** Single connected border frame containing `Dashboard`, `Activity`, `Operations`, and `Settings`. Active item uses `accent` fill + `accent-fg` text + `aria-current`/`AccessKit` selected state. `Activity` displays a dynamic unread count only when `> 0`.
- **Filter toggle buttons:** Real interactive controls (`aria-pressed` / toggleable state). Unselected uses `surface` + `control-border`; selected uses `accent` fill + `accent-fg`. Active combined filters survive restart (`INV-05`).
- **Table rows & status marks:** Row height `34px` comfortable default (scales proportionally with DPI). Hover shifts to `hover`; selected shifts to `selected`. Every status pairs a **geometric 14px vector mark + plain text + semantic color** (never color alone): upward arrow for Ahead, split-fork for Diverged, clock for Stale, warning triangle for Attention/Detached, check mark for Synced/Verified, tag outline for Tag detected. Branch names, working-tree labels, and tags render as **plain text**, never colored pills.
- **Context Dock:** Tab strip on `rail` surface; active tab connects flush to `surface` body below with hairline border. Provides one-click inspection of selected repo metadata, recent observations, and operations without losing scroll position in the table.
- **Push Review dialog (`PUSH-03` / `PUSH-04`):** Modal (`8px` radius, subtle backdrop dim, sole drop shadow). Lists account, sanitized HTTPS destination URL, ref update (`local -> upstream`), expected remote OID vs proposed OID, paged outgoing commits, changed-file summary, and explicit warning strip (`warning-tint` / `warning-on-tint`) when local uncommitted files are excluded. **Cancel is focused by default.** Primary button explicitly names the action (`Push 3 commits to acme/api -> main`). `Escape` cancels and restores focus to the triggering row button.
- **Required states (`R-27`, PRD §3.3):** Distinct views for **No repositories** (first-launch actions: Connect GitHub, Scan folders, Continue offline), **No matching results** (Clear filters button), **Checking / Loading** (names exact sources being checked), **Offline** (preserves cached results and last check time), **Partial data** (marks incomplete scan without advancing baseline), and **Access lost** (Reconnect action, preserves local work).
- **Keyboard & Windows Narrator (`NFR-06`):** `Ctrl+K` focuses search, `F5` refreshes active scope, `Escape` dismisses modals, `Tab`/`Shift+Tab` traverses controls in visual order. Every table column header, row selection state, warning, icon-only control, and Push confirmation button must expose an explicit AccessKit accessible name. All visible strings come from `crates/repopilot-strings` (zero hardcoded strings inside `repopilot-ui` widgets).

## Motion

- **Dial `MOTION 1`:** Hover, press, focus-ring appearance, and immediate state transitions only. No entrance choreography, bouncing icons, sliding carousels, or endless pulsing status dots.
- **Idle discipline (`NFR-04`):** Use strictly event-driven `egui` repaints (request repaint only when state, hover, timer tick, or async message arrives) so idle CPU stays below 2%.
- **Reduced motion:** Honor Windows animation/reduced-motion preference when applying any subtle opacity transition.

## Do's and Don'ts

- **Do** reserve `accent` (`#245E3E` light / `#70C896` dark) for active navigation, active filter toggles, ahead/tag highlights, focus indicators, and the single primary action per view.
- **Do** keep `repopilot-ui` consuming only tokens mapped from this file and strings from `repopilot-strings`.
- **Do** pair every status hue with text and a distinct geometric icon so color-blind and high-contrast users never miss a state.
- **Do** show exact uncertainty (stale age, partial scan, offline cache, missing upstream) rather than hiding failures behind empty states.
- **Do** focus **Cancel** by default in every Push confirmation modal.
- **Don't** create decorative badges, pills, or chips for branch names, repo visibility, technology labels, or static metadata (`AGENTS.md` §7). Reserve bordered/tinted containers solely for interactive filter toggles and dynamic status/alerts/counts.
- **Don't** add a left sidebar, nested bordered cards inside bordered cards, fake telemetry numbers, decorative emoji, glowing dots, or blue-purple gradients.
- **Don't** use em dashes (`—`) in UI copy (`antislop` R-02). Use commas, periods, colons, or parentheses.
- **Don't** drop text size below `12px` at 100% scale or clip controls at 150% / 200% Windows scaling.
- **Don't** hardcode colors directly in widget files; add new semantic tokens here first and verify WCAG AA contrast before using them.
