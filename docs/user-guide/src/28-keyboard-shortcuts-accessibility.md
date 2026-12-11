---
title: "Keyboard shortcuts and accessibility"
---

# Keyboard shortcuts and accessibility {#sec:keys}

## Shortcuts

| Action | Shortcut | Menu |
|---|---|---|
| Open a project | Ctrl+O | File > Open Project… |
| Export the report | Ctrl+E | File > Export Report… |
| Undo | Ctrl+Z | Edit > Undo |
| Redo | Ctrl+Shift+Z | Edit > Redo |
| Run the solver | F5 | Run > Run |
| Stop the solver | Shift+F5 | Run > Stop |
| Close a dialog | Escape | |

: Wired shortcuts. {#tbl:shortcuts}

All shortcuts are ignored while a modal dialog is open. The Edit menu shows Ctrl+Y for Redo in some builds; only Ctrl+Shift+Z is wired. There is no command palette, no tab-switching shortcut and no layout preset. **View > Reset Layout** restores the dock layout.

## Keyboard-only use

- Tab and Shift+Tab move focus between controls.
- Space or Enter presses the focused button.
- Modal pages move focus into themselves, keep Tab inside, and close on Escape.
- On a confirm dialog the default button is the safe one. **Suppress change** has Cancel as default.
- Face selection in the viewport (box-select) needs a pointer. The patch can also be named from the Properties panel after selecting.

## Themes and contrast

Choose Dark, Light or Follow system in Settings > General (@sec:settings). Status is never carried by colour alone: failures and gates also show text banners and strip labels.

## Scaling and motion

The window scales with the Windows display scaling setting. Animations are limited to progress indicators.

::: note
Screen-reader support depends on the egui toolkit and is limited. Chapter 54 lists this.
:::
