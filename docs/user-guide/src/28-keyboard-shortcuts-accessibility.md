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

All shortcuts are ignored while a modal dialog is open. Only Ctrl+Shift+Z is wired for Redo; a Ctrl+Y shown beside the menu item is not verified. There is no command palette, no tab-switching shortcut and no layout preset. **View > Reset Layout** restores the dock layout.

## Keyboard-only use

- Tab and Shift+Tab move focus between controls.
- Space or Enter presses the focused button.
- Modal pages move focus into themselves, keep Tab inside, and close on Escape.
- On a confirm dialog the default button is the safe one. The dialog `Suppress change #N?` has **Cancel** as default.
- Face selection in the viewport (box-select) needs a pointer. No keyboard alternative is documented.

## Themes and contrast

Choose Dark, Light or Follow system in Settings > General (@sec:settings). Failures and gates show text banners and strip labels in addition to colour. Contrast ratios have not been measured.

## Scaling and motion

The window scales with the Windows display scaling setting. Reduced-motion behaviour has not been verified.

::: note
Screen-reader support depends on the egui toolkit and is limited. Chapter 54 lists this.
:::
