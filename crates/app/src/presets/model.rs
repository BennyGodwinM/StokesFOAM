//! A preset: a named set of values for one group of fields, stored as TOML. Built-in presets
//! are resource files (`crates/app/resources/presets/*.toml`, read-only); the user's own live in
//! the user config folder. Every preset is validated on load against the ranges the fields
//! themselves enforce, and a bad one is a named error, never a crash.
//!
//! A value left out of a preset leaves that field as it is, so a preset can change one thing.

use serde::{Deserialize, Serialize};

/// Which fields a preset sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PresetKind {
    /// Mesh resolution and boundary layers (Mesh Workspace).
    Mesh,
    /// Discretisation schemes (Case Setup, Numerics step).
    Numerics,
    /// Inflow turbulence (Case Setup, Boundary Conditions step).
    Inlet,
    /// The monitored-quantity convergence rule (Run & Monitor).
    Run,
}

impl PresetKind {
    pub const ALL: [PresetKind; 4] = [
        PresetKind::Mesh,
        PresetKind::Numerics,
        PresetKind::Inlet,
        PresetKind::Run,
    ];

    pub fn key(self) -> &'static str {
        match self {
            PresetKind::Mesh => "mesh",
            PresetKind::Numerics => "numerics",
            PresetKind::Inlet => "inlet",
            PresetKind::Run => "run",
        }
    }
}

/// Mesh resolution relative to the geometry-derived defaults (Mesh Workspace), and the layers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshValues {
    /// Base cell size as a multiple of the geometry-derived default (largest extent ÷ 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_cell_size_factor: Option<f64>,
    /// Added to every surface region's derived Min / Max level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_offset_min: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_offset_max: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expansion_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_layer_thickness: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_thickness: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumericsValues {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub div_scheme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grad_scheme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub laplacian_scheme: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InletValues {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turbulence_intensity_percent: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunValues {
    /// `Cd`, `Cl` or `Cm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<u32>,
}

/// The values of one preset, by kind.
#[derive(Clone, Debug, PartialEq)]
pub enum PresetValues {
    Mesh(MeshValues),
    Numerics(NumericsValues),
    Inlet(InletValues),
    Run(RunValues),
}

impl PresetValues {
    pub fn kind(&self) -> PresetKind {
        match self {
            PresetValues::Mesh(_) => PresetKind::Mesh,
            PresetValues::Numerics(_) => PresetKind::Numerics,
            PresetValues::Inlet(_) => PresetKind::Inlet,
            PresetValues::Run(_) => PresetKind::Run,
        }
    }
}

/// A validated preset.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub description: String,
    pub values: PresetValues,
}

impl Preset {
    pub fn kind(&self) -> PresetKind {
        self.values.kind()
    }
}

/// The TOML form: `name`, `kind`, `description`, and the one table named after the kind.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PresetFile {
    name: String,
    kind: Option<PresetKind>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mesh: Option<MeshValues>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    numerics: Option<NumericsValues>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inlet: Option<InletValues>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run: Option<RunValues>,
}

/// A preset that could not be read: which one (file or name) and what is wrong, with the fix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetError {
    pub source: String,
    pub problem: String,
}

impl std::fmt::Display for PresetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Preset '{}' was not loaded: {}. Fix the value in the file, or delete the file.",
            self.source, self.problem
        )
    }
}

/// The longest preset name accepted.
pub const MAX_NAME_CHARS: usize = 40;

