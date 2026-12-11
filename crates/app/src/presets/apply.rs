//! What a preset does to a screen: the fields it would change (the diff shown before applying),
//! applying it through the screen's own state, and capturing the screen's values as a preset.
//!
//! Mesh and Case Setup presets change `ProjectState` fields within the frame, so the app's
//! generic edit detection makes the change one undo step and records it in the change history
//! (Case Setup's own history via `commit_edits`). Run presets fill the convergence rule and
//! apply it through the Run screen's own Apply.

use super::model::{InletValues, MeshValues, NumericsValues, PresetKind, PresetValues, RunValues};
use crate::screens::mesh_resolution::{display_patch, format_length};
use case_writer::wizard_state::WizardState;
use meshing::resolution_defaults::GeometryDefaults;
use run_control::force_coeffs::MonitoredQuantity;

/// One field a preset sets: its label (with unit) and its value as shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldValue {
    pub field: String,
    pub value: String,
}

/// One row of "Show what this changes".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldChange {
    pub field: String,
    pub current: String,
    pub preset: String,
}

/// A screen a preset applies to.
pub trait PresetTarget {
    fn kind(&self) -> PresetKind;
    /// Why presets cannot be used here yet (no geometry, …), if so.
    fn unavailable(&self) -> Option<String> {
        None
    }
    /// The fields `values` sets, as they stand now.
    fn current(&self, values: &PresetValues) -> Vec<FieldValue>;
    /// The same fields as they would be after applying `values`.
    fn after(&self, values: &PresetValues) -> Result<Vec<FieldValue>, String>;
    fn apply(&mut self, values: &PresetValues) -> Result<(), String>;
    /// The screen's values as a preset of this kind.
    fn capture(&self) -> Result<PresetValues, String>;
}

/// Exactly the fields that change, current → preset.
pub fn diff(target: &dyn PresetTarget, values: &PresetValues) -> Result<Vec<FieldChange>, String> {
    let before = target.current(values);
    let after = target.after(values)?;
    let mut changes = Vec::new();
    for new in after {
        let old = before
            .iter()
            .find(|f| f.field == new.field)
            .map(|f| f.value.clone())
            .unwrap_or_else(|| "—".to_string());
        if old != new.value {
            changes.push(FieldChange {
                field: new.field,
                current: old,
                preset: new.value,
            });
        }
    }
    Ok(changes)
}

/// Whether the screen's values already equal the preset's.
pub fn matches(target: &dyn PresetTarget, values: &PresetValues) -> bool {
    diff(target, values).is_ok_and(|d| d.is_empty())
}

fn fv(field: impl Into<String>, value: impl Into<String>) -> FieldValue {
    FieldValue {
        field: field.into(),
        value: value.into(),
    }
}

/// A number as typed text compares by value: "5.0" and "5" are the same intensity.
fn number_text(text: &str) -> String {
    match text.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => format!("{v}"),
        _ => text.trim().to_string(),
    }
}

/// Rounds to 4 significant digits (a base cell size from a factor is not shown as
/// 0.18449999999999997).
fn round_sig(v: f64) -> f64 {
    format!("{v:.3e}").parse().unwrap_or(v)
}

fn wrong_kind(expected: PresetKind) -> String {
    format!("this is not a {} preset", expected.key())
}

// ---- Mesh ----------------------------------------------------------------------------------

/// The Mesh Workspace with the geometry-derived defaults its presets scale.
pub struct MeshTarget<'a> {
    pub mesh: &'a mut crate::screens::mesh_workspace::MeshWorkspace,
    /// The defaults of the surface on screen (`MeshWorkspace::geometry_defaults`, read once per
    /// surface revision); `None` with no geometry. The picker diffs every chip against the
    /// screen every frame, so nothing here reads the triangles.
    pub defaults: Option<std::sync::Arc<GeometryDefaults>>,
    /// The project's length unit label, for the diff.
    pub unit: String,
}

