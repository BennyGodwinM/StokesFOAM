//! Writes a ParaView state file (`.pvsm`) — plain XML that ParaView loads with
//! `paraview --state=<file>` or File > Load State, no Python needed — reproducing a [`ViewSpec`].
//!
//! The file holds only the proxies and properties StokesFOAM sets; ParaView fills every other
//! property with its own default when it loads the state. Its structure (proxy groups and types,
//! the `(name, enabled)` pairs of array selections, the 5-element array references, the
//! layout block) was taken from states ParaView 5.11.2 saves itself, and the validation harness
//! (`tests/paraview_validation.rs`) loads every generated variant back into a real ParaView.
//! The file declares [`version::STATE_FORMAT`], so a newer ParaView converts it forward.

use crate::colour::{self, ColourMap};
use crate::version::{self, ParaViewVersion};
use crate::view::{Association, CaseType, FieldSpec, FilterSpec, ViewSpec};
use crate::xml::{attr, num};

/// One property value.
enum Value {
    Numbers(Vec<f64>),
    Ints(Vec<i64>),
    Strings(Vec<String>),
    /// References to other proxies (with an output port for pipeline inputs).
    Proxies(Vec<(u32, Option<u32>)>),
}

struct Proxy {
    group: &'static str,
    kind: &'static str,
    id: u32,
    servers: u32,
    properties: Vec<(&'static str, Value)>,
    /// Extra raw XML inside the proxy (the layout block), already escaped.
    extra: Option<String>,
}

impl Proxy {
    fn new(group: &'static str, kind: &'static str, id: u32, servers: u32) -> Self {
        Self {
            group,
            kind,
            id,
            servers,
            properties: Vec::new(),
            extra: None,
        }
    }

    fn nums(mut self, name: &'static str, values: &[f64]) -> Self {
        self.properties
            .push((name, Value::Numbers(values.to_vec())));
        self
    }

    fn int(mut self, name: &'static str, value: i64) -> Self {
        self.properties.push((name, Value::Ints(vec![value])));
        self
    }

    fn strs(mut self, name: &'static str, values: Vec<String>) -> Self {
        self.properties.push((name, Value::Strings(values)));
        self
    }

    fn text(self, name: &'static str, value: &str) -> Self {
        self.strs(name, vec![value.to_string()])
    }

    fn input(mut self, name: &'static str, id: u32) -> Self {
        self.properties
            .push((name, Value::Proxies(vec![(id, Some(0))])));
        self
    }

    fn refs(mut self, name: &'static str, ids: &[u32]) -> Self {
        self.properties.push((
            name,
            Value::Proxies(ids.iter().map(|&id| (id, None)).collect()),
        ));
        self
    }