/// Why `name` cannot name a preset, if it cannot.
pub fn name_problem(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Some("The preset name is empty. Enter a name.".to_string());
    }
    if trimmed.chars().count() > MAX_NAME_CHARS {
        return Some(format!(
            "The preset name is longer than {MAX_NAME_CHARS} characters. Enter a shorter name."
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Some(
            "The preset name has a control character. Use letters, digits and spaces.".into(),
        );
    }
    if trimmed.eq_ignore_ascii_case(super::CUSTOM_NAME) {
        return Some(format!(
            "'{}' is reserved for values that match no preset. Choose another name.",
            super::CUSTOM_NAME
        ));
    }
    None
}

fn in_range(name: &str, v: f64, lo: f64, hi: f64, lo_inclusive: bool) -> Result<(), String> {
    let lo_ok = if lo_inclusive { v >= lo } else { v > lo };
    if v.is_finite() && lo_ok && v <= hi {
        Ok(())
    } else {
        let low = if lo_inclusive { "from" } else { "above" };
        Err(format!(
            "{name} is {v}; it must be {low} {lo} and at most {hi}"
        ))
    }
}

/// The ranges the fields themselves enforce (meshing::case_writer::LayerSettings::validate,
/// MAX_SURFACE_LEVEL, case_writer::wizard_state's scheme and intensity rules, the Run screen's
/// convergence rule).
pub fn validate(values: &PresetValues) -> Result<(), String> {
    use meshing::case_writer::{MAX_EXPANSION_RATIO, MAX_SURFACE_LAYERS, MAX_SURFACE_LEVEL};
    match values {
        PresetValues::Mesh(m) => {
            if m == &MeshValues::default() {
                return Err("the [mesh] table sets no value".into());
            }
            if let Some(f) = m.base_cell_size_factor {
                in_range("base_cell_size_factor", f, 0.0, 100.0, false)?;
            }
            let max_offset = MAX_SURFACE_LEVEL as i32;
            for (name, offset) in [
                ("level_offset_min", m.level_offset_min),
                ("level_offset_max", m.level_offset_max),
            ] {
                if let Some(o) = offset {
                    if !(-max_offset..=max_offset).contains(&o) {
                        return Err(format!(
                            "{name} is {o}; it must be from -{max_offset} to {max_offset}"
                        ));
                    }
                }
            }
            if let (Some(lo), Some(hi)) = (m.level_offset_min, m.level_offset_max) {
                if lo > hi {
                    return Err(format!(
                        "level_offset_min ({lo}) is above level_offset_max ({hi}), which would put \
                         Min above Max"
                    ));
                }
            }
            if let Some(n) = m.layers {
                if !(1..=MAX_SURFACE_LAYERS).contains(&n) {
                    return Err(format!(
                        "layers is {n}; it must be from 1 to {MAX_SURFACE_LAYERS}"
                    ));
                }
            }
            if let Some(r) = m.expansion_ratio {
                in_range("expansion_ratio", r, 1.0, MAX_EXPANSION_RATIO, true)?;
            }
            if let Some(t) = m.final_layer_thickness {
                in_range("final_layer_thickness", t, 0.0, 1.0, false)?;
            }
            if let Some(t) = m.min_thickness {
                let upper = m.final_layer_thickness.unwrap_or(1.0);
                in_range("min_thickness", t, 0.0, upper, false)?;
            }
        }
        PresetValues::Numerics(n) => {
            if n == &NumericsValues::default() {
                return Err("the [numerics] table sets no value".into());
            }
            // The wizard's own rule, on a probe state holding these schemes.
            let mut probe = case_writer::wizard_state::WizardState::default();
            if let Some(s) = &n.div_scheme {
                probe.schemes.div_scheme = s.clone();
            }
            if let Some(s) = &n.grad_scheme {
                probe.schemes.grad_scheme = s.clone();
            }
            if let Some(s) = &n.laplacian_scheme {
                probe.schemes.laplacian_scheme = s.clone();
            }
            if let Some(e) = probe.numerics_errors().into_iter().next() {
                return Err(e.message.trim_end_matches('.').to_string());
            }
        }
        PresetValues::Inlet(i) => {
            let Some(v) = i.turbulence_intensity_percent else {
                return Err("the [inlet] table sets no value".into());
            };
            in_range("turbulence_intensity_percent", v, 0.0, 100.0, false)?;
        }
        PresetValues::Run(r) => {
            if r == &RunValues::default() {
                return Err("the [run] table sets no value".into());
            }
            if let Some(q) = &r.quantity {
                if super::apply::quantity_from_label(q).is_none() {
                    return Err(format!("quantity is '{q}'; it must be Cd, Cl or Cm"));
                }
            }
            if let Some(t) = r.tolerance_percent {
                in_range("tolerance_percent", t, 0.0, 100.0, false)?;
            }
            if r.window == Some(0) {
                return Err("window is 0; it must be a whole number above 0".into());
            }
        }
    }
    Ok(())
}

/// Reads and validates one preset from TOML `text`. `source` names it in the error.
pub fn parse(text: &str, source: &str) -> Result<Preset, PresetError> {
    let err = |problem: String| PresetError {
        source: source.to_string(),
        problem,
    };
    let file: PresetFile = toml::from_str(text)
        .map_err(|e| err(e.message().trim().trim_end_matches('.').to_string()))?;
    if let Some(problem) = name_problem(&file.name) {
        return Err(err(problem.trim_end_matches('.').to_string()));
    }
    let Some(kind) = file.kind else {
        return Err(err(
            "it has no kind (mesh, numerics, inlet or run)".to_string()
        ));
    };
    let tables = [
        file.mesh.is_some(),
        file.numerics.is_some(),
        file.inlet.is_some(),
        file.run.is_some(),
    ];
    if tables.iter().filter(|t| **t).count() != 1 {
        return Err(err(format!(
            "it must have exactly one value table, [{}]",
            kind.key()
        )));
    }
    let values = match kind {
        PresetKind::Mesh => file.mesh.map(PresetValues::Mesh),
        PresetKind::Numerics => file.numerics.map(PresetValues::Numerics),
        PresetKind::Inlet => file.inlet.map(PresetValues::Inlet),
        PresetKind::Run => file.run.map(PresetValues::Run),
    }
    .ok_or_else(|| {
        err(format!(
            "its kind is {} but it has no [{}] table",
            kind.key(),
            kind.key()
        ))
    })?;
    validate(&values).map_err(err)?;
    Ok(Preset {
        name: file.name.trim().to_string(),
        description: file.description,
        values,
    })
}

/// The TOML text of `preset` (what Save, Duplicate and Export write).
pub fn to_toml(preset: &Preset) -> String {
    let mut file = PresetFile {
        name: preset.name.clone(),
        kind: Some(preset.kind()),
        description: preset.description.clone(),
        ..Default::default()
    };
    match &preset.values {
        PresetValues::Mesh(v) => file.mesh = Some(v.clone()),
        PresetValues::Numerics(v) => file.numerics = Some(v.clone()),
        PresetValues::Inlet(v) => file.inlet = Some(v.clone()),
        PresetValues::Run(v) => file.run = Some(v.clone()),
    }
    let body = toml::to_string_pretty(&file).unwrap_or_default();
    format!("# StokesFOAM preset. Values left out leave that field unchanged.\n{body}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_round_trip_through_toml() {
        let preset = Preset {
            name: "My fine".into(),
            description: "Tinkered".into(),
            values: PresetValues::Mesh(MeshValues {
                base_cell_size_factor: Some(0.8),
                level_offset_min: Some(1),
                level_offset_max: Some(2),
                layers: Some(6),
                expansion_ratio: Some(1.15),
                final_layer_thickness: Some(0.4),
                min_thickness: Some(0.1),
            }),
        };
        let text = to_toml(&preset);
        assert_eq!(parse(&text, "x").unwrap(), preset);
    }

    #[test]
    fn test_out_of_range_values_are_named() {
        let text = "name = 'Bad'\nkind = 'mesh'\n[mesh]\nexpansion_ratio = 4.0\n";
        let e = parse(text, "bad.toml").unwrap_err();
        assert_eq!(e.source, "bad.toml");
        assert!(e.problem.contains("expansion_ratio is 4"), "{}", e.problem);
        assert!(e
            .to_string()
            .starts_with("Preset 'bad.toml' was not loaded: expansion_ratio"));

        let text = "name = 'Bad'\nkind = 'numerics'\n[numerics]\ndiv_scheme = 'Gauss upwind;'\n";
        let e = parse(text, "n.toml").unwrap_err();
        assert!(e.problem.contains("Divergence scheme"), "{}", e.problem);

        let text = "name = 'Bad'\nkind = 'run'\n[run]\nquantity = 'Cx'\n";
        assert!(parse(text, "r")
            .unwrap_err()
            .problem
            .contains("Cd, Cl or Cm"));

        let text = "name = 'Custom'\nkind = 'inlet'\n[inlet]\nturbulence_intensity_percent = 5\n";
        assert!(parse(text, "c").unwrap_err().problem.contains("reserved"));
    }

    #[test]
    fn test_malformed_toml_and_wrong_table_are_named_errors() {
        let e = parse("name = 'x\nkind = ", "broken.toml").unwrap_err();
        assert_eq!(e.source, "broken.toml");
        assert!(!e.problem.is_empty());
        let e = parse("name = 'x'\nkind = 'inlet'\n[mesh]\nlayers = 3\n", "w").unwrap_err();
        assert!(e.problem.contains("no [inlet] table"), "{}", e.problem);
        let e = parse("name = 'x'\nkind = 'inlet'\n[inlet]\nintensity = 3\n", "u").unwrap_err();
        assert!(e.problem.contains("unknown field"), "{}", e.problem);
    }
}
