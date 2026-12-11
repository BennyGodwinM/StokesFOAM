//! Writes `paraview.simple` Python scripts from a [`ViewSpec`]: the "ParaView Python script…"
//! export (for users who want to tinker), the live-reload starter, and the body every pvbatch
//! render script ([`crate::render`]) builds on.
//!
//! These scripts run in the **user's** ParaView (`paraview --script`, `pvpython`, `pvbatch`), an
//! external program; StokesFOAM itself contains and runs no Python (ARC-01). Every embedded
//! value goes through [`py_str`] / [`py_num`], and names are checked by
//! [`ViewSpec::validate`], so nothing from the case can break out of a string literal.

use crate::colour::{self, ColourMap};
use crate::view::{FilterSpec, ViewSpec};

/// `text` as a Python string literal (double-quoted, every backslash, quote and non-printable
/// character escaped).
pub fn py_str(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7F => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A float as Python source (finite only; anything else becomes `0.0`).
pub fn py_num(v: f64) -> String {
    if v.is_finite() {
        let s = format!("{v:?}");
        if s == "-0.0" {
            "0.0".to_string()
        } else {
            s
        }
    } else {
        "0.0".to_string()
    }
}

fn py_list(values: &[f64]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|v| py_num(*v))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn py_str_list(values: &[String]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|v| py_str(v))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn colour_space_text(map: ColourMap) -> &'static str {
    match map.colour_space() {
        2 => "Diverging",
        _ => "Lab",
    }
}