    fn write(&self, out: &mut String) {
        out.push_str(&format!(
            "    <Proxy group=\"{}\" type=\"{}\" id=\"{}\" servers=\"{}\">\n",
            self.group, self.kind, self.id, self.servers
        ));
        for (name, value) in &self.properties {
            let elements: Vec<String> = match value {
                Value::Numbers(v) => v.iter().map(|x| num(*x)).collect(),
                Value::Ints(v) => v.iter().map(|x| x.to_string()).collect(),
                Value::Strings(v) => v.iter().map(|s| attr(s)).collect(),
                Value::Proxies(_) => Vec::new(),
            };
            let count = match value {
                Value::Proxies(p) => p.len(),
                _ => elements.len(),
            };
            out.push_str(&format!(
                "      <Property name=\"{name}\" id=\"{}.{name}\" number_of_elements=\"{count}\">\n",
                self.id
            ));
            match value {
                Value::Proxies(p) => {
                    for (id, port) in p {
                        match port {
                            Some(port) => out.push_str(&format!(
                                "        <Proxy value=\"{id}\" output_port=\"{port}\"/>\n"
                            )),
                            None => out.push_str(&format!("        <Proxy value=\"{id}\"/>\n")),
                        }
                    }
                }
                _ => {
                    for (i, e) in elements.iter().enumerate() {
                        out.push_str(&format!("        <Element index=\"{i}\" value=\"{e}\"/>\n"));
                    }
                }
            }
            out.push_str("      </Property>\n");
        }
        if let Some(extra) = &self.extra {
            out.push_str(extra);
        }
        out.push_str("    </Proxy>\n");
    }
}

/// An array selection property: `(name, 1)` pairs, as ParaView stores them.
fn selection(names: &[String]) -> Vec<String> {
    names
        .iter()
        .flat_map(|n| [n.clone(), "1".to_string()])
        .collect()
}

/// A 5-element input-array reference (`ColorArrayName`, `SelectInputScalars`, …).
fn array_ref(association: Association, name: &str) -> Vec<String> {
    vec![
        String::new(),
        String::new(),
        String::new(),
        association.number().to_string(),
        name.to_string(),
    ]
}

/// Hands out proxy ids.
struct Ids(u32);

impl Ids {
    fn next(&mut self) -> u32 {
        self.0 += 1;
        self.0
    }
}

/// The colouring of one representation.
struct Colouring {
    lut: u32,
    field: FieldSpec,
}

/// The `.pvsm` text for `view`, declaring `format` (normally [`version::STATE_FORMAT`]).
pub fn write_state(view: &ViewSpec, format: ParaViewVersion) -> Result<String, String> {
    view.validate()?;
    let mut ids = Ids(1000);
    let mut proxies: Vec<Proxy> = Vec::new();
    let mut sources: Vec<(u32, String)> = Vec::new();
    let mut representations: Vec<(u32, String)> = Vec::new();
    let mut view_reps: Vec<u32> = Vec::new();
    let theme = view.theme;

    // The case reader.
    let reader = ids.next();
    let mut reader_proxy = Proxy::new("sources", "OpenFOAMReader", reader, 1)
        .text("FileName", &view.foam_file)
        .int("CaseType", i64::from(view.case_type.reader_value()))
        .strs("MeshRegions", selection(&view.regions.reader_names()))
        .int("SkipZeroTime", i64::from(!view.include_zero_time))
        .int("Createcelltopointfiltereddata", 1)
        .int("Decomposepolyhedra", 1)
        .int("Cachemesh", 1);
    if !view.cell_arrays.is_empty() {
        reader_proxy = reader_proxy.strs("CellArrays", selection(&view.cell_arrays));
    }
    if view.case_type == CaseType::Decomposed {
        // Every processor directory is one piece: read them all in this one process.
        reader_proxy = reader_proxy.int("ListtimestepsaccordingtocontrolDict", 0);
    }
    proxies.push(reader_proxy);
    sources.push((reader, view.reader_name.clone()));

    // The colour map, shared by every representation coloured by the field.
    let colouring = view.field.as_ref().map(|field| {
        let lut = ids.next();
        let range = colour::normalised_range(field.range.unwrap_or((0.0, 1.0)));
        let (mode, component) = if field.is_vector {
            field.component.lut_mode()
        } else {
            (0, 0)
        };
        proxies.push(
            Proxy::new("lookup_tables", "PVLookupTable", lut, 21)
                .nums("RGBPoints", &view.colour_map.rgb_points(range))
                .int("ColorSpace", i64::from(view.colour_map.colour_space()))
                // Grow-only rescaling when the range is not fixed; a fixed range stays.
                .int(
                    "AutomaticRescaleRangeMode",
                    if field.range.is_some() { -1 } else { 1 },
                )
                .int("ScalarRangeInitialized", i64::from(field.range.is_some()))
                .int("VectorMode", i64::from(mode))
                .int("VectorComponent", i64::from(component))
                .nums("NanColor", &colour::unit(theme.highlight())),
        );
        Colouring {
            lut,
            field: field.clone(),
        }
    });

    let mut representation = |proxies: &mut Vec<Proxy>,
                              ids: &mut Ids,
                              input: u32,
                              name: String,
                              colour_it: bool,
                              solid: Option<colour::Rgb>,
                              visible: bool,
                              edges: bool| {
        let id = ids.next();
        let mut rep = Proxy::new("representations", "GeometryRepresentation", id, 21)
            .input("Input", input)
            .int("Visibility", i64::from(visible))
            .text(
                "Representation",
                if edges {
                    "Surface With Edges"
                } else {
                    "Surface"
                },
            )
            .nums("EdgeColor", &colour::unit(theme.muted()));
        match (&colouring, colour_it) {
            (Some(c), true) => {
                rep = rep
                    .strs(
                        "ColorArrayName",
                        array_ref(c.field.association, &c.field.name),
                    )
                    .refs("LookupTable", &[c.lut]);
            }
            _ => {
                rep = rep.strs("ColorArrayName", array_ref(Association::Points, ""));
                if let Some(rgb) = solid {
                    rep = rep
                        .nums("DiffuseColor", &colour::unit(rgb))
                        .nums("AmbientColor", &colour::unit(rgb));
                }
            }
        }
        proxies.push(rep);
        view_reps.push(id);
        representations.push((id, name));
        id
    };

    representation(
        &mut proxies,
        &mut ids,
        reader,
        format!("{}(GeometryRepresentation)", view.reader_name),
        true,
        Some(theme.muted()),
        !view.hide_case_surface,
        view.show_edges,
    );

    // The S-05 filters, each on the case.
    for (index, filter) in view.filters.iter().enumerate() {
        let id = ids.next();
        let name = filter.display_name(index);
        let colour_it = !matches!(filter, FilterSpec::Contour { .. })
            || view.field.as_ref().is_some_and(|f| !f.is_vector);
        match filter {
            FilterSpec::Slice { origin, normal } => {
                let plane = ids.next();
                proxies.push(
                    Proxy::new("implicit_functions", "Plane", plane, 21)
                        .nums("Origin", origin)
                        .nums("Normal", normal),
                );
                proxies.push(
                    Proxy::new("filters", "Cut", id, 1)
                        .input("Input", reader)
                        .refs("CutFunction", &[plane]),
                );
            }
            FilterSpec::Clip {
                origin,
                normal,
                invert,
            } => {
                let plane = ids.next();
                proxies.push(
                    Proxy::new("implicit_functions", "Plane", plane, 21)
                        .nums("Origin", origin)
                        .nums("Normal", normal),
                );
                proxies.push(
                    Proxy::new("filters", "Clip", id, 1)
                        .input("Input", reader)
                        .refs("ClipFunction", &[plane])
                        .int("Invert", i64::from(*invert)),
                );
            }
            FilterSpec::Contour { field, values } => {
                proxies.push(
                    Proxy::new("filters", "Contour", id, 1)
                        .input("Input", reader)
                        .strs("SelectInputScalars", array_ref(Association::Points, field))
                        .nums("ContourValues", values)
                        .int("ComputeScalars", 1),
                );
            }
            FilterSpec::Streamlines {
                field,
                seed_start,
                seed_end,
                seeds,
                max_length,
            } => {
                let line = ids.next();
                proxies.push(
                    Proxy::new("extended_sources", "HighResLineSource", line, 1)
                        .nums("Point1", seed_start)
                        .nums("Point2", seed_end)
                        .int("Resolution", i64::from((*seeds).max(1))),
                );
                proxies.push(
                    Proxy::new("filters", "StreamTracer", id, 1)
                        .input("Input", reader)
                        .input("Source", line)
                        .strs("SelectInputVectors", array_ref(Association::Points, field))
                        .nums("MaximumPropagation", &[*max_length]),
                );
            }
            FilterSpec::Glyphs {
                field,
                scale,
                max_glyphs,
            } => {
                let arrow = ids.next();
                proxies.push(Proxy::new("sources", "ArrowSource", arrow, 1));
                proxies.push(
                    Proxy::new("filters", "Glyph", id, 1)
                        .input("Input", reader)
                        .input("Source", arrow)
                        .strs("OrientationArray", array_ref(Association::Points, field))
                        .strs("ScaleArray", array_ref(Association::Points, field))
                        .nums("ScaleFactor", &[*scale])
                        .int("MaximumNumberOfSamplePoints", i64::from(*max_glyphs)),
                );
            }
        }
        sources.push((id, name.clone()));
        representation(
            &mut proxies,
            &mut ids,
            id,
            format!("{name}(GeometryRepresentation)"),
            colour_it,
            Some(theme.text()),
            true,
            false,
        );
    }

    // S-02's failed cells, in the amber highlight colour, with edges.
    if let Some(highlight) = &view.highlight {
        let id = ids.next();
        proxies.push(
            Proxy::new("sources", "LegacyVTKFileReader", id, 1)
                .strs("FileNames", vec![highlight.file.clone()]),
        );
        sources.push((id, highlight.label.clone()));
        representation(
            &mut proxies,
            &mut ids,
            id,
            format!("{}(GeometryRepresentation)", highlight.label),
            false,
            Some(theme.highlight()),
            true,
            true,
        );
    }

    // The scalar bar.
    let mut scalar_bars: Vec<(u32, String)> = Vec::new();
    if let (Some(c), true) = (&colouring, view.scalar_bar) {
        let id = ids.next();
        let text = colour::unit(theme.text());
        proxies.push(
            Proxy::new("representations", "ScalarBarWidgetRepresentation", id, 21)
                .refs("LookupTable", &[c.lut])
                .text("Title", &c.field.name)
                .text(
                    "ComponentTitle",
                    if c.field.is_vector {
                        c.field.component.python_text()
                    } else {
                        ""
                    },
                )
                .int("Visibility", 1)
                .int("Enabled", 1)
                .nums("TitleColor", &text)
                .nums("LabelColor", &text)
                .text("WindowLocation", "Lower Right Corner")
                // Short range labels so they are not clipped at the view's right edge.
                .text("RangeLabelFormat", "%.4g"),
        );
        view_reps.push(id);
        scalar_bars.push((id, format!("{}.ScalarBar", c.field.name)));
    }

    // The render view, its camera and background.
    let render_view = ids.next();
    let time = view.shown_time();
    let mut rv = Proxy::new("views", "RenderView", render_view, 16)
        .refs("Representations", &view_reps)
        .int("UseColorPaletteForBackground", 0)
        .nums("Background", &colour::unit(theme.background()))
        .nums("OrientationAxesLabelColor", &colour::unit(theme.text()))
        .nums("ViewTime", &[time]);
    if let Some(camera) = &view.camera {
        rv = rv
            .nums("CameraPosition", &camera.position)
            .nums("CameraFocalPoint", &camera.focal_point)
            .nums("CameraViewUp", &camera.view_up)
            .nums("CameraViewAngle", &[camera.view_angle])
            .nums("CenterOfRotation", &camera.focal_point);
    }
    proxies.push(rv);

    let layout = ids.next();
    let mut layout_proxy = Proxy::new("misc", "ViewLayout", layout, 20);
    layout_proxy.extra = Some(format!(
        "      <Layout number_of_elements=\"1\">\n        <Item direction=\"0\" fraction=\"0.5\" view=\"{render_view}\"/>\n      </Layout>\n"
    ));
    proxies.push(layout_proxy);

    // Time: the time keeper, and an animation scene that snaps to the run's time steps.
    let time_keeper = ids.next();
    let scene = ids.next();
    let cue = ids.next();
    let source_ids: Vec<u32> = sources.iter().map(|s| s.0).collect();
    let (start, end) = match (
        view.times.iter().copied().reduce(f64::min),
        view.times.iter().copied().reduce(f64::max),
    ) {
        (Some(a), Some(b)) => (a, b),
        _ => (time, time),
    };
    proxies.push(
        Proxy::new("misc", "TimeKeeper", time_keeper, 16)
            .nums("Time", &[time])
            .refs("TimeSources", &source_ids)
            .refs("Views", &[render_view]),
    );
    proxies.push(
        Proxy::new("animation", "TimeAnimationCue", cue, 16)
            .refs("AnimatedProxy", &[time_keeper])
            .text("AnimatedPropertyName", "Time")
            .int("UseAnimationTime", 1)
            .int("Enabled", 1),
    );
    proxies.push(
        Proxy::new("animation", "AnimationScene", scene, 16)
            .refs("Cues", &[cue])
            .refs("TimeKeeper", &[time_keeper])
            .refs("ViewModules", &[render_view])
            .int("PlayMode", 2)
            .nums("StartTime", &[start])
            .nums("EndTime", &[end])
            .nums("AnimationTime", &[time]),
    );

    // Assemble.
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\"?>\n");
    out.push_str(
        "<!-- Written by StokesFOAM: open it in ParaView with File > Load State, or run \
         paraview --state=FILE. -->\n",
    );
    out.push_str("<ParaView>\n");
    out.push_str(&format!(
        "  <ServerManagerState version=\"{}\">\n",
        format.max(version::MINIMUM)
    ));
    for proxy in &proxies {
        proxy.write(&mut out);
    }
    let collection = |out: &mut String, name: &str, items: &[(u32, String)]| {
        out.push_str(&format!("    <ProxyCollection name=\"{name}\">\n"));
        for (id, item) in items {
            out.push_str(&format!(
                "      <Item id=\"{id}\" name=\"{}\"/>\n",
                attr(item)
            ));
        }
        out.push_str("    </ProxyCollection>\n");
    };
    collection(&mut out, "sources", &sources);
    collection(&mut out, "representations", &representations);
    if !scalar_bars.is_empty() {
        collection(&mut out, "scalar_bars", &scalar_bars);
    }
    if let Some(c) = &colouring {
        collection(
            &mut out,
            "lookup_tables",
            &[(c.lut, format!("{}.PVLookupTable", c.field.name))],
        );
    }
    collection(
        &mut out,
        "views",
        &[(render_view, "RenderView1".to_string())],
    );
    collection(&mut out, "layouts", &[(layout, "Layout #1".to_string())]);
    collection(
        &mut out,
        "timekeeper",
        &[(time_keeper, "TimeKeeper1".to_string())],
    );
    collection(
        &mut out,
        "animation",
        &[
            (scene, "AnimationScene1".to_string()),
            (cue, "TimeAnimationCue1".to_string()),
        ],
    );
    out.push_str("  </ServerManagerState>\n</ParaView>\n");
    Ok(out)
}

