# UI audit and refinement (design system, motion, chrome)

Scope: the application chrome, the design system (`crates/app/src/theme.rs`, `widgets/kit.rs`,
`icons.rs`), the motion system (`motion.rs`) and a mechanical pass over S-01..S-05 and the
settings dialogs through shared components. Brand source: `docs/design/brand.md`.

Method: every screen state was rendered by the real app (`stokesfoam --capture-screens`, Xvfb +
lavapipe) in dark and light at 1280x800 and 1024x768, before and after. The images are in
`docs/verification/ui-refinement/` (`before-*`, `after-*`; see the list at the end). The 1920x1080
and 200 % cases follow the same code paths (the capture size is a parameter, `STOKES_CAPTURE_SIZE`
in the local capture build); they were not separately captured (see "Unverified").

## Defects found in the baseline (by user impact)

| # | Defect | Where | Impact | Fixed by |
|---|--------|-------|--------|----------|
| 1 | No visual hierarchy: body, labels, headings and values all 12-13 px in one weight; the page title is the only large text. | every screen | High | type scale + serif titles + mono labels/numbers (`theme::type_scale`, `font`) |
| 2 | Controls cramped: 18 px buttons/inputs, 4 px item spacing, 8 px panel padding, text touching panel edges. | every screen | High | 28 px controls, 6/8 px spacing, 16 px page margins (`theme::space`, `install_style`) |
| 3 | Workflow bar is text only: current tab is a small blue chip, locked tabs look like body text, no hint why they are locked, version button is an outlined box between tabs. | chrome | High | icon + label tabs, gliding 2 px indicator, lock icon + tooltip, busy arc on Run (`gui/chrome.rs`) |
| 4 | Missing glyphs: the arrow in History & Trust rendered as an empty box on Windows (egui's default fonts lack it). | S-06, Mesh text | High | Plex Sans/Mono/Serif bundled first, egui's fonts behind as fallback; test scans all UI strings (`theme::tests::test_every_ui_character_has_a_glyph_in_the_configured_fonts`) |
| 5 | Status shown by colour alone in places (red text), no icon. | banners, run state | High | `kit::banner`, `kit::status_chip`: icon + words + tint |
| 6 | No app-level status: project, OpenFOAM readiness and run state are visible only on their own screens. | chrome | Medium | status bar with chips, spinner while a run works |
| 7 | Resting buttons painted in muted grey text with a 3:1 grey outline: read as disabled; hover/pressed barely differ; no focus ring beyond egui's text colour change. | every screen | Medium | ink text, hover/pressed state layers, 2 px focus ring that grows in, 1 px lift on hover (kit buttons); visuals for the rest |
| 8 | Checkboxes/radios, combo boxes, text edits sit on the panel colour with no depth (inputs not sunken). | every screen | Medium | `extreme_bg_color` = page background for fields, 8 px radius, 20 px checkbox |
| 9 | Scroll bars are 10 px solid, eat width, jump into view. | every screen | Low | slim floating bars (3 px idle, 8 px on hover) |
| 10 | Dialogs appear with no transition; backdrop pops. | S-07/S-08, About, confirms | Low | backdrop fade, window fade-in (instant under reduced motion) |
| 11 | No non-blocking confirmation: saved/exported/recovered either say nothing or use modal text. | export, recovery | Medium | toast queue (`kit::toast`, `gui/chrome::queue_toast`) |
| 12 | No command search; every action needs its menu path. | chrome | Medium | Ctrl+K command palette over the same commands as the menu |
| 13 | Window title (egui) and in-dialog heading duplicate each other and are both large. | S-07, S-08 | Low | window title now 20 px serif; duplicate heading listed below |
| 14 | Light theme: panels on `#FFFFFF` with 7:1 grey borders look boxy; the brand wants white page with `#F6F7F9` surfaces and hairlines. | light | Medium | brand tokens + `hairline` for decorative strokes |

Contrast: all text pairs >= 4.5:1 and UI marks >= 3:1 in both themes, now covering every new
token pair (`theme::tests::test_new_token_pairs_contrast`, `test_status_tints_keep_text_contrast`).
The one deliberate change to the old rule set: the idle separator/frame stroke is the brand
hairline (`#1C1F24` / `#E3E5E9`, about 1.1:1), which is decorative under WCAG 1.4.11; every
control boundary (`line`, 3.6-4.4:1) and the focus ring (`accent`, >= 5.4:1) keep the 3:1 rule.

## What changed

* Tokens: brand colours mapped onto the existing names (`paper`, `fill`, `line`, `mid`, `ink`,
  `accent`, `on_accent`, `control`); new `hairline`, `accent_fill`, `amber`, `ok`, `danger`,
  `on_danger`, `hover`, `track`; scales `space`, `radius`, `stroke`, `icon_size`, `type_scale`,
  `elevation`, `state_layer`; `Status` + `Tokens::status_color/status_tint`.
* Fonts: IBM Plex Sans, Sans SemiBold, Mono, Serif Medium, Instrument Sans Bold (About wordmark
  only), embedded with `include_bytes!` from `crates/app/assets/fonts/` with `OFL.txt`.
* Icons: 25 single-stroke vector icons on a 24-unit grid, stroke 1.5 px at 16/20/24 (`icons.rs`),
  no raster.
* Motion: `motion.rs` (tokens below).
* Chrome: workflow bar, status bar, page header, toasts, command palette, banners, About dialog.

## Motion tokens

| Token | Value | Use |
|-------|-------|-----|
| `duration::INSTANT` | 0 | reduced motion, state changes |
| `duration::FAST` | 100 ms | hover/press fade, focus ring, palette row glide |
| `duration::BASE` | 180 ms | indicator glide, collapse/expand, backdrop, progress glide, switch |
| `duration::SLOW` | 260 ms | toast entrance, chart draw-in |
| `Easing::EaseOut / EaseIn / EaseInOut / Linear / Spring` | cubic; spring overshoots about 4 % | entrances / exits / emphasis only (switch thumb) |

Reduced motion (every duration becomes 0): OS client-area-animation setting on Windows, Settings >
General > "Reduce motion", `STOKESFOAM_REDUCE_MOTION=1`. Animations never gate input; repaints are
requested only while a value is in flight; only opacity, colour, indicator position, bar length and
the animated item's own layer offset move (no text reflow). Tests in `motion.rs` cover zero
duration under reduced motion, an idle frame requesting no repaint, an animation completing and
then stopping its repaints, and input not being delayed.

## Components (for the help/presets agent and screen owners)

All in `crate::widgets::kit` unless noted; all take colours from tokens, show a focus ring, and
paint text as ordinary text shapes (found by label in tests).

* Buttons: `button(ui, ButtonKind, Option<Icon>, text, enabled)`, `primary_button`,
  `secondary_button`, `tertiary_button`, `destructive_button`, `icon_button(ui, Icon, label)`.
  One Primary per screen or dialog; Destructive is never a dialog's default.
* Status: `status_chip(ui, Status, text)` (icon + text), `tag(ui, text)`, `banner(ui, Status,
  problem, detail, actions)`, `toast(ctx, Status, text)` + `show_toasts(ctx)` (called by the frame).
* Layout: `page_header(ui, tag, title, subtitle, actions)`, `section(ui, id, title, default_open,
  header_slot, body)` (collapsible group with an optional header slot: put `info_button` or a chip
  there), `empty_state(ui, Icon, title, guidance, action)`.
* Inputs: `segmented(ui, id, &mut usize, labels)`, `switch(ui, &mut bool, label)`.
* Info and help hooks: `info_button(ui, label)` + `popover(ui, &anchor, contents)`,
  `side_panel(ctx, id, open, title, contents)` (slides open, closes with its own button).
* Progress: `progress_bar(ui, Option<f32>, label)`, `spinner(ui, size)`, `skeleton(ui, size)`.
* Data: `table(ui, id, &[Column], rows, max_height, &mut Sort, cell)` sticky header, sortable
  headers, hover row, right-aligned mono numbers.
* Icons: `crate::icons::{Icon, icon(ui, Icon, size, colour), paint}`.
* Motion: `crate::motion::{bool_t, glide, count, hover_press, focus_ring, openness, enter, appear,
  draw_in, indeterminate_phase}`.
* Text: `theme::font::{semibold, mono, title, label_tag, wordmark}` (they need `&Context`: the
  bundled families exist from the frame after `set_fonts`, and the helpers fall back until then).
* Modal plumbing (`widgets::modal`): `backdrop` now fades in; `dialog_window` fades in.

Rules: numbers, paths and code in mono; units in column headers; the one amber value per screen
(`tokens.amber`) is the key number; tooltips say what a number is and where it comes from.

## Remaining per screen (for follow-up agents)

* **S-01 Geometry:** model tree is plain text lines (use `section` + `table`); patch list is a long
  ungrouped list (collapsible, selected-row highlight glide); empty state is text + three buttons
  (use `empty_state` with Import as the primary); viewport overlay text overlaps the canvas;
  domain fields are bare label + input rows (group, show units in mono, validation text beside the
  field). Dock tab chrome is the workspace agent's.
* **S-02 Mesh:** one long form: group into collapsible `section`s with a summary strip on top (cell
  count, quality chips, one amber value); "Mesh" is a plain `ui.button` (use primary); the
  near-surface refinement sentence is a wall of text (small table); disabled `Add Zone` and
  y-plus calculator inputs have no units column; quality table needs `kit::table`.
* **S-03 Case Setup:** wizard steps as a segmented/stepper header, Next/Back as primary/secondary,
  per-field help hooks (info popover), combo boxes keep egui's default arrow.
* **S-04 Run & Monitor:** residual plot colours should use the brand categorical order (dark
  `#5B9BFF #F5A524 #2CC4A8 #F0674E #9B87F5`); the y-axis label overlaps tick labels; the force
  plot shows crosshair text before data; add a summary strip (iteration, time, Courant, status
  chip) and a `progress_bar`; run history is a dense table.
* **S-05 Post-Processing:** control row of four equal buttons (one primary, rest tertiary); the
  viewport is a dark block in the light theme (intentional, add a frame/caption); legend as a
  `kit` colour bar with min/max in mono.
* **S-06 History & Trust:** owned by others; it already inherits tokens, fonts and the arrow glyph.
* **Settings (S-07/S-08):** duplicate title (window bar plus heading); radio-style selectable
  rows should become `segmented`; Save/Close should be primary/secondary with Close the default.
* **Banners in `gui.rs` strips** (history hold, unrecorded history) still use coloured labels and
  plain buttons; convert to `kit::banner`.
* Plots (`egui_plot`) and the 3D viewport are untouched here (viewer agent owns the latter).

## Unverified

* No Windows build or run (this container is Linux): the Windows reduced-motion FFI is the
  existing, unchanged call moved into `motion.rs` (`SystemParametersInfoW`), not `windows-sys`.
* 1920x1080 and 200 % scale were not captured; layout there is the same code with more room.
* The Instrument Sans wordmark (About dialog only) is a Latin subset converted from WOFF.
* Animations were verified by unit tests and by single frames, not by watching them move.
