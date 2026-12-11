---
title: Installation
---

# Installation {#sec:installation}

StokesFOAM needs three things on the same computer: Windows, a WSL2 distribution, and an OpenFOAM installation inside that distribution. This chapter takes you from a clean Windows machine to the point where StokesFOAM shows your OpenFOAM installation in **Settings > OpenFOAM**.

::: note
Version 0.1.0 does not ship with an installer, and it is not code-signed. A signed installer is planned. This chapter therefore describes installing the prerequisites and starting the program from the build you were given. It does not describe an installer wizard, because there is none.
:::

## What you need

| Requirement | Detail |
|---|---|
| Operating system | Windows 10 or Windows 11 with WSL2 available. |
| Display | At least 1024 by 768 pixels. The window refuses to shrink below this size. |
| WSL2 distribution | A WSL2 distribution such as Ubuntu. WSL version 1 distributions are not supported; StokesFOAM lists WSL2 distributions only. |
| OpenFOAM | OpenFOAM v2406 or OpenFOAM 11, installed inside the distribution. Other releases are detected but rejected with the message `That folder holds <version>, which StokesFOAM does not drive. Choose an OpenFOAM v2406 or OpenFOAM 11 installation.` |
| MPI | An MPI runtime (`mpirun`) in the distribution, if you want to mesh or solve on more than one core. OpenFOAM packages normally pull it in. |
| Disk space | A few gigabytes for OpenFOAM, and room for cases. Meshes of tens of millions of cells need many gigabytes per run. |
| Network | Needed only to download Windows features, the distribution and OpenFOAM. StokesFOAM itself never uses the network. |

