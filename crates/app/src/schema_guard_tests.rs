//! Issue #118: the guard behind the golden files. The golden files prove that files written by
//! earlier versions still open; this guard makes the next change that would break them fail
//! *here*, naming what changed:
//!
//! * **Fields.** A fully populated current `ProjectState`, run history, change-history entry (and,
//!   in `gui/tests.rs`, `PersistedState`) is serialized and its recursive key tree compared with a
//!   recorded snapshot (`tests/golden/schema/*.keys.txt`). A key added, removed or renamed fails
//!   the test with the key's path.
//! * **Enums.** Every `Serialize` enum reachable from those persisted types is found by scanning
//!   the workspace sources, and must be in the variant manifests; every recorded variant must still
//!   exist (or be kept as a serde alias).
//!
//! Setting `STOKESFOAM_BLESS_SCHEMA=1` rewrites the snapshots (and adds new enums to
//! `enum-variants-current.json`; recorded variants are never removed). Do that only after the
//! change is migrated: a `#[serde(default)]` or alias, and a golden file from the old format.

use super::tests::non_trivial_state;
use super::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn blessing() -> bool {
    std::env::var_os("STOKESFOAM_BLESS_SCHEMA").is_some()
}

const WHAT_TO_DO: &str = "Old project files do not have this key. Make the new field optional \
for them (`#[serde(default)]`, or a migration), keep a renamed one readable (`#[serde(alias)]`), \
add a golden file from the old format under crates/app/tests/golden/ that proves it, then update \
the snapshot with STOKESFOAM_BLESS_SCHEMA=1 cargo test.";

// ---- field guard ------------------------------------------------------------------------------

/// Every key path in `value`: `a.b` for object keys, `a[]` for array elements (so `a[].b` is a key
/// of the elements of `a`).
fn key_paths(value: &Value) -> BTreeSet<String> {
    fn walk(prefix: &str, value: &Value, out: &mut BTreeSet<String>) {
        match value {
            Value::Object(map) => {
                for (key, child) in map {
                    let path = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    out.insert(path.clone());
                    walk(&path, child, out);
                }
            }
            Value::Array(items) => {
                let path = format!("{prefix}[]");
                if !items.is_empty() {
                    out.insert(path.clone());
                }
                for item in items {
                    walk(&path, item, out);
                }
            }
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk("", value, &mut out);
    out
}

/// Compares the key tree of `value` with `tests/golden/schema/<name>.keys.txt`.
pub(crate) fn assert_key_tree(name: &str, value: &Value) {
    let path = golden_dir().join("schema").join(format!("{name}.keys.txt"));
    let current = key_paths(value);
    if blessing() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: String = current.iter().map(|k| format!("{k}\n")).collect();
        std::fs::write(&path, text).unwrap();
        return;
    }
    let recorded: BTreeSet<String> = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("the {name} key snapshot is missing ({e})"))
        .lines()
        .map(str::to_string)
        .collect();
    let added: Vec<_> = current.difference(&recorded).collect();
    let removed: Vec<_> = recorded.difference(&current).collect();
    if added.is_empty() && removed.is_empty() {
        return;
    }
    let mut message = format!("the persisted {name} changed shape.\n");
    for key in &added {
        message += &format!("  ADDED   `{key}`\n");
    }
    for key in &removed {
        message += &format!("  REMOVED `{key}` (removed or renamed)\n");
    }
    message += WHAT_TO_DO;
    panic!("{message}");
}

/// A current `ProjectState` with every `Option` set and every `Vec` filled, so each nested
/// struct (and one value of each nested enum shape) is serialized.
fn populated_project_state() -> ProjectState {
    use meshing::layer_coverage::LayerCoverage;
    use meshing::refinement_zone::{RefinementZone, ZoneShape};
    let mut state = non_trivial_state();
    let mesh = &mut state.mesh;
    let outcome = mesh.last_outcome.as_mut().unwrap();
    outcome.stage_failed = Some(meshing::runner::MeshStage::SnappyHexMesh);
    outcome.failure_cause = Some(meshing::runner::FailureCause::DistributionUnreachable {
        distribution: "Ubuntu".to_string(),
    });
    outcome.layer_coverage = vec![LayerCoverage {
        patch: "wing".to_string(),
        percent: 91.5,
        faces: 120,
        average_layers: 2.7,
        thickness_m: 0.004,
    }];
    let check = &mut outcome.checks[0];
    check.failed_cells = vec![3, 5];
    check.failed_cells_problem = Some("could not read the set".to_string());
    check.overridable_blocked = true;
    check.problem = Some("a problem".to_string());
    check.advisory = Some(true);
    let settings = &mut mesh.mesh_settings;
    settings.base_cell_size_derived = true;
    settings.geometry_box_levels = vec![Some(2), None];
    settings.shells = Some(meshing::refinement_shells::ShellSettings {
        inner_distance: 100.0,
        growth_ratio: 5.0,
        count: 3,
    });
    settings.zones = vec![
        RefinementZone {
            shape: ZoneShape::Box {
                min: [0.0; 3],
                max: [1.0; 3],
            },
            level: 2,
        },
        RefinementZone {
            shape: ZoneShape::Sphere {
                centre: [0.0; 3],
                radius: 1.0,
            },
            level: 3,
        },
        RefinementZone {
            shape: ZoneShape::Cylinder {
                point1: [0.0; 3],
                point2: [0.0, 0.0, 1.0],
                radius: 0.5,
            },
            level: 3,
        },
        RefinementZone {
            shape: ZoneShape::ClosedSurface {
                source: PathBuf::from("zone.stl"),
            },
            level: 4,
        },
    ];
    state
}