impl MeshTarget<'_> {
    fn defaults(&self) -> Result<&GeometryDefaults, String> {
        self.defaults
            .as_deref()
            .ok_or_else(|| "a geometry (Geometry Workspace)".to_string())
    }

    fn settings_after(&self, v: &MeshValues) -> Result<meshing::case_writer::MeshSettings, String> {
        let defaults = self.defaults()?;
        let mut new = self.mesh.settings_for_save();
        let derived_base = defaults.base_cell_size();
        let base = match v.base_cell_size_factor {
            Some(f) => {
                new.base_cell_size = Some(round_sig(f * derived_base));
                new.base_cell_size_derived = f == 1.0;
                round_sig(f * derived_base)
            }
            None => new.base_cell_size.unwrap_or(derived_base),
        };
        if v.level_offset_min.is_some() || v.level_offset_max.is_some() {
            let max = meshing::case_writer::MAX_SURFACE_LEVEL as i32;
            let derived = defaults.surface_levels(base);
            let (lo, hi) = (
                v.level_offset_min.unwrap_or(0),
                v.level_offset_max.unwrap_or(0),
            );
            let still_default = lo == 0 && hi == 0 && new.base_cell_size_derived;
            new.surface_levels = derived
                .into_iter()
                .map(|mut levels| {
                    let min = (levels.min as i32 + lo).clamp(0, max) as u32;
                    let max_level = (levels.max as i32 + hi).clamp(0, max) as u32;
                    levels.min = min;
                    levels.max = max_level.max(min);
                    levels.derived = still_default;
                    levels
                })
                .collect();
        }
        let layers = &mut new.layers;
        if let Some(n) = v.layers {
            layers.n_surface_layers = n;
        }
        if let Some(r) = v.expansion_ratio {
            layers.expansion_ratio = r;
        }
        if let Some(t) = v.final_layer_thickness {
            layers.final_layer_thickness = t;
        }
        if let Some(t) = v.min_thickness {
            layers.min_thickness = t;
        }
        new.validate_stored()?;
        Ok(new)
    }

    fn fields_of(
        &self,
        settings: &meshing::case_writer::MeshSettings,
        v: &MeshValues,
    ) -> Vec<FieldValue> {
        let unit = &self.unit;
        let mut out = Vec::new();
        if v.base_cell_size_factor.is_some() {
            let value = settings
                .base_cell_size
                .map(|b| format!("{} {unit}", format_length(b)))
                .unwrap_or_else(|| "—".into());
            out.push(fv("Base cell size", value));
        }
        if v.level_offset_min.is_some() || v.level_offset_max.is_some() {
            for levels in &settings.surface_levels {
                out.push(fv(
                    format!("Surface levels, {} (Min–Max)", display_patch(&levels.patch)),
                    format!("{}–{}", levels.min, levels.max),
                ));
            }
        }
        let l = settings.layers;
        if v.layers.is_some() {
            out.push(fv("Layers per wall patch", l.n_surface_layers.to_string()));
        }
        if v.expansion_ratio.is_some() {
            out.push(fv("Expansion ratio", format!("{}", l.expansion_ratio)));
        }
        if v.final_layer_thickness.is_some() {
            out.push(fv(
                "Final layer thickness (× cell)",
                format!("{}", l.final_layer_thickness),
            ));
        }
        if v.min_thickness.is_some() {
            out.push(fv(
                "Minimum thickness (× cell)",
                format!("{}", l.min_thickness),
            ));
        }
        out
    }
}

impl PresetTarget for MeshTarget<'_> {
    fn kind(&self) -> PresetKind {
        PresetKind::Mesh
    }

    fn unavailable(&self) -> Option<String> {
        self.defaults
            .is_none()
            .then(|| "a geometry (Geometry Workspace)".to_string())
    }

    fn current(&self, values: &PresetValues) -> Vec<FieldValue> {
        match values {
            PresetValues::Mesh(v) => self.fields_of(&self.mesh.settings_for_save(), v),
            _ => Vec::new(),
        }
    }

    fn after(&self, values: &PresetValues) -> Result<Vec<FieldValue>, String> {
        let PresetValues::Mesh(v) = values else {
            return Err(wrong_kind(PresetKind::Mesh));
        };
        Ok(self.fields_of(&self.settings_after(v)?, v))
    }

    fn apply(&mut self, values: &PresetValues) -> Result<(), String> {
        let PresetValues::Mesh(v) = values else {
            return Err(wrong_kind(PresetKind::Mesh));
        };
        let new = self.settings_after(v)?;
        self.mesh.restore_settings(&new);
        Ok(())
    }

    fn capture(&self) -> Result<PresetValues, String> {
        let defaults = self.defaults()?;
        let settings = self.mesh.settings_for_save();
        let derived_base = defaults.base_cell_size();
        let base = settings.base_cell_size.unwrap_or(derived_base);
        let derived = defaults.surface_levels(base);
        // The offset of the first region the screen lists (every region of a preset-made mesh
        // shares it).
        let offsets = settings.surface_levels.iter().find_map(|l| {
            derived
                .iter()
                .find(|d| d.patch == l.patch)
                .map(|d| (l.min as i32 - d.min as i32, l.max as i32 - d.max as i32))
        });
        let l = settings.layers;
        Ok(PresetValues::Mesh(MeshValues {
            base_cell_size_factor: Some(round_sig(base / derived_base)),
            level_offset_min: offsets.map(|o| o.0),
            level_offset_max: offsets.map(|o| o.1.max(o.0)),
            layers: Some(l.n_surface_layers),
            expansion_ratio: Some(l.expansion_ratio),
            final_layer_thickness: Some(l.final_layer_thickness),
            min_thickness: Some(l.min_thickness),
        }))
    }
}