: What you need. {#tbl:02-1-what-you-need}

::: warning
This guide has not been checked on every Windows build. The Windows-side steps below follow Microsoft's standard WSL procedure and the OpenFOAM packages follow the OpenFOAM projects' instructions as of this writing. If a vendor page differs from this chapter, follow the vendor page.
:::

## Step 1: Install WSL2 and a distribution

1. Open **Windows Terminal** or **Command Prompt** as a normal user.
2. Install WSL with Ubuntu:

   ```
   wsl --install -d Ubuntu
   ```

3. Restart Windows if the installer asks you to.
4. Start **Ubuntu** from the Start menu once. It asks for a Linux user name and password. Choose any; they are only used inside the distribution.
5. Confirm that the distribution runs as WSL version 2:

   ```
   wsl --list --verbose
   ```

   The `VERSION` column must show `2` for the distribution.

If the column shows `1`, convert it with `wsl --set-version Ubuntu 2`.

**How you know it worked.** `wsl --list --verbose` lists your distribution with version 2. If WSL is not installed at all, StokesFOAM later reports `WSL is not installed on this computer, so no OpenFOAM installation can be found...` and the headless command prints a similar line.

## Step 2: Install OpenFOAM in the distribution

Install the OpenFOAM release you want inside Ubuntu (not in Windows). You may install both releases side by side; StokesFOAM lets you choose between them.

Open the Ubuntu terminal and follow the instructions of the OpenFOAM project that publishes the release:

- **OpenFOAM v2406** (ESI/OpenCFD): use the apt repository described at `openfoam.com`. The usual result is a folder `/usr/lib/openfoam/openfoam2406`.
- **OpenFOAM 11** (OpenFOAM Foundation): use the apt repository described at `openfoam.org`. The usual result is a folder `/opt/openfoam11`.

StokesFOAM searches exactly these places inside every WSL2 distribution:

- `/usr/lib/openfoam/openfoam*`
- `/opt/openfoam*`

In each folder it reads `etc/bashrc` and asks OpenFOAM for its `WM_PROJECT_VERSION`. Only the versions `v2406` and `11` are accepted. If you installed OpenFOAM somewhere else, for example in your home folder, use **Browse…** in Settings > OpenFOAM (@sec:settings-openfoam).

**How you know it worked.** In the Ubuntu terminal, source the environment file and run a solver with `-help`:

```
source /usr/lib/openfoam/openfoam2406/etc/bashrc
simpleFoam -help
```

For OpenFOAM 11 use `source /opt/openfoam11/etc/bashrc` and `foamRun -help`. Both print usage text and return to the prompt.

::: tip
You do not need to source `etc/bashrc` yourself for StokesFOAM. The application sources it for every program it starts. The commands above are only a check.
:::

## Step 3: Start StokesFOAM

Run the `stokesfoam.exe` you were given. There is no installer, so you may place it in any folder and create a shortcut yourself.

On the first start:

1. A window titled `StokesFOAM — Geometry Workspace` opens on the **Geometry** tab.
2. In the background, StokesFOAM looks for OpenFOAM installations in every WSL2 distribution. This takes a few seconds. While it runs, **Settings > OpenFOAM** shows `Looking for WSL2 distributions and OpenFOAM installations…`.
3. If exactly one installation is found, StokesFOAM chooses it for you. If several are found, you choose one yourself (below).

Only one StokesFOAM window can run at a time. Starting it a second time brings the existing window to the front. If the existing window is frozen, the second start reports `StokesFOAM is already running, but its window did not respond.` and tells you to close the first copy (end it in Task Manager if no window is open) and start again.

## Step 4: The first-run check

The first run of the program is the moment to confirm the prerequisites. StokesFOAM has no separate setup wizard. The check consists of the automatic OpenFOAM search plus the **Settings > OpenFOAM** dialog.

![The OpenFOAM check on first run, showing the installations that were found.](img/screens/first-run-check-dark.png){#fig:first-run-check width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

To run the check:

1. Choose **File > Settings…**.
2. Wait for the list to finish loading.
3. Read the result.

| What the dialog shows | Meaning | What to do |
|---|---|---|
| A row such as `OpenFOAM v2406   /usr/lib/openfoam/openfoam2406   (chosen)` under your distribution | The installation was found and chosen. | Click **Close**. You are ready. |
| Rows without `(chosen)` | Found, but not chosen because there is more than one. | Select the one you want and click **Save**. |
| `No WSL2 distribution was found. Install a WSL2 distribution such as Ubuntu and OpenFOAM in it, then choose Refresh.` | WSL has no distribution. | Do Step 1, then click **Refresh**. |
| `No OpenFOAM installation was found in WSL2 distribution '<d>'. Install OpenFOAM v2406 or OpenFOAM 11 in it, then choose Refresh.` | The distribution exists but has no OpenFOAM in a standard place. | Do Step 2, or use **Browse…**, then click **Refresh**. |
| `WSL is not installed on this computer, so no OpenFOAM installation can be found...` | `wsl.exe` is missing. | Install WSL (Step 1). |

: Step 4: The first-run check. {#tbl:02-2-step-4-the-first-run-check}

If you try to mesh or run before an installation is chosen, the screen shows a banner with an **Open Settings** button instead. The four banners are:

- `No OpenFOAM installation is chosen.` / `Open Settings > OpenFOAM to choose one.`
- `No OpenFOAM installation was found in WSL2.` / `Open Settings > OpenFOAM to add one.`
- A message that the chosen installation is missing / `Open Settings > OpenFOAM to choose another.`
- `StokesFOAM is still looking for OpenFOAM installations in WSL2.` / `Try again in a moment, or open Settings > OpenFOAM to choose one.`

The banner disappears by itself once a usable installation is chosen. You do not need to restart.

::: note
Requirements BAS-16 and VER-07 call for a first-run verification that the whole toolchain works. In version 0.1.0 the verification is the installation search described above. StokesFOAM does not run a test simulation for you. The 15-minute run in Chapter 3 is the practical end-to-end test.
:::

## Choosing between two installations

If both OpenFOAM v2406 and OpenFOAM 11 are installed, both appear in the list. Each installation has a key of the form `<distribution>:<version>`, for example `Ubuntu:v2406` or `Ubuntu:11`. The choice is stored in the application state file and used by:

- meshing,
- solver runs,
- the mesh-convergence study,
- headless runs (unless you override it with `--openfoam`).

The two releases are driven differently. The reconstruct step after meshing is `reconstructParMesh -constant` on v2406 and `reconstructPar -constant` on OpenFOAM 11. The case files are written in each release's own layout (for example `transportProperties` for v2406 and `physicalProperties` for OpenFOAM 11). You do not have to know this, but it explains why a case written for one release does not run unchanged on the other. Re-run **Solve** after changing the chosen installation.

## Working offline

After installation, StokesFOAM works with the network disconnected. It has no update check, no licence check and no telemetry. The only external processes it starts are `wsl.exe`, programs inside your WSL2 distribution, and Notepad (to show a log file when you click **View log**).

Everything it writes goes to files on your own disk (@sec:projects).

## Where StokesFOAM keeps its own settings

The application keeps a small state file at

```
%APPDATA%\StokesFOAM\app-state.json
```

It stores the window position and size, whether the window was maximised, the last active tab, the last project, the docking layout of the Geometry tab, your OpenFOAM choice, and the **Settings > General** values. Your projects are not stored there. Deleting this file resets the window and the settings to defaults and does not delete any project.

## Uninstalling

There is no installer, so there is no uninstaller. To remove StokesFOAM completely:

1. Close the application.
2. Delete `stokesfoam.exe` and any shortcut you made.
3. Optionally delete the settings folder `%APPDATA%\StokesFOAM`.
4. Optionally delete the temporary OpenFOAM case folder `%TEMP%\stokesfoam-case` (see @sec:projects for why it is there).
5. Your projects are in your `Documents` folder (or wherever you moved them). Delete or keep them as you wish. They are plain JSON files.

Removing StokesFOAM does not remove WSL2 or OpenFOAM. To remove them, use `wsl --unregister <distribution>` (this deletes the whole distribution and everything in it) or remove the OpenFOAM packages inside the distribution.

::: warning
`wsl --unregister` deletes the distribution's entire file system, including any OpenFOAM cases you stored inside it. Back up what you need first.
:::

## Checking the version

From a command prompt:

```
stokesfoam --version
```

prints `stokesfoam v0.1.0`. The same version appears on the version button at the right end of the workflow bar. Clicking it opens **About StokesFOAM**, which also shows the current theme and the OpenFOAM licence notice. Press Escape or click **Close** to leave it.

## If something does not work

Chapter 50 lists the messages you may see, with a cause and a fix for each. The most common installation problems are:

- OpenFOAM installed in Windows rather than in WSL2: StokesFOAM cannot use it.
- OpenFOAM installed in a non-standard folder: use **Browse…**.
- A WSL1 distribution: convert it with `wsl --set-version`.
- WSL not started: run any `wsl` command once, or open the Ubuntu app, and click **Refresh**.