fn populated_run_history() -> run_control::history::RunHistory {
    use run_control::history::{RunHistory, RunRecord, RunSource, RunStatusRecord};
    let mut history = RunHistory::default();
    history.push(RunRecord {
        id: "run-1".to_string(),
        started_at: "2026-11-17T09:14:00Z".to_string(),
        status: RunStatusRecord::Converged,
        source: RunSource::Headless("sweep.toml".to_string()),
        log_path: Some(PathBuf::from("case/run-1.log")),
        locked: true,
        case_dir: Some(PathBuf::from("case")),
        final_iteration: Some(420),
    });
    history
}

fn populated_change_entry() -> change_history::ChangeEntry {
    change_history::ChangeEntry {
        timestamp: "2026-11-17T09:00:00Z".to_string(),
        kind: "field_edit".to_string(),
        description: "d".to_string(),
        justification: Some("j".to_string()),
        field: Some("f".to_string()),
        old_value: Some("o".to_string()),
        new_value: Some("n".to_string()),
        patch_created: Some("p".to_string()),
        patch_referenced: Some("q".to_string()),
        suppresses: Some(1),
        resolves: Some(2),
        restores: Some(3),
    }
}

#[test]
fn test_issue_118_project_state_keys_match_the_recorded_snapshot() {
    assert_key_tree(
        "ProjectState",
        &serde_json::to_value(populated_project_state()).unwrap(),
    );
}

#[test]
fn test_issue_118_run_history_keys_match_the_recorded_snapshot() {
    assert_key_tree(
        "RunHistory",
        &serde_json::to_value(populated_run_history()).unwrap(),
    );
}

#[test]
fn test_issue_118_change_entry_keys_match_the_recorded_snapshot() {
    assert_key_tree(
        "ChangeEntry",
        &serde_json::to_value(populated_change_entry()).unwrap(),
    );
}

/// The populated state is really populated: its tree reaches every struct the snapshot is meant
/// to cover (a populated field going back to `None` would silently shrink the guard).
#[test]
fn test_issue_118_the_populated_fixture_reaches_the_nested_structs() {
    let keys = key_paths(&serde_json::to_value(populated_project_state()).unwrap());
    for must in [
        "geometry.wrap_report",
        "geometry.repair_report.loops_fixed",
        "geometry.refinement_boxes[].center",
        "geometry.patches.patches[].face_indices[]",
        "mesh.last_outcome.layer_coverage[].percent",
        "mesh.last_outcome.checks[].failed_cells[]",
        "mesh.last_outcome.failure_cause.DistributionUnreachable.distribution",
        "mesh.mesh_settings.shells.growth_ratio",
        "mesh.mesh_settings.zones[].shape.Box.min",
        "mesh.mesh_settings.zones[].shape.Sphere.radius",
        "mesh.mesh_settings.zones[].shape.Cylinder.point1",
        "mesh.mesh_settings.zones[].shape.ClosedSurface.source",
        "mesh.mesh_settings.layers.n_surface_layers",
        "mesh.mesh_settings.surface_levels[].patch",
        "case_setup.wizard.schemes.div_scheme",
        "case_setup.wizard.patch_roles[].role",
    ] {
        assert!(keys.contains(must), "the populated fixture lost `{must}`");
    }
}

// ---- enum guard -------------------------------------------------------------------------------