/// The pipeline: defines `case` (the reader), `view`, `case_display`, `filters` (a list of
/// `(name, proxy, display)`), `highlight` (or `None`) and `scene`, and shows the chosen time.
/// Shared by the exported script, the live-reload starter and the render scripts.
pub fn pipeline_body(view: &ViewSpec) -> Result<String, String> {
    view.validate()?;
    let mut s = String::new();
    let theme = view.theme;
    s.push_str("paraview.simple._DisableFirstRenderCameraReset()\n\n");
    s.push_str("# The case, read by ParaView's built-in OpenFOAM reader.\n");
    s.push_str(&format!(
        "case = OpenFOAMReader(registrationName={}, FileName={})\n",
        py_str(&view.reader_name),
        py_str(&view.foam_file)
    ));
    s.push_str(&format!(
        "case.CaseType = {}\n",
        py_str(view.case_type.python_text())
    ));
    s.push_str(&format!(
        "case.MeshRegions = {}\n",
        py_str_list(&view.regions.reader_names())
    ));
    if !view.cell_arrays.is_empty() {
        s.push_str(&format!(
            "case.CellArrays = {}\n",
            py_str_list(&view.cell_arrays)
        ));
    }
    s.push_str(&format!(
        "case.SkipZeroTime = {}\n",
        u8::from(!view.include_zero_time)
    ));
    s.push_str("case.Createcelltopointfiltereddata = 1\ncase.Decomposepolyhedra = 1\n");
    s.push_str("case.UpdatePipelineInformation()\n\n");

    s.push_str("view = GetActiveViewOrCreate(\"RenderView\")\n");
    s.push_str("try:\n    view.UseColorPaletteForBackground = 0\nexcept AttributeError:\n    pass  # ParaView before 5.10\n");
    s.push_str(&format!(
        "view.Background = {}\nview.OrientationAxesLabelColor = {}\n",
        py_list(&colour::unit(theme.background())),
        py_list(&colour::unit(theme.text()))
    ));
    s.push_str("case_display = Show(case, view)\n");
    s.push_str(&format!(
        "case_display.SetRepresentationType({})\n",
        py_str(if view.show_edges {
            "Surface With Edges"
        } else {
            "Surface"
        })
    ));
    s.push_str(&format!(
        "case_display.EdgeColor = {}\n",
        py_list(&colour::unit(theme.muted()))
    ));
    if view.hide_case_surface {
        s.push_str("Hide(case, view)\n");
    }

    let colour_by = |target: &str, s: &mut String| {
        if let Some(f) = &view.field {
            if f.is_vector {
                s.push_str(&format!(
                    "ColorBy({target}, ({}, {}, {}))\n",
                    py_str(f.association.python_text()),
                    py_str(&f.name),
                    py_str(f.component.python_text())
                ));
            } else {
                s.push_str(&format!(
                    "ColorBy({target}, ({}, {}))\n",
                    py_str(f.association.python_text()),
                    py_str(&f.name)
                ));
            }
        }
    };
    colour_by("case_display", &mut s);
    if let Some(f) = &view.field {
        let range = colour::normalised_range(f.range.unwrap_or((0.0, 1.0)));
        s.push_str(&format!(
            "lut = GetColorTransferFunction({})\n",
            py_str(&f.name)
        ));
        if f.range.is_none() {
            s.push_str("case_display.RescaleTransferFunctionToDataRange(True, False)\n");
            s.push_str("_lo, _hi = lut.RGBPoints[0], lut.RGBPoints[-4]\n");
        } else {
            s.push_str(&format!(
                "_lo, _hi = {}, {}\n",
                py_num(range.0),
                py_num(range.1)
            ));
        }
        let stops: Vec<String> = view
            .colour_map
            .stops()
            .iter()
            .map(|&(t, rgb)| {
                let c = colour::unit(rgb);
                format!(
                    "_lo + (_hi - _lo) * {}, {}, {}, {}",
                    py_num(t),
                    py_num(c[0]),
                    py_num(c[1]),
                    py_num(c[2])
                )
            })
            .collect();
        s.push_str(&format!(
            "# {}\nlut.RGBPoints = [{}]\n",
            view.colour_map.label(),
            stops.join(",\n    ")
        ));
        s.push_str(&format!(
            "lut.ColorSpace = {}\n",
            py_str(colour_space_text(view.colour_map))
        ));
        if f.range.is_some() {
            s.push_str("lut.AutomaticRescaleRangeMode = \"Never\"\n");
        }
        if f.is_vector {
            let (mode, component) = f.component.lut_mode();
            s.push_str(&format!(
                "lut.VectorMode = {}\nlut.VectorComponent = {component}\n",
                py_str(if mode == 0 { "Magnitude" } else { "Component" })
            ));
        }
        if view.scalar_bar {
            s.push_str("case_display.SetScalarBarVisibility(view, True)\n");
            s.push_str(&format!(
                "bar = GetScalarBar(lut, view)\nbar.TitleColor = {0}\nbar.LabelColor = {0}\nbar.WindowLocation = \"Lower Right Corner\"\nbar.RangeLabelFormat = \"%.4g\"\n",
                py_list(&colour::unit(theme.text()))
            ));
        }
    }

    s.push_str("\nfilters = []\n");
    for (index, filter) in view.filters.iter().enumerate() {
        let name = py_str(&filter.display_name(index));
        s.push_str(&format!("\n# {}\n", filter.display_name(index)));
        match filter {
            FilterSpec::Slice { origin, normal } => {
                s.push_str(&format!(
                    "f = Slice(registrationName={name}, Input=case)\nf.SliceType = \"Plane\"\nf.SliceType.Origin = {}\nf.SliceType.Normal = {}\n",
                    py_list(origin),
                    py_list(normal)
                ));
            }
            FilterSpec::Clip {
                origin,
                normal,
                invert,
            } => {
                s.push_str(&format!(
                    "f = Clip(registrationName={name}, Input=case)\nf.ClipType = \"Plane\"\nf.ClipType.Origin = {}\nf.ClipType.Normal = {}\nf.Invert = {}\n",
                    py_list(origin),
                    py_list(normal),
                    u8::from(*invert)
                ));
            }
            FilterSpec::Contour { field, values } => {
                s.push_str(&format!(
                    "f = Contour(registrationName={name}, Input=case)\nf.ContourBy = [\"POINTS\", {}]\nf.Isosurfaces = {}\nf.ComputeScalars = 1\n",
                    py_str(field),
                    py_list(values)
                ));
            }
            FilterSpec::Streamlines {
                field,
                seed_start,
                seed_end,
                seeds,
                max_length,
            } => {
                s.push_str(&format!(
                    "f = StreamTracer(registrationName={name}, Input=case, SeedType=\"Line\")\nf.Vectors = [\"POINTS\", {}]\nf.SeedType.Point1 = {}\nf.SeedType.Point2 = {}\nf.SeedType.Resolution = {}\nf.MaximumStreamlineLength = {}\n",
                    py_str(field),
                    py_list(seed_start),
                    py_list(seed_end),
                    (*seeds).max(1),
                    py_num(*max_length)
                ));
            }
            FilterSpec::Glyphs {
                field,
                scale,
                max_glyphs,
            } => {
                s.push_str(&format!(
                    "f = Glyph(registrationName={name}, Input=case, GlyphType=\"Arrow\")\nf.OrientationArray = [\"POINTS\", {0}]\nf.ScaleArray = [\"POINTS\", {0}]\nf.ScaleFactor = {1}\nf.MaximumNumberOfSamplePoints = {2}\n",
                    py_str(field),
                    py_num(*scale),
                    max_glyphs
                ));
            }
        }
        s.push_str("d = Show(f, view)\n");
        let colour_it = !matches!(filter, FilterSpec::Contour { .. })
            || view.field.as_ref().is_some_and(|f| !f.is_vector);
        if colour_it {
            colour_by("d", &mut s);
        }
        s.push_str(&format!("filters.append(({name}, f, d))\n"));
    }

    s.push_str("\nhighlight = None\n");
    if let Some(h) = &view.highlight {
        s.push_str(&format!(
            "\n# The selected cells\nhighlight = LegacyVTKReader(registrationName={label}, FileNames=[{file}])\nhd = Show(highlight, view)\nColorBy(hd, None)\nhd.SetRepresentationType(\"Surface With Edges\")\nhd.DiffuseColor = {colour}\nhd.AmbientColor = {colour}\n",
            label = py_str(&h.label),
            file = py_str(&h.file),
            colour = py_list(&colour::unit(theme.highlight()))
        ));
    }

    if let Some(c) = &view.camera {
        s.push_str(&format!(
            "\nview.CameraPosition = {}\nview.CameraFocalPoint = {}\nview.CameraViewUp = {}\nview.CameraViewAngle = {}\nview.CenterOfRotation = {}\n",
            py_list(&c.position),
            py_list(&c.focal_point),
            py_list(&c.view_up),
            py_num(c.view_angle),
            py_list(&c.focal_point)
        ));
    } else {
        s.push_str("\nview.ResetCamera(False)\n");
    }

    s.push_str("\n# The animation spans every time the run wrote; show the chosen one.\n");
    s.push_str("scene = GetAnimationScene()\nscene.UpdateAnimationUsingDataTimeSteps()\nscene.PlayMode = \"Snap To TimeSteps\"\n");
    s.push_str(&format!(
        "scene.AnimationTime = {}\n",
        py_num(view.shown_time())
    ));
    Ok(s)
}

