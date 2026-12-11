---
title: "S-03 Case Setup"
---

# S-03 Case Setup {#sec:s03}

The **Case Setup** tab (page heading `Case Setup`) is a four-step wizard. You say what each mesh patch is, give the flow conditions and the turbulence model, choose the numerical schemes, and click **Solve**. **Solve** writes the OpenFOAM case files. You never edit a dictionary by hand.

## Purpose

- Assign a role to each boundary patch of the mesh.
- Enter the inflow speed, turbulence quantities and fluid viscosity.
- Optionally switch on force and moment monitoring.
- Choose the turbulence model and the discretisation schemes.
- Write a complete case: `controlDict`, `fvSchemes`, `fvSolution`, the field files in `0/`, the fluid and turbulence property files, and the force function objects.

## When the tab is available

The **Case Setup** tab stays greyed out until the mesh passes the quality gate or you record an override on the Mesh screen. It never opens while a named patch has 0 faces in the mesh (Chapter 21).

The screen is built from the actual patches found in `constant/polyMesh/boundary` of the case folder. If you re-mesh, the wizard keeps your values but **Run & Monitor** locks until you click **Solve** again, because meshing rewrote the case files.

## Anatomy

![Step 2 of the Case Setup wizard, Boundary Conditions.](img/screens/s03-case-setup-step2-dark.png){#fig:s03-step2 width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

Every step has the same layout.

1. A heading line: `Step N of 4 · <step name> · Steady incompressible RANS (simpleFoam)`.
2. The step's fields, each with its label, its unit in the label, and its error message directly beneath it.
3. The navigation buttons at the bottom: **Back** (from step 2 on) and **Next**. On step 4 the buttons are **Solve** and **Back**.

The four steps are **Patch Roles**, **Boundary Conditions**, **Numerics** and **Review**.

## The states

| State | What you see | How you leave it |
|---|---|---|
| **Empty** | `Choose a solver family to begin.` and a list **Solver family** showing `Select a solver family`. | Choose `Steady incompressible RANS (simpleFoam)`. It is the only family in this version. |
| **Populated** (steps 1 to 4) | The wizard. | Fill each step and click **Solve**. |
| **Populated, solved** | Only the line `Case written — no manual dictionary edit required.` | See "After Solve". |
| **Error** | `Could not set up the case.`, one or more messages, and **Retry**. | Fix the cause and click **Retry**. |

: The states. {#tbl:22-1-the-states}

![The Empty state: choose a solver family to begin.](img/screens/s03-case-setup-empty-dark.png){#fig:s03-empty width=90% fig-alt="The Case Setup screen before a solver family is chosen: the heading Choose a solver family to begin, a short explanation, and the Solver family list showing Select a solver family."}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

Choosing the family reads the patch list from the mesh and starts the wizard on step 1 with one row per patch, every role unassigned. Nothing is chosen for you. The wizard prefills only two values that have a declared default: the kinematic viscosity and the turbulence length scale. It never prefills the inlet velocity or the turbulence intensity.

### The Error state

If the patch list cannot be read: `The mesh's patch list (constant/polyMesh/boundary) could not be read. Re-run meshing on the Mesh Workspace, then click Retry.` Go to the Mesh screen, click **Re-mesh**, and come back.

If **Solve** fails while writing files, the Error state lists the first problem. Click **Retry** to return to the Review step.

## Step 1: Patch Roles

![Step 1, Patch Roles.](img/screens/s03-case-setup-step1-dark.png){#fig:s03-step1 width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

The step shows a table with columns **Patch** and **Role**, one row per patch of the mesh.

| Role | What it means | Typical patch |
|---|---|---|
| **Inlet** | Fixed inflow velocity and turbulence values, zero-gradient pressure. | A far-field face the flow enters |
| **Outlet** | Fixed pressure of 0, zero-gradient velocity. | A far-field face the flow leaves |
| **Wall** | No-slip wall with wall functions. | The body |
| **Freestream** | A far-field boundary that switches between inflow and outflow. | The single `domain` patch that the mesh step creates around the whole domain |

: Step 1: Patch Roles. {#tbl:22-2-step-1-patch-roles}

For the wing-box meshes StokesFOAM makes, there are two patches: `domain` (the whole outer box, type `patch`) and your named surface (type `wall`). Assign **Freestream** to `domain` and **Wall** to your surface.

Patches that the mesh itself constrains (`empty`, `symmetry`, `symmetryPlane`, `wedge`, `cyclic`, `cyclicAMI`) have no choice. They show `<type> (set by the mesh)`.

| Message | Cause | Fix |
|---|---|---|
| `Patch '<p>' is missing a required field: Role. Choose Inlet, Outlet, Wall, or Freestream.` | A role is not assigned. | Choose one. |
| `Patch '<p>' is a '<t>' patch in the mesh, so it cannot use the Wall role (wall functions need a wall patch). Choose Inlet, Outlet, or Freestream.` | You gave Wall to a patch whose mesh type is not `wall`, for example the far-field `domain` patch. | Choose another role. |
| `Patch '<p>' is not a valid OpenFOAM name. Rename it on the Geometry Workspace using letters, digits, and underscores.` | The patch name contains other characters. | Use Ctrl+Z on the Geometry screen to remove the name and name the faces again, then re-mesh. |

: Step 1: Patch Roles. {#tbl:22-3-step-1-patch-roles}

The role cell is also the patch's boundary-condition field. When the roles are written, the case gets these boundary conditions.

| Role | Velocity `U` | Pressure `p` | `k`, `epsilon` or `omega` | `nut` |
|---|---|---|---|---|
| **Inlet** | `fixedValue` at the inflow | `zeroGradient` | `fixedValue` at the inflow value | `calculated` |
| **Outlet** | `zeroGradient` | `fixedValue 0` | `inletOutlet` | `calculated` |
| **Wall** | `noSlip` | `zeroGradient` | wall function (`kqRWallFunction`, `epsilonWallFunction` or `omegaWallFunction`) | `nutkWallFunction` |
| **Freestream** | `freestreamVelocity` | `freestreamPressure` (value 0) | `inletOutlet` | `calculated` |

: Step 1: Patch Roles. {#tbl:22-4-step-1-patch-roles}

The inflow is always along +X.

## Step 2: Boundary Conditions

This step has the physical inputs, the optional force monitoring and the turbulence model.

### Flow inputs

| Field | Unit | Default | Range | Effect |
|---|---|---|---|---|
| **Inlet velocity (m/s)** | m/s | none (required) | greater than 0 | Freestream speed along +X. |
| **Turbulence intensity (%)** | % | none (required) | greater than 0 and at most 100 | Sets the inflow turbulent kinetic energy. |
| **Turbulence length scale (m)** | m | `0.07 × chord` (shown as `Default: 0.07 × chord (X m)` while unchanged) | greater than 0 | Sets the inflow dissipation. |
| **Kinematic viscosity (m^2/s)** | m^2/s | `1.5e-5` (shown as `Default: air at 20 °C` while unchanged) | greater than 0 | The fluid's viscosity ν. |

: Flow inputs. {#tbl:22-5-flow-inputs}

The chord is the X extent of the geometry, converted to metres through the project's unit.

The inflow turbulence values are computed from the inputs: with inlet speed $U$, intensity $I$ (a fraction) and length scale $L$,

$$k = \tfrac{3}{2}\,(U I)^2,\qquad \varepsilon = C_\mu^{3/4}\,\frac{k^{3/2}}{L},\qquad \omega = \frac{\sqrt{k}}{C_\mu^{1/4}\,L},\qquad C_\mu = 0.09 .$$

### Messages for the flow inputs

| Message | Cause |
|---|---|
| `<name> is required. Enter a value in <unit>.` | The field is empty. |
| `<name> must be a number. Enter a number in <unit>, e.g. <example>.` | Not a number. The examples are `10` for velocity, `5` for intensity, `0.01` for length scale, `1.5e-5` for viscosity. |
| `<name> must be greater than 0. Enter a positive value in <unit>, e.g. <example>.` | Zero or negative. |
| `Turbulence intensity must be at most 100 %. Enter a value between 0 and 100, e.g. 5.` | Over 100. |

: Messages for the flow inputs. {#tbl:22-6-messages-for-the-flow-inputs}

Errors for fields that you left empty show only after a blocked **Next**. Errors for text you typed show at once.

### Monitor forces and moments

The checkbox **Monitor forces and moments** is off by default. When on, it writes `forces` and `forceCoeffs` function objects, and it requires every one of the following fields. None is prefilled.

| Field | Unit | Range | Effect |
|---|---|---|---|
| **Moment centre X** (and **Y**, **Z**) | project unit | any number | Point about which moments are taken. |
| **Freestream density (kg/m^3)** | kg/m^3 | greater than 0 | Reference density for coefficients (for example 1.225 for air at sea level). |
| **Reference length (<unit>)** | project unit | greater than 0 | Length for the moment coefficient. |
| **Reference area (<unit>^2)** | project unit squared | greater than 0 | Area for the force coefficients. |
| **Drag direction (x, y, z)** | none | three numbers, not zero | Direction in which drag acts. Scaled to unit length. |
| **Lift direction (x, y, z)** | none | three numbers, not zero, perpendicular to drag | Direction in which lift acts. |

: Monitor forces and moments. {#tbl:22-7-monitor-forces-and-moments}

A read-only line `Pitch axis (lift x drag): (x, y, z)` shows the axis about which the moment coefficient is taken. It shows a dash until both directions are valid.

Vectors can be typed as `1 0 0`, `1, 0, 0` or `(1, 0, 0)`.

| Message | Cause |
|---|---|
| `Force and moment monitoring needs a Wall patch to integrate over. Give a patch the Wall role on the Patch Roles step, or switch monitoring off.` | No patch has the Wall role. |
| `Moment centre X is required. Enter a value in <unit>.` | Empty. |
| `Freestream density is required. Enter a value in kg/m^3.` / `...must be a number. Enter a value in kg/m^3, e.g. 1.225.` / `...must be greater than 0...` | Missing or bad density. |
| `Drag direction is required. Enter three numbers (x, y, z), e.g. (1, 0, 0).` | Empty. |
| `Drag direction must be three numbers (x, y, z). Enter it like (1, 0, 0).` | Wrong count or non-numbers. |
| `Drag direction cannot be zero. Enter the direction of the freestream flow.` | All zeros. |
| `Lift direction cannot be zero. Enter a direction at 90 degrees to the drag direction.` | All zeros. |
| `Lift direction must be perpendicular to the drag direction. Enter a direction at 90 degrees to it.` | Not at 90 degrees. |
| `The project has no length unit, so the moment centre and reference lengths cannot be converted to metres. Create a project ...` | No project is open. |

: Monitor forces and moments. {#tbl:22-8-monitor-forces-and-moments}

For the flow along +X, use drag `1 0 0`. Choose the lift direction from your body's own geometry: `0 0 1` or `0 1 0` are the usual choices.

### Turbulence model

The list **Turbulence model** offers `kEpsilon` (the default) and `kOmegaSST`. The choice decides whether the case carries an `epsilon` field (`kEpsilon`) or an `omega` field (`kOmegaSST`), and which wall function is used for it.

## Step 3: Numerics

![Step 3, Numerics.](img/screens/s03-case-setup-step3-dark.png){#fig:s03-step3 width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

| Field | Default | Effect |
|---|---|---|
| **Divergence scheme** | `Gauss upwind` | Used for the convection of momentum and the turbulence fields. Written as `bounded Gauss upwind` (steady-state form). A leading `bounded` you type is not doubled. |
| **Gradient scheme** | `Gauss linear` | The default gradient scheme. |
| **Laplacian scheme** | `Gauss linear corrected` | The default Laplacian scheme. |

: Step 3: Numerics. {#tbl:22-9-step-3-numerics}

The button **Reset to defaults** restores the three schemes and the turbulence model to their defaults.

| Message | Cause |
|---|---|
| `<name> is required. Enter a scheme such as '<example>'.` | Empty. |
| `<name> contains characters OpenFOAM cannot read. Use letters, digits, spaces, and . _ - ( ) , only, e.g. '<example>'.` | Disallowed characters such as `;`, braces or quotes. |

: Step 3: Numerics. {#tbl:22-10-step-3-numerics}

::: note
`Gauss upwind` is robust but first-order accurate. For production accuracy consider a second-order convection scheme such as `Gauss linearUpwind grad(U)`. StokesFOAM accepts any text with the allowed characters and does not check that OpenFOAM knows the scheme; a mistake appears as a solver error in the run log.
:::

## Step 4: Review

![Step 4, Review, with the Solve button.](img/screens/s03-case-setup-step4-dark.png){#fig:s03-step4 width=90%}

*Source: StokesFOAM 0.1.0, dark theme. Values shown depend on the project and the OpenFOAM installation used.*

The Review step lists, for checking:

- one line per patch (`<patch> — <role>`, or `not assigned`),
- the four flow inputs with their units,
- the turbulence model,
- either `Force and moment monitoring: off`, or the monitoring lines (moment centre, density, reference length and area, freestream speed, drag, lift, pitch axis).

If any field in any step is invalid, the text `Solve is unavailable until every step is valid. Go Back and fix:` is shown with every error, and **Solve** is greyed out. Otherwise **Solve** is active.

### Procedure: write the case

1. Click **Solve**.

**Expected result.** The screen is replaced by `Case written — no manual dictionary edit required.` The **Run & Monitor** tab becomes available.

## What Solve writes

Solve writes into the case folder (Chapter 26). The same case runs under both OpenFOAM releases, because the case carries both sets of files and each release ignores the other's.

| File | Content |
|---|---|
| `system/controlDict` | Written by the meshing step: `endTime 1000`, `deltaT 1`, `writeInterval 1`, `stopAt endTime`. Solve adds the solver entry and the function objects. |
| `system/fvSchemes` | Steady state; your gradient, divergence and Laplacian schemes. |
| `system/fvSolution` | `GAMG` for `p` (tolerance 1e-6, relTol 0.1); `smoothSolver` for the other fields; both `SIMPLE` (v2406) and `PIMPLE` (OpenFOAM 11) blocks with `residualControl` of `p 1e-4`, `U 1e-5`, and `k` and `epsilon` or `omega` 1e-5; relaxation factors 0.3 for `p`, 0.7 for the equations. |
| `0/U`, `0/p`, `0/k`, `0/epsilon` or `0/omega`, `0/nut` | Initial and boundary conditions from the roles and inputs. |
| `constant/transportProperties` and `constant/physicalProperties` | `nu` (v2406 and OpenFOAM 11 respectively). |
| `constant/turbulenceProperties` and `constant/momentumTransport` | The RAS model. |
| function objects in `controlDict` | `forces` and `forceCoeffs`, when monitoring is on. |

: What Solve writes. {#tbl:22-11-what-solve-writes}

## After Solve

Once the case is written, the Case Setup screen shows only the confirmation line. There are no edit buttons on it. To change a value after Solve:

- Press Ctrl+Z. Undo steps back through the project's recorded steps, and the Solve step is one of them. When you land on a state before Solve, the wizard is open again. Undo is refused while a run or the mesher is using the files (Chapter 4).
- Or re-mesh on the Mesh screen. That also resets Solve and reopens the wizard with your values in place.

::: note
The History & Trust screen can also change Case Setup values, by suppressing a recorded edit (Chapter 25). It rewrites the case files from the rebuilt values.
:::

## History: every edit is recorded

Every completed edit to a Case Setup field is recorded in the change history as a field edit: the field name, the old value and the new value, with a UTC timestamp. The field names are `Patch role (<patch>)`, `Inlet velocity (m/s)`, `Turbulence intensity (%)`, `Turbulence length scale (m)`, `Kinematic viscosity (m^2/s)`, `Moment centre X` (and Y, Z), `Freestream density (kg/m^3)`, `Reference length`, `Reference area`, `Drag direction`, `Lift direction`, `Monitor forces and moments`, `Turbulence model`, `Divergence scheme`, `Gradient scheme` and `Laplacian scheme`. An edit is recorded when you finish editing a field (leave it, click **Next**/**Back**, or press **Solve**), not on every keystroke. Chapter 25 shows how to read and suppress these entries.

## Tips

- Assign the roles first, then go on. The force-monitoring check needs a Wall patch.
- Keep the project unit in mind. Moment centre, reference length and reference area are in the project unit; the flow values are in SI.
- For a first run, leave the schemes and turbulence model alone.
- Enter the freestream density yourself even for air. The program has no default for it.

## Common mistakes

- Giving **Wall** to the `domain` patch (refused) or **Freestream** to the body (the flow would pass through it).
- A reference area in m^2 when the project is in mm. Use mm^2: a 1 m^2 area is `1000000` mm^2.
- A lift direction that is not perpendicular to drag.
- Assuming the flow can be turned. The inflow is along +X, and the drag direction you enter only affects the force coefficients.
- Expecting to edit the wizard after **Solve** without undoing.

## Reference: all fields

| Step | Field | Default | Range |
|---|---|---|---|
| Family | Solver family | none | `Steady incompressible RANS (simpleFoam)` |
| 1 | Role (per patch) | unassigned | Inlet, Outlet, Wall, Freestream |
| 2 | Inlet velocity (m/s) | none | greater than 0 |
| 2 | Turbulence intensity (%) | none | greater than 0, at most 100 |
| 2 | Turbulence length scale (m) | 0.07 × chord | greater than 0 |
| 2 | Kinematic viscosity (m^2/s) | 1.5e-5 | greater than 0 |
| 2 | Monitor forces and moments | off | on or off |
| 2 | Moment centre X, Y, Z | none | any number |
| 2 | Freestream density (kg/m^3) | none | greater than 0 |
| 2 | Reference length | none | greater than 0 |
| 2 | Reference area | none | greater than 0 |
| 2 | Drag direction | none | three numbers, not zero |
| 2 | Lift direction | none | three numbers, not zero, perpendicular to drag |
| 2 | Turbulence model | kEpsilon | kEpsilon, kOmegaSST |
| 3 | Divergence scheme | Gauss upwind | allowed characters only |
| 3 | Gradient scheme | Gauss linear | allowed characters only |
| 3 | Laplacian scheme | Gauss linear corrected | allowed characters only |

: Reference: all fields. {#tbl:22-12-reference-all-fields}