struct TypeDef {
    is_enum: bool,
    /// The text between the outer braces/parens, comments removed.
    body: String,
    /// `rename_all` on the container renames every variant — not handled here.
    renames_all: bool,
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The text from `text`'s first opening bracket to its match (exclusive of the brackets), and what
/// follows.
fn bracketed(text: &str) -> Option<(&str, &str)> {
    let start = text.find(['{', '('])?;
    let mut depth = 0i32;
    for (i, c) in text[start..].char_indices() {
        match c {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&text[start + 1..start + i], &text[start + i + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

/// Every `struct`/`enum` that derives `Serialize` in the workspace's crate sources, by name.
fn serialize_types() -> BTreeMap<String, Vec<TypeDef>> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).unwrap().flatten() {
        rust_files(&entry.path().join("src"), &mut files);
    }
    let mut types: BTreeMap<String, Vec<TypeDef>> = BTreeMap::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i].trim();
            if !line.starts_with("#[derive(") {
                i += 1;
                continue;
            }
            // The derive (possibly over several lines), then other attributes and docs.
            let mut derive = String::new();
            while i < lines.len() {
                derive += lines[i];
                i += 1;
                if derive.contains(")]") {
                    break;
                }
            }
            let mut attributes = String::new();
            while i < lines.len() {
                let l = lines[i].trim();
                if l.starts_with("#[") {
                    attributes += l;
                } else if !(l.starts_with("//") || l.is_empty()) {
                    break;
                }
                i += 1;
            }
            let Some(&declaration) = lines.get(i) else {
                break;
            };
            let decl = declaration.trim();
            let decl = decl
                .strip_prefix("pub(crate) ")
                .or_else(|| decl.strip_prefix("pub(super) "))
                .or_else(|| decl.strip_prefix("pub "))
                .unwrap_or(decl);
            let (is_enum, rest) = if let Some(r) = decl.strip_prefix("enum ") {
                (true, r)
            } else if let Some(r) = decl.strip_prefix("struct ") {
                (false, r)
            } else {
                continue;
            };
            if !derive.contains("Serialize") {
                continue;
            }
            let name: String = rest.chars().take_while(|c| is_ident(*c)).collect();
            let from_here = lines[i..].join("\n");
            let after_name = &from_here[from_here.find(&name).unwrap() + name.len()..];
            // A unit struct ends at `;` before any bracket.
            let body = match (after_name.find(';'), after_name.find(['{', '('])) {
                (Some(semi), Some(open)) if semi < open => String::new(),
                (Some(_), None) => String::new(),
                _ => bracketed(after_name)
                    .map(|(body, _)| body.to_string())
                    .unwrap_or_default(),
            };
            let body: String = body
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            types.entry(name).or_default().push(TypeDef {
                is_enum,
                body,
                renames_all: attributes.contains("rename_all"),
            });
        }
    }
    types
}

/// The names of the persisted types, found from the roots by following every type name that
/// appears in a field or variant.
fn reachable_types() -> BTreeSet<String> {
    let types = serialize_types();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut queue: Vec<String> = [
        "ProjectState",
        "PersistedState",
        "RunHistory",
        "ChangeEntry",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    for root in &queue {
        assert!(
            types.contains_key(root),
            "persisted root `{root}` not found"
        );
    }
    while let Some(name) = queue.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        for def in &types[&name] {
            for token in def.body.split(|c: char| !is_ident(c)) {
                if types.contains_key(token) && !seen.contains(token) {
                    queue.push(token.to_string());
                }
            }
        }
    }
    seen
}

