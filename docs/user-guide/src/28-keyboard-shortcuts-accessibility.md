---
title: "Keyboard shortcuts and accessibility"
---

# Keyboard shortcuts and accessibility {#sec:keys}

This chapter lists every shortcut that the program handles, how dialogs treat the keyboard, and the accessibility behaviour that the source implements. Where the source declares a requirement but this guide did not confirm it on a running Windows machine, the text says so.

## Shortcuts

| Action | Shortcut | Menu item |
|---|---|---|
| Open a project | Ctrl+O | File > Open Project… |
| Export the report | Ctrl+E | File > Export Report… |
| Undo | Ctrl+Z | |
| Redo | Ctrl+Shift+Z | |
| Run the solver | F5 | Run > Run |
| Stop the solver | Shift+F5 | Run > Stop |
| Close a dialog without acting | Escape | |

: Wired shortcuts. {#tbl:shortcuts}

*Source: `crates/app/src/gui.rs`, StokesFOAM 0.1.0. Ctrl+Z and Ctrl+Shift+Z are read as key presses with the Command modifier, which is Ctrl on Windows.*

All shortcuts are ignored while a modal dialog is open. This includes the Recover, Suppress, dependency, About, New Project and Settings dialogs.

### What the menus contain

| Menu | Items |
|---|---|
| **File** | Open Project…, Export Report…, Settings…, Close, Quit |
| **Edit** | Undo, Redo, Cut, Copy, Paste, Select All |
| **View** | Reset Layout |
| **Run** | Run, Stop |
| **Window** | Minimize |
| **Help** | About StokesFOAM |

: Menu bar. {#tbl:menus}

The Edit items are the standard native items of the Windows menu library. The program sets no accelerator on them and handles the undo and redo keys itself. The guide did not test whether clicking **Edit > Undo** or **Edit > Redo** acts. Use the keys. No code in the program handles Ctrl+Y.

The **Settings…** item has no accelerator, because Windows defines no standard one.

### What does not exist

- No command palette.
- No keys to switch between the workflow tabs.
- No saved layout presets. **View > Reset Layout** restores the default dock layout.
- No re-assignment of shortcuts.

## Undo and redo

Ctrl+Z steps back through the edit stack. The edit stack holds one snapshot per edit. Undo is refused, with a message that names the reason and the shortcut, when meshing or the solver is running, when the mesh on disk comes from a different run, or when the case files were edited outside the program. Ctrl+Shift+Z steps forward again. Starting a new edit clears the redo stack.

## Keyboard-only use

| Task | How |
|---|---|
| Move between controls | Tab and Shift+Tab. A visible focus indicator marks the focused control. |
| Press a button | Space or Enter. |
| Close a dialog | Escape. The safe button is the default. |
| Pick a point on the cut plane | **Pick at Plane Centre** on Post-Processing, in place of a click (Chapter 24). |
| Leave a text field | Tab. |

: Keyboard operation. {#tbl:keyboard-ops}

### Dialogs

Modal dialogs follow the same rules:

1. Focus moves into the dialog when it opens.
2. Tab and Shift+Tab stay inside it.
3. Escape picks the safe button. For **Suppress change #N?** that is **Cancel**. For **Recover Project?** the safe default is **Recover**.
4. When the dialog closes, focus returns to the control that opened it.

### What needs a pointer

Face selection in the 3D viewport uses a drag rectangle (box-select) and has no keyboard alternative in this release. The picked-point readout on Post-Processing has the keyboard alternative above.

## Forms and errors

- Fields that the program labels are associated with their label, for example **Autosave interval (seconds)**.
- A validation message appears next to the field and names the problem and the fix.
- After a failed **Save** on Settings > General, focus moves to the invalid field.
- When Mesh refuses to start because an S-01 field is invalid, the program switches to the Geometry tab and focuses that field. The refusal banner on Mesh has an **OK** button.
- Errors with a next action appear as banners with a button, for example **Retry**, **OK** or **Dismiss**. Every banner button is reachable with Tab.

## Per-screen keyboard notes

| Screen | Notes |
|---|---|
| Geometry | The model tree, the Properties panel and the Log panel are dock panels reached with Tab. Naming a patch needs a selection made with the pointer. |
| Mesh | **Start**, **Cancel**, the refusal **OK** button and the override dialog are keyboard operable. |
| Case Setup | Each step is a form. Tab moves between fields. The error for a field is shown next to it. |
| Run & Monitor | F5 and Shift+F5 start and stop. **Stop** asks nothing; **Kill now** ends the run at once. |
| Post-Processing | **Pick at Plane Centre** replaces the click. Ctrl+E exports. |
| History & Trust | Row buttons, both dialogs and the study form are reachable with Tab. Escape cancels dialogs. |

: Keyboard notes by screen. {#tbl:keyboard-by-screen}

## Themes and contrast

Choose Dark, Light or Follow system in Settings > General (@sec:settings). Follow system reads the Windows app-mode setting.

The theme tokens in `crates/app/src/theme.rs` are checked by unit tests against the WCAG 2.2 contrast ratios: at least 4.5:1 for body text and warning and error text, and at least 3:1 for control boundaries and for the cut-plane and picked-point graphics against the viewport background. These tests run on the token values, not on the rendered window.

Failures and gates also appear as text banners and strip labels, so colour is not the only carrier of status.

## Reduced motion

At start the program reads the Windows setting for client-area animation. When the setting is off, the program sets the interface animation time to zero. Non-essential animation is then replaced by an instant transition. The program reads the setting once at start. Restart after you change it.

## Window size and scaling

The window cannot be made smaller than 1024 by 768 pixels. The default layout is designed for 1920 by 1080 and for 200 % display scaling on a 4K monitor. The guide did not confirm these on a running Windows machine. The window size, position, maximised state and dock layout are restored at the next start. A saved position is clamped to a visible display.

## Screen readers

The interface is drawn by the egui toolkit. The guide did not test any screen reader. Do not assume that controls are exposed to assistive technology. Chapter 54 lists this as a limit.

## Tips

- Use F5 and Shift+F5 for run and stop instead of moving to Run & Monitor.
- Press Escape to leave a dialog you opened by mistake.
- Press Ctrl+E from any tab to jump to the report. If no converged run is open, a banner says `Nothing to export yet: Post-Processing has no converged run open.`

## Common mistakes

- Pressing Ctrl+Y for redo. Use Ctrl+Shift+Z.
- Pressing a shortcut while a dialog is open. It is ignored.
- Expecting Ctrl+Z to undo a mesh run while it is still running. The program refuses and says why.