// ---- Case Setup (numerics, inflow turbulence) ----------------------------------------------

/// The Case Setup wizard's values, for a numerics or an inlet preset.
pub struct WizardTarget<'a> {
    pub wizard: &'a mut WizardState,
    pub kind: PresetKind,
}

const DIV: &str = "Divergence scheme";
const GRAD: &str = "Gradient scheme";
const LAPLACIAN: &str = "Laplacian scheme";
const INTENSITY: &str = "Turbulence intensity (%)";

impl WizardTarget<'_> {
    fn fields_of(wizard: &WizardState, values: &PresetValues) -> Vec<FieldValue> {
        let mut out = Vec::new();
        match values {
            PresetValues::Numerics(n) => {
                if n.div_scheme.is_some() {
                    out.push(fv(DIV, wizard.schemes.div_scheme.trim()));
                }
                if n.grad_scheme.is_some() {
                    out.push(fv(GRAD, wizard.schemes.grad_scheme.trim()));
                }
                if n.laplacian_scheme.is_some() {
                    out.push(fv(LAPLACIAN, wizard.schemes.laplacian_scheme.trim()));
                }
            }
            PresetValues::Inlet(i) if i.turbulence_intensity_percent.is_some() => {
                out.push(fv(
                    INTENSITY,
                    number_text(&wizard.turbulence_intensity_text),
                ));
            }
            _ => {}
        }
        out
    }

    fn applied(&self, values: &PresetValues) -> Result<WizardState, String> {
        let mut w = self.wizard.clone();
        match (self.kind, values) {
            (PresetKind::Numerics, PresetValues::Numerics(n)) => {
                if let Some(s) = &n.div_scheme {
                    w.schemes.div_scheme = s.clone();
                }
                if let Some(s) = &n.grad_scheme {
                    w.schemes.grad_scheme = s.clone();
                }
                if let Some(s) = &n.laplacian_scheme {
                    w.schemes.laplacian_scheme = s.clone();
                }
            }
            (PresetKind::Inlet, PresetValues::Inlet(i)) => {
                if let Some(v) = i.turbulence_intensity_percent {
                    w.turbulence_intensity_text = format!("{v}");
                }
            }
            _ => return Err(wrong_kind(self.kind)),
        }
        Ok(w)
    }
}

impl PresetTarget for WizardTarget<'_> {
    fn kind(&self) -> PresetKind {
        self.kind
    }

    fn current(&self, values: &PresetValues) -> Vec<FieldValue> {
        Self::fields_of(self.wizard, values)
    }

    fn after(&self, values: &PresetValues) -> Result<Vec<FieldValue>, String> {
        Ok(Self::fields_of(&self.applied(values)?, values))
    }

    fn apply(&mut self, values: &PresetValues) -> Result<(), String> {
        *self.wizard = self.applied(values)?;
        Ok(())
    }

    fn capture(&self) -> Result<PresetValues, String> {
        match self.kind {
            PresetKind::Numerics => Ok(PresetValues::Numerics(NumericsValues {
                div_scheme: Some(self.wizard.schemes.div_scheme.trim().to_string()),
                grad_scheme: Some(self.wizard.schemes.grad_scheme.trim().to_string()),
                laplacian_scheme: Some(self.wizard.schemes.laplacian_scheme.trim().to_string()),
            })),
            PresetKind::Inlet => {
                let v = self
                    .wizard
                    .turbulence_intensity_text
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| "a turbulence intensity (a number in %)".to_string())?;
                Ok(PresetValues::Inlet(InletValues {
                    turbulence_intensity_percent: Some(v),
                }))
            }
            other => Err(wrong_kind(other)),
        }
    }
}