/// The variant names of an enum body (serde `rename` honoured) and its aliases.
fn variant_names(body: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let body: String = body
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut names = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let chars: Vec<char> = body.chars().collect();
    let (mut i, mut depth, mut expect) = (0, 0i32, true);
    let mut attribute = String::new();
    while i < chars.len() {
        let c = chars[i];
        if depth == 0 && c == '#' {
            // An attribute: up to its closing bracket.
            let mut j = i;
            let mut d = 0;
            while j < chars.len() {
                match chars[j] {
                    '[' => d += 1,
                    ']' => {
                        d -= 1;
                        if d == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            attribute += &chars[i..=j.min(chars.len() - 1)].iter().collect::<String>();
            i = j + 1;
            continue;
        }
        match c {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => expect = true,
            c if depth == 0 && expect && (c.is_ascii_alphabetic() || c == '_') => {
                let mut j = i;
                while j < chars.len() && is_ident(chars[j]) {
                    j += 1;
                }
                let mut name: String = chars[i..j].iter().collect();
                for (key, set) in [("rename", None), ("alias", Some(&mut aliases))] {
                    if let Some(at) = attribute.find(&format!("{key} = \"")) {
                        let rest = &attribute[at + key.len() + 4..];
                        let value: String = rest.chars().take_while(|c| *c != '"').collect();
                        match set {
                            None => name = value,
                            Some(set) => {
                                set.insert(value);
                            }
                        }
                    }
                }
                names.insert(name);
                attribute.clear();
                expect = false;
                i = j;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    (names, aliases)
}

fn read_map(file: &str) -> serde_json::Map<String, Value> {
    match std::fs::read_to_string(golden_dir().join(file)) {
        Ok(text) => serde_json::from_str(&text).unwrap(),
        Err(_) => serde_json::Map::new(),
    }
}

/// `enum-variants.json`: values serialized by e6505f1's own derives, as variant names.
fn old_manifest() -> BTreeMap<String, BTreeSet<String>> {
    read_map("enum-variants.json")
        .iter()
        .filter(|(k, _)| !k.starts_with('_'))
        .map(|(name, values)| {
            let variants = values.as_array().unwrap().iter().map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Object(map) => map.keys().next().unwrap().clone(),
                other => panic!("unexpected recorded variant {other}"),
            });
            (name.clone(), variants.collect())
        })
        .collect()
}

/// `enum-variants-current.json`: names read from the sources when an enum newer than e6505f1 was
/// first recorded.
fn current_manifest() -> BTreeMap<String, BTreeSet<String>> {
    read_map("enum-variants-current.json")
        .iter()
        .filter(|(k, _)| !k.starts_with('_'))
        .map(|(name, values)| {
            let names = values
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string());
            (name.clone(), names.collect())
        })
        .collect()
}

/// Every enum reachable from the persisted types is in the variant manifests, and every recorded
/// variant still exists (a rename or removal needs a migration: keep the old name as a serde
/// alias, then bless).
#[test]
fn test_issue_118_every_persisted_enum_is_recorded_and_keeps_its_variants() {
    let types = serialize_types();
    let reachable = reachable_types();
    let enums: BTreeMap<&String, BTreeSet<String>> = reachable
        .iter()
        .filter(|name| types[*name].iter().any(|d| d.is_enum))
        .map(|name| {
            let mut all = BTreeSet::new();
            for def in types[name].iter().filter(|d| d.is_enum) {
                assert!(
                    !def.renames_all,
                    "enum `{name}` uses rename_all, which this guard does not model"
                );
                let (names, aliases) = variant_names(&def.body);
                all.extend(names);
                all.extend(aliases);
            }
            (name, all)
        })
        .collect();
    for known in ["MeshStage", "FailureCause", "ThemeChoice", "ZoneShape"] {
        assert!(
            enums.keys().any(|k| k.as_str() == known),
            "the scan did not find the persisted enum `{known}`: {:?}",
            enums.keys().collect::<Vec<_>>()
        );
    }

    if blessing() {
        let old = old_manifest();
        let mut out = read_map("enum-variants-current.json");
        out.entry("_source".to_string()).or_insert(Value::String(
            "variant names read from the sources of each enum reachable from the persisted \
             types, recorded when the enum was first seen; recorded variants are never removed \
             (enums that e6505f1 already serialized are in enum-variants.json instead)"
                .to_string(),
        ));
        for (name, variants) in &enums {
            if old.contains_key(*name) {
                continue;
            }
            let list = out
                .entry((*name).clone())
                .or_insert_with(|| Value::Array(vec![]))
                .as_array_mut()
                .unwrap();
            let known: BTreeSet<String> = list
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            for variant in variants.difference(&known) {
                list.push(Value::String(variant.clone()));
            }
        }
        let text = serde_json::to_string_pretty(&Value::Object(out)).unwrap();
        std::fs::write(golden_dir().join("enum-variants-current.json"), text).unwrap();
        return;
    }

    let mut recorded = old_manifest();
    for (name, variants) in current_manifest() {
        recorded.entry(name).or_default().extend(variants);
    }
    for (name, variants) in &enums {
        let Some(known) = recorded.get(*name) else {
            panic!(
                "enum `{name}` is reachable from the persisted types but is in no variant \
                 manifest. Give old files a way to keep reading it, then record it with \
                 STOKESFOAM_BLESS_SCHEMA=1 cargo test."
            );
        };
        for variant in known {
            assert!(
                variants.contains(variant),
                "enum `{name}`: the recorded variant `{variant}` no longer exists (renamed or \
                 removed). Old project files hold it: keep the old name readable with \
                 `#[serde(alias = \"{variant}\")]` or migrate it, then update the manifest."
            );
        }
    }
    // Every recorded enum still exists in the persisted types.
    for name in recorded.keys() {
        assert!(
            reachable.contains(name),
            "the recorded enum `{name}` is no longer reachable from the persisted types"
        );
    }
}

#[test]
fn test_issue_118_variant_parser_reads_renames_aliases_and_data_variants() {
    let body = r#"
        /// docs
        A,
        #[serde(rename = "b2")]
        B(String),
        #[serde(alias = "olde")]
        C { x: Vec<(u8, u8)>, y: u8 },
        D = 4,
    "#;
    let (names, aliases) = variant_names(body);
    assert_eq!(
        names.into_iter().collect::<Vec<_>>(),
        ["A", "C", "D", "b2"].map(str::to_string)
    );
    assert_eq!(
        aliases.into_iter().collect::<Vec<_>>(),
        ["olde".to_string()]
    );
}
