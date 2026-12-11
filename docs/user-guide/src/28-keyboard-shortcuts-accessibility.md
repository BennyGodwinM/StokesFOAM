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
| Undo | Ctrl+Z | Edit > Undo |
| Redo | Ctrl+Y or Ctrl+Shift+Z | Edit > Redo |
| Open the command palette | Ctrl+K | |
| Open or close help for this screen | F1 | Help > Help Topics (opens only) |
| Full screen on or off | F11 | View > Full Screen |
| Zoom the interface in | Ctrl+= (or Ctrl++) | View > Zoom In |
| Zoom the interface out | Ctrl+- | View > Zoom Out |
| Interface at 100 % | Ctrl+0 | View > Actual Size |
| Open in ParaView | Ctrl+Shift+O | View > Open in ParaView |
| Run the solver | F5 | Run > Run |
| Stop the solver | Shift+F5 | Run > Stop |
| Close a dialog, the palette or the help panel without acting | Escape | |

: Application shortcuts. {#tbl:shortcuts}

*Source: `crates/app/src/gui.rs`, `gui/chrome.rs`, `help/panel.rs` and `workspace/scaling.rs`, StokesFOAM 0.1.0. Ctrl+Z, Ctrl+Shift+Z, Ctrl+K and Ctrl+Shift+O are read with the Command modifier, which is Ctrl on Windows.*

While a modal dialog is open, the shortcuts are ignored, except the zoom keys (Ctrl+=, Ctrl+-, Ctrl+0) and F11. F1 is also ignored while a dialog is open.

**Ctrl+Shift+O** acts on the open tab: Mesh, Run & Monitor or Post-Processing. On any other tab it stays on that tab and shows the banner `There is nothing to open in ParaView on this screen.` above it.

### 3D viewer keys

These keys act while the pointer is over a 3D view or the view has keyboard focus. Keys held with Ctrl are passed to the application instead.

| Key | Action |
|---|---|
| F | Fit all |
| Shift+F | Fit the selection |
| I | Isometric view |
| X, Y, Z | View along +X, +Y, +Z; with Shift, the opposite side |
| P | Perspective or orthographic (not in 2D) |
| W | Wireframe on or off |
| E | Surface with edges on or off |
| S | Smooth or flat shading |
| Arrow keys | Rotate; with Shift, pan; with Alt, roll. In 2D, pan |
| + or = / - | Zoom in / out |
| Enter or Space | Pick at the centre of the view |
| Escape | Clear the selection, measurements and the query |

: 3D viewer keys. {#tbl:viewer-keys}

### What the menus contain

| Menu | Items |
|---|---|
| **File** | Open Project…, Export Report…, Settings…, ParaView Settings…, Close, Quit |
| **Edit** | Undo, Redo, Cut, Copy, Paste, Select All |
| **View** | Full Screen, Zoom In, Zoom Out, Actual Size, Workspace (Geometry, Mesh, Setup, Run, Results), Layouts…, Tools (3D Viewport, Model Tree, Properties, Log, Residuals, Mesh Quality, 3D View 2), Dock All Windows, Reset Layout, Open in ParaView |
| **Run** | Run, Stop |
| **Window** | Minimize |
| **Help** | Help Topics (F1), About StokesFOAM |

: Menu bar. {#tbl:menus}

**Edit > Undo** and **Edit > Redo** are application items: they do the same as Ctrl+Z and Ctrl+Y. Cut, Copy, Paste and Select All are the standard Windows items and act in text fields. **Settings…** has no accelerator, because Windows defines no standard one.

Open help with F1, **Help > Help Topics**, the palette entry **Help Topics** or the **Help (F1)** button in the page header. F1 and the button close the panel when it is open; **Help Topics** always opens it at the topic of the screen on show.

### The command palette

**Ctrl+K** opens the command palette. Type part of a command's name, move with the Up and Down arrows, and press Enter. Escape closes it. Tab stays inside the palette, and focus returns to the control that had it. The palette lists **Go to <tab>** for each workflow tab: this is the keyboard way to switch tabs. Chapter 4 lists every command (@tbl:palette).

The palette and the Edit menu show **Redo** with Ctrl+Y. Ctrl+Shift+Z also redoes.

### What does not exist

- No re-assignment of shortcuts.
- No dedicated key for each workflow tab. Use Ctrl+K and **Go to <tab>**.

## Undo and redo

Ctrl+Z steps back through the edit stack. The edit stack holds one snapshot per edit. Undo is refused, with a message that names the reason and the shortcut, when meshing or the solver is running, when the mesh on disk comes from a different run, or when the case files were edited outside the program. Ctrl+Y or Ctrl+Shift+Z steps forward again. Starting a new edit clears the redo stack.

## Keyboard-only use

| Task | How |
|---|---|
| Move between controls | Tab and Shift+Tab. A visible focus indicator marks the focused control. |
| Press a button | Space or Enter. |
| Close a dialog | Escape. The safe button is the default. |
| Switch tabs | Ctrl+K, then **Go to <tab>**. |
| Run any menu command | Ctrl+K, then its name. |
| Select a face in a 3D view | Tab to the view, rotate it with the arrow keys until the face is in the centre, then press Enter. **Select > Select all** selects every face. |
| Pick a point on the cut plane | **Pick at Plane Centre** on Post-Processing, or Enter on the focused viewport (Chapter 24). |
| Get help on a field | Tab to its ⓘ and press Enter, or press F1 for the screen's topic. |
| Leave a text field | Tab. |

: Keyboard operation. {#tbl:keyboard-ops}

### Dialogs

Modal dialogs follow the same rules:

1. Focus moves into the dialog when it opens.
2. Tab and Shift+Tab stay inside it.
3. Escape picks the safe button. For **Suppress change #N?**, **Roll back to change #N?** and the dependency dialogs that is **Cancel**. For **Recover Project?** the safe default is **Recover**.
4. When the dialog closes, focus returns to the control that opened it.

The command palette, the preset dialogs and **Workspace Layouts** follow the same rules. The help panel is not modal: the screen stays usable beside it, and Escape with focus in the panel closes it.

### What needs a pointer

Box, lasso and Ctrl-click selection in a 3D view need a pointer. The keyboard route above selects one face at a time. Tearing a tab off into a detached window needs a drag; **Detach to New Window** on the tab's context menu does the same without one, and **Dock Back** returns it.

## Forms and errors

- Fields that the program labels are associated with their label, for example **Autosave interval (seconds)**.
- A validation message appears next to the field and names the problem and the fix.
- After a failed **Save** on Settings > General, focus moves to the invalid field.
- When Mesh refuses to start because an S-01 field is invalid, the program switches to the Geometry tab and focuses that field. The refusal banner on Mesh has an **OK** button.
- Errors with a next action appear as banners with a button, for example **Retry**, **OK** or **Dismiss**. Every banner button is reachable with Tab.
- A disabled control is skipped by Tab; its hover text says why it is disabled.

## Per-screen keyboard notes

| Screen | Notes |
|---|---|
| Geometry | The Model Tree, Properties and Log panels are dock panels reached with Tab. The 3D view takes the viewer keys. A face list row can be selected with the keyboard. |
| Mesh | The mesh buttons, the refusal **OK** button and the dialog `Override mesh-quality gate?` are keyboard operable. |
| Case Setup | Each step is a form. Tab moves between fields. The error for a field is shown next to it. |
| Run & Monitor | F5 and Shift+F5 start and stop. **Kill now** ends the run at once. |
| Post-Processing | **Pick at Plane Centre** replaces the click. Ctrl+E exports. Ctrl+Shift+O opens the view in ParaView. |
| History & Trust | Row buttons (**Suppress this change**, **Restore this change**, **Roll back to here**, **Undo rollback**), the dialogs and the study form are reachable with Tab. Disabled row buttons are skipped. Escape cancels dialogs. |

: Keyboard notes by screen. {#tbl:keyboard-by-screen}

## Themes and contrast

Choose Dark, Light or Follow system in Settings > General (@sec:settings). Follow system reads the Windows app-mode setting.

The theme tokens in `crates/app/src/theme.rs` are checked by unit tests against the WCAG 2.2 contrast ratios: at least 4.5:1 for body text and warning and error text, and at least 3:1 for control boundaries and for the cut-plane and picked-point graphics against the viewport background. These tests run on the token values, not on the rendered window.

Failures and gates also appear as text banners and strip labels, so colour is not the only carrier of status.

## Reduced motion {#sec:keys-motion}

StokesFOAM animates a few things: the tab indicator gliding to the selected tab, hover and focus feedback, dialog and screen transitions, layout changes between workspaces, and 3D-view camera moves (fit, standard views). Reduced motion makes every one of them instant. Animation never delays input: a click acts on the frame it arrives.

Reduced motion is on when any of these is set:

- the Windows animation setting is off (**Animation effects** under Settings > Accessibility > Visual effects on Windows 11; **Show animations in Windows** on Windows 10), read once when StokesFOAM starts;
- **Reduce motion** in **Settings > General** is on (applies at once after **Save**);
- the environment variable `STOKESFOAM_REDUCE_MOTION` is `1`.

After you change the Windows setting, restart StokesFOAM, or turn on **Reduce motion** in Settings > General.

## Window size and scaling

The window cannot be made smaller than 1024 by 768 pixels. At that size, side panels too narrow to be useful become rails that you click to expand, and screens scroll instead of clipping (Chapter 4). The default layout is designed for 1920 by 1080 and for 200 % display scaling on a 4K monitor. The guide did not confirm these on a running Windows machine.

Text and controls follow the Windows display scaling of the monitor each window is on. The UI zoom (Ctrl+=, Ctrl+-, Ctrl+0) scales them further, from 50 % to 300 %, and is kept between sessions.

The window size, position, maximised and full-screen state, the dock layout of every stage and every detached window are restored at the next start. A saved position is clamped to a visible display.

## Screen readers

The interface is drawn by the egui toolkit. Controls carry accessible names (for example the search pill is `Search commands` and an ⓘ is `Help: <field>`), but the guide did not test any screen reader. Do not assume that controls are exposed to assistive technology. Chapter 54 lists this as a limit.

## Tips

- Use F5 and Shift+F5 for run and stop instead of moving to Run & Monitor.
- Press Ctrl+K and type two or three letters instead of hunting through menus.
- Press Escape to leave a dialog you opened by mistake.
- Press Ctrl+E from any tab to jump to the report. If no converged run is open, a banner says `Nothing to export yet: Post-Processing has no converged run open.`
- Ctrl+0 restores the interface size if a zoom key was pressed by accident.

## Common mistakes

- Pressing a shortcut while a dialog is open. It is ignored.
- Pressing a viewer key (F, W, X…) while the pointer is not over the 3D view and the view does not have focus. The key goes elsewhere.
- Expecting Ctrl+Z to undo a mesh run while it is still running. The program refuses and says why.