// ---- Run & Monitor ---------------------------------------------------------------------------

/// `Cd`/`Cl`/`Cm` as the Run screen names them.
pub fn quantity_from_label(label: &str) -> Option<MonitoredQuantity> {
    [
        MonitoredQuantity::Cd,
        MonitoredQuantity::Cl,
        MonitoredQuantity::Cm,
    ]
    .into_iter()
    .find(|q| q.label().eq_ignore_ascii_case(label.trim()))
}

/// The Run screen's convergence rule.
pub struct RunTarget<'a> {
    pub run: &'a mut crate::screens::run_monitoring::RunMonitoring,
}

const STOP_ON: &str = "Stop on monitored quantity";
const QUANTITY: &str = "Quantity";
const TOLERANCE: &str = "Tolerance (%)";
const WINDOW: &str = "Window (iterations)";

type RunFields = (bool, MonitoredQuantity, String, String);

impl RunTarget<'_> {
    fn fields_of(state: &RunFields, v: &RunValues) -> Vec<FieldValue> {
        let (enabled, quantity, tolerance, window) = state;
        let mut out = vec![fv(STOP_ON, if *enabled { "on" } else { "off" })];
        if v.quantity.is_some() {
            out.push(fv(QUANTITY, quantity.label()));
        }
        if v.tolerance_percent.is_some() {
            out.push(fv(TOLERANCE, number_text(tolerance)));
        }
        if v.window.is_some() {
            out.push(fv(WINDOW, number_text(window)));
        }
        out
    }

    fn state(&self) -> RunFields {
        (
            self.run.convergence_enabled,
            self.run.convergence_quantity,
            self.run.convergence_tolerance_percent.clone(),
            self.run.convergence_window.clone(),
        )
    }

    fn applied(&self, v: &RunValues) -> Result<RunFields, String> {
        let (_, mut quantity, mut tolerance, mut window) = self.state();
        if let Some(q) = &v.quantity {
            quantity = quantity_from_label(q).ok_or_else(|| format!("quantity '{q}'"))?;
        }
        if let Some(t) = v.tolerance_percent {
            tolerance = format!("{t}");
        }
        if let Some(w) = v.window {
            window = w.to_string();
        }
        Ok((true, quantity, tolerance, window))
    }
}