const HEADER: &str =
    "# Written by StokesFOAM. Runs in ParaView's own Python (pvpython, pvbatch, or\n\
# View > Python Shell > Run Script). StokesFOAM itself contains no Python.\n";

/// The "ParaView Python script…" export: the current view as an editable script.
pub fn write_script(view: &ViewSpec) -> Result<String, String> {
    Ok(format!(
        "{HEADER}\nfrom paraview.simple import *\nimport paraview.simple\n\n{}\nRender(view)\n",
        pipeline_body(view)?
    ))
}

/// The live-reload starter (`paraview --script=<this>`): the view, plus a Live Programmable
/// Source (ParaView 5.6+) whose update check looks at the case's time directories about once a
/// second and, when a new one appears, reloads the reader and moves to the newest time.
/// `case_dir` is the case folder in ParaView's own path space; `log` (tests only) names a file
/// each reload is noted in.
pub fn write_live_script(
    view: &ViewSpec,
    case_dir: &str,
    log: Option<&str>,
) -> Result<String, String> {
    let check = format!(
        r#"import os
_dirs = [{case_dir}]
try:
    _dirs += [os.path.join({case_dir}, n) for n in os.listdir({case_dir}) if n.startswith("processor")][:1]
except OSError:
    pass
def _is_time(n):
    try:
        float(n)
        return True
    except ValueError:
        return False
_stamp = []
for _d in _dirs:
    try:
        _stamp += sorted(n for n in os.listdir(_d) if _is_time(n))
    except OSError:
        pass
_stamp = tuple(_stamp)
_prev = getattr(self, "_sf_stamp", None)
if _prev is None:
    self._sf_stamp = _stamp
elif _stamp != _prev:
    self._sf_stamp = _stamp
    from paraview import simple as _sf
    _reader = _sf.FindSource({reader})
    if _reader is not None:
        _sf.ReloadFiles(_reader)
        _scene = _sf.GetAnimationScene()
        _scene.UpdateAnimationUsingDataTimeSteps()
        _times = list(_reader.TimestepValues) if hasattr(_reader.TimestepValues, "__len__") else [_reader.TimestepValues]
        if _times:
            _scene.AnimationTime = _times[-1]
        _log = {log}
        if _log:
            with open(_log, "a") as _f:
                _f.write("reloaded %s\n" % (_times[-1] if _times else ""))
    self.SetNeedsUpdate(True)
"#,
        case_dir = py_str(case_dir),
        reader = py_str(&view.reader_name),
        log = log.map(py_str).unwrap_or_else(|| "None".to_string()),
    );
    Ok(format!(
        "{HEADER}# Live reload: new time steps the solver writes appear within about a second.\n\n\
         from paraview.simple import *\nimport paraview.simple\n\n{}\n\
         live = LiveProgrammableSource(registrationName=\"StokesFOAM live reload\")\n\
         live.OutputDataSetType = \"vtkPolyData\"\n\
         live.Script = \"pass\"\n\
         live.ScriptCheckNeedsUpdate = {}\n\
         SetActiveSource(case)\n\
         Render(view)\n",
        pipeline_body(view)?,
        py_str(&check)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{Association, CameraSpec, Component, FieldSpec, HighlightSpec};

    #[test]
    fn test_py_str_escapes_everything_that_could_end_the_literal() {
        assert_eq!(py_str(r"C:\cases\a"), r#""C:\\cases\\a""#);
        assert_eq!(py_str("a\"b\nc"), r#""a\"b\nc""#);
        assert_eq!(py_str("\u{1}"), r#""\x01""#);
        assert_eq!(py_num(1.0), "1.0");
        assert_eq!(py_num(-0.0), "0.0");
        assert_eq!(py_num(f64::INFINITY), "0.0");
    }

    fn spec() -> ViewSpec {
        let mut v = ViewSpec::new(r#"C:\cases\it's "quoted"\c.foam"#, "c.foam");
        v.field = Some(FieldSpec {
            name: "U".into(),
            association: Association::Cells,
            component: Component::X,
            range: Some((-1.0, 1.0)),
            is_vector: true,
        });
        v.camera = Some(CameraSpec::from_orbit(0.0, 0.0, 2.0, [0.0; 3]));
        v.filters = vec![
            FilterSpec::Slice {
                origin: [0.0; 3],
                normal: [0.0, 0.0, 1.0],
            },
            FilterSpec::Glyphs {
                field: "U".into(),
                scale: 0.5,
                max_glyphs: 100,
            },
        ];
        v.highlight = Some(HighlightSpec {
            file: r"C:\x\failed.vtk".into(),
            label: "Failed cells".into(),
        });
        v
    }

    #[test]
    fn test_script_reproduces_the_view() {
        let s = write_script(&spec()).unwrap();
        assert!(s.contains(r#"FileName="C:\\cases\\it's \"quoted\"\\c.foam""#));
        assert!(s.contains("ColorBy(case_display, (\"CELLS\", \"U\", \"X\"))"));
        assert!(s.contains("lut.VectorMode = \"Component\"\nlut.VectorComponent = 0"));
        assert!(s.contains("lut.AutomaticRescaleRangeMode = \"Never\""));
        assert!(s.contains("f = Slice(registrationName=\"Cut plane 1\", Input=case)"));
        assert!(s.contains("Glyph(registrationName=\"Vectors 2\""));
        assert!(s.contains("LegacyVTKReader(registrationName=\"Failed cells\", FileNames=[\"C:\\\\x\\\\failed.vtk\"])"));
        assert!(s.contains("view.CameraPosition = [0.0, 0.0, 2.0]"));
        assert!(s.contains("scene.AnimationTime = 0.0"));
        assert!(s.ends_with("Render(view)\n"));
    }

    #[test]
    fn test_live_script_embeds_its_check_as_one_literal() {
        let s = write_live_script(&spec(), r"C:\cases\it's", None).unwrap();
        assert!(s.contains("LiveProgrammableSource"));
        let line = s
            .lines()
            .find(|l| l.starts_with("live.ScriptCheckNeedsUpdate = "))
            .unwrap();
        // One line: every newline and quote of the check script is escaped.
        assert!(line.ends_with('"') && line.contains("\\n") && line.contains("ReloadFiles"));
        assert!(line.contains(r#"[\"C:\\\\cases\\\\it's\"]"#));
    }
}