/// The colour map a field gets unless the user chose one: diverging for a field that changes
/// sign over `range`, else the app's own sequential map.
pub fn suggested_colour_map(range: Option<(f64, f64)>, chosen: Option<ColourMap>) -> ColourMap {
    if let Some(map) = chosen {
        return map;
    }
    match range {
        Some((lo, hi)) if lo < 0.0 && hi > 0.0 => ColourMap::BrandDiverging,
        _ => ColourMap::Viridis,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::Theme;
    use crate::view::{CameraSpec, Component, HighlightSpec};

    fn spec() -> ViewSpec {
        let mut v = ViewSpec::new(r"C:\cases\wing & tail\wing.foam", "wing.foam");
        v.field = Some(FieldSpec {
            name: "U".into(),
            association: Association::Cells,
            component: Component::Magnitude,
            range: Some((0.0, 30.0)),
            is_vector: true,
        });
        v.times = vec![100.0, 200.0, 300.0];
        v.time = Some(200.0);
        v.regions.patches = vec!["wing".into()];
        v.camera = Some(CameraSpec::from_orbit(0.6, 0.5, 5.0, [1.0, 0.0, 0.0]));
        v.filters = vec![
            FilterSpec::Slice {
                origin: [0.0, 0.0, 0.5],
                normal: [0.0, 0.0, 1.0],
            },
            FilterSpec::Contour {
                field: "p".into(),
                values: vec![1.0, 2.0],
            },
            FilterSpec::Streamlines {
                field: "U".into(),
                seed_start: [0.0; 3],
                seed_end: [0.0, 1.0, 0.0],
                seeds: 20,
                max_length: 4.0,
            },
            FilterSpec::Glyphs {
                field: "U".into(),
                scale: 0.01,
                max_glyphs: 500,
            },
            FilterSpec::Clip {
                origin: [0.0; 3],
                normal: [1.0, 0.0, 0.0],
                invert: true,
            },
        ];
        v.highlight = Some(HighlightSpec {
            file: r"C:\cases\wing & tail\StokesFOAM\failed.vtk".into(),
            label: "Failed cells: Max skewness".into(),
        });
        v
    }

    #[test]
    fn test_state_holds_every_part_of_the_view() {
        let xml = write_state(&spec(), version::STATE_FORMAT).unwrap();
        // Escaped path; no raw ampersand anywhere.
        assert!(xml.contains(r"C:\cases\wing &amp; tail\wing.foam"));
        assert!(!xml.contains("& "));
        assert!(xml.contains("<ServerManagerState version=\"5.11.2\">"));
        for needle in [
            "type=\"OpenFOAMReader\"",
            "type=\"Cut\"",
            "type=\"Contour\"",
            "type=\"StreamTracer\"",
            "type=\"HighResLineSource\"",
            "type=\"Glyph\"",
            "type=\"Clip\"",
            "type=\"LegacyVTKFileReader\"",
            "type=\"PVLookupTable\"",
            "type=\"ScalarBarWidgetRepresentation\"",
            "type=\"RenderView\"",
            "type=\"ViewLayout\"",
            "type=\"TimeKeeper\"",
            "type=\"AnimationScene\"",
            "<Element index=\"0\" value=\"internalMesh\"/>",
            "<Element index=\"2\" value=\"patch/wing\"/>",
            "name=\"U.PVLookupTable\"",
            "<Item id=\"1001\" name=\"wing.foam\"/>",
        ] {
            assert!(xml.contains(needle), "missing {needle}");
        }
        // The animation spans the run and shows the chosen time.
        assert!(xml.contains("id=\"1001.SkipZeroTime\""));
        let scene = &xml[xml.find("type=\"AnimationScene\"").unwrap()..];
        assert!(scene.contains("<Element index=\"0\" value=\"100\"/>"));
        assert!(scene.contains("<Element index=\"0\" value=\"300\"/>"));
        assert!(scene.contains("<Element index=\"0\" value=\"200\"/>"));
    }

    #[test]
    fn test_state_is_well_formed_xml() {
        let xml = write_state(&spec(), version::STATE_FORMAT).unwrap();
        // Every opened element closes, in order (a small structural check without an XML
        // dependency).
        let mut stack: Vec<String> = Vec::new();
        let mut rest = xml.as_str();
        while let Some(start) = rest.find('<') {
            let end = rest[start..].find('>').unwrap() + start;
            let tag = &rest[start + 1..end];
            rest = &rest[end + 1..];
            if tag.starts_with('?') || tag.starts_with('!') {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                assert_eq!(stack.pop().as_deref(), Some(name));
            } else if !tag.ends_with('/') {
                stack.push(tag.split_whitespace().next().unwrap().to_string());
            }
        }
        assert!(stack.is_empty(), "unclosed: {stack:?}");
    }

    #[test]
    fn test_decomposed_case_and_theme_and_older_format_floor() {
        let mut v = ViewSpec::new("/mnt/c/case/case.foam", "case.foam");
        v.case_type = CaseType::Decomposed;
        v.theme = Theme::Light;
        let xml = write_state(&v, ParaViewVersion::new(5, 4, 0)).unwrap();
        assert!(xml.contains("<ServerManagerState version=\"5.10.0\">"));
        let ct = &xml[xml.find("id=\"1001.CaseType\"").unwrap()..];
        assert!(ct.starts_with("id=\"1001.CaseType\" number_of_elements=\"1\">\n        <Element index=\"0\" value=\"0\"/>"));
        // White background, no colour map or scalar bar without a field.
        assert!(xml.contains("name=\"Background\" id=\"") && xml.contains("value=\"1\"/>"));
        assert!(!xml.contains("PVLookupTable"));
    }

    #[test]
    fn test_unsafe_names_never_reach_the_file() {
        let mut v = spec();
        v.regions.patches.push("x\"/><Proxy".into());
        assert!(write_state(&v, version::STATE_FORMAT).is_err());
    }

    #[test]
    fn test_suggested_colour_map() {
        assert_eq!(
            suggested_colour_map(Some((-1.0, 2.0)), None),
            ColourMap::BrandDiverging
        );
        assert_eq!(
            suggested_colour_map(Some((0.0, 2.0)), None),
            ColourMap::Viridis
        );
        assert_eq!(
            suggested_colour_map(Some((-1.0, 2.0)), Some(ColourMap::BrandBlue)),
            ColourMap::BrandBlue
        );
    }
}