impl PresetTarget for RunTarget<'_> {
    fn kind(&self) -> PresetKind {
        PresetKind::Run
    }

    fn current(&self, values: &PresetValues) -> Vec<FieldValue> {
        match values {
            PresetValues::Run(v) => Self::fields_of(&self.state(), v),
            _ => Vec::new(),
        }
    }

    fn after(&self, values: &PresetValues) -> Result<Vec<FieldValue>, String> {
        let PresetValues::Run(v) = values else {
            return Err(wrong_kind(PresetKind::Run));
        };
        Ok(Self::fields_of(&self.applied(v)?, v))
    }

    fn apply(&mut self, values: &PresetValues) -> Result<(), String> {
        let PresetValues::Run(v) = values else {
            return Err(wrong_kind(PresetKind::Run));
        };
        let (enabled, quantity, tolerance, window) = self.applied(v)?;
        self.run.convergence_enabled = enabled;
        self.run.convergence_quantity = quantity;
        self.run.convergence_tolerance_percent = tolerance;
        self.run.convergence_window = window;
        // The screen's own Apply: validates, stores the rule, and shows any error by its field.
        self.run.submit_convergence_criterion();
        Ok(())
    }

    fn capture(&self) -> Result<PresetValues, String> {
        let tolerance = self
            .run
            .convergence_tolerance_percent
            .trim()
            .parse::<f64>()
            .map_err(|_| "a valid tolerance (a number in %)".to_string())?;
        let window = self
            .run
            .convergence_window
            .trim()
            .parse::<u32>()
            .map_err(|_| "a valid window (a whole number of iterations)".to_string())?;
        Ok(PresetValues::Run(RunValues {
            quantity: Some(self.run.convergence_quantity.label().to_string()),
            tolerance_percent: Some(tolerance),
            window: Some(window),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{PresetKind, PresetLibrary};

    fn preset(kind: PresetKind, name: &str) -> PresetValues {
        PresetLibrary::builtin_only()
            .find(kind, name)
            .unwrap_or_else(|| panic!("{name}"))
            .preset
            .values
            .clone()
    }

    fn rows(changes: &[FieldChange]) -> Vec<(&str, &str, &str)> {
        changes
            .iter()
            .map(|c| (c.field.as_str(), c.current.as_str(), c.preset.as_str()))
            .collect()
    }

    /// The diff lists exactly the fields that change, current → preset; a preset already
    /// matching shows none.
    #[test]
    fn test_numerics_diff_lists_exactly_the_changed_fields() {
        let mut wizard = WizardState::default();
        let target = WizardTarget {
            wizard: &mut wizard,
            kind: PresetKind::Numerics,
        };
        // Defaults: Gauss upwind / Gauss linear / Gauss linear corrected.
        let accurate = diff(&target, &preset(PresetKind::Numerics, "Accurate")).unwrap();
        assert_eq!(
            rows(&accurate),
            [(DIV, "Gauss upwind", "Gauss linearUpwind grad(U)")]
        );
        let robust = diff(&target, &preset(PresetKind::Numerics, "Robust start")).unwrap();
        assert_eq!(
            rows(&robust),
            [
                (GRAD, "Gauss linear", "cellLimited Gauss linear 1"),
                (
                    LAPLACIAN,
                    "Gauss linear corrected",
                    "Gauss linear limited corrected 0.33"
                ),
            ]
        );
    }

    #[test]
    fn test_inlet_and_run_diffs_compare_by_value() {
        let mut wizard = WizardState {
            turbulence_intensity_text: "5.0".into(),
            ..WizardState::default()
        };
        let mut target = WizardTarget {
            wizard: &mut wizard,
            kind: PresetKind::Inlet,
        };
        assert!(matches(&target, &preset(PresetKind::Inlet, "Medium (5%)")));
        let high = preset(PresetKind::Inlet, "High (10%)");
        assert_eq!(
            rows(&diff(&target, &high).unwrap()),
            [(INTENSITY, "5", "10")]
        );
        target.apply(&high).unwrap();
        assert!(matches(&target, &high));
        assert_eq!(target.capture().unwrap(), high);

        let mut run = crate::screens::run_monitoring::RunMonitoring::default();
        let mut target = RunTarget { run: &mut run };
        let tight = preset(PresetKind::Run, "Tight convergence");
        let changed: Vec<String> = diff(&target, &tight)
            .unwrap()
            .into_iter()
            .map(|c| c.field)
            .collect();
        assert!(changed.contains(&TOLERANCE.to_string()), "{changed:?}");
        assert!(changed.contains(&WINDOW.to_string()), "{changed:?}");
        target.apply(&tight).unwrap();
        assert!(matches(&target, &tight));
        assert!(
            target.run.convergence_criterion.is_some(),
            "the rule is applied"
        );
    }

    /// Mesh presets scale the geometry-derived defaults; applying one leaves the screen
    /// matching it, and Medium is the defaults themselves.
    #[test]
    fn test_mesh_preset_diff_and_apply() {
        let (geometry, patches, _) = crate::screens::mesh_resolution::tests::wing_box();
        let mut mesh = crate::screens::mesh_workspace::MeshWorkspace::default();
        mesh.restore_settings(&meshing::resolution_defaults::default_settings(
            &geometry, &patches,
        ));
        let mut target = MeshTarget {
            mesh: &mut mesh,
            defaults: Some(std::sync::Arc::new(GeometryDefaults::of(
                &geometry, &patches,
            ))),
            unit: "m".into(),
        };
        assert!(matches(&target, &preset(PresetKind::Mesh, "Medium")));
        let fine = preset(PresetKind::Mesh, "Fine");
        let changes = diff(&target, &fine).unwrap();
        let fields: Vec<&str> = changes.iter().map(|c| c.field.as_str()).collect();
        assert_eq!(fields[0], "Base cell size");
        assert!(
            fields[1..].iter().all(|f| f.starts_with("Surface levels")),
            "{fields:?}"
        );
        assert!(
            !fields.contains(&"Layers per wall patch"),
            "3 layers is unchanged"
        );
        target.apply(&fine).unwrap();
        assert!(matches(&target, &fine));
        assert!(!matches(&target, &preset(PresetKind::Mesh, "Medium")));

        let none = MeshTarget {
            mesh: &mut crate::screens::mesh_workspace::MeshWorkspace::default(),
            defaults: None,
            unit: "m".into(),
        };
        assert!(none.unavailable().is_some());
        assert!(diff(&none, &fine).is_err());
    }
}
