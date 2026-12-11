//! "Render images with ParaView": a pvbatch script that renders the current view and each of
//! its filters (cut planes, contours, streamlines, vectors, clips) on its own, at a chosen
//! resolution, optionally on a transparent background — for the S-05 report.
//!
//! The script prints `STOKESFOAM_PROGRESS <done> <total> <message>` before each image and
//! `STOKESFOAM_IMAGE <path>` after it, which [`ImageCollector`] turns into the job's progress
//! and its list of images.

use crate::job::{Finisher, JobOutcome, Progress, ProgressParser};
use crate::python::{pipeline_body, py_str};
use crate::view::ViewSpec;

/// What to render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderOptions {
    /// The output folder, in ParaView's path space.
    pub output_dir: String,
    /// File name stem: `<stem>-view.png`, `<stem>-cut-plane-1.png`, …
    pub stem: String,
    pub width: u32,
    pub height: u32,
    pub transparent: bool,
    /// Also render each filter alone (the case drawn as an outline around it).
    pub each_filter: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            output_dir: String::new(),
            stem: "paraview".to_string(),
            width: 1920,
            height: 1080,
            transparent: false,
            each_filter: true,
        }
    }
}

/// The resolutions offered (label, width, height).
pub const RESOLUTIONS: [(&str, u32, u32); 4] = [
    ("1280 × 720", 1280, 720),
    ("1920 × 1080 (Full HD)", 1920, 1080),
    ("2560 × 1440", 2560, 1440),
    ("3840 × 2160 (4K)", 3840, 2160),
];

/// A file-name-safe version of a filter's display name: "Cut plane 1" → "cut-plane-1".
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// The pvbatch script.
pub fn render_script(view: &ViewSpec, options: &RenderOptions) -> Result<String, String> {
    if options.width < 16 || options.height < 16 || options.width > 8192 || options.height > 8192 {
        return Err(
            "The image size must be between 16 and 8192 pixels on each side. Choose another \
             resolution, then render again."
                .to_string(),
        );
    }
    let stem = slug(&options.stem);
    let stem = if stem.is_empty() {
        "paraview".to_string()
    } else {
        stem
    };
    let mut shots = vec![(format!("{stem}-view"), "None".to_string())];
    if options.each_filter {
        for (i, f) in view.filters.iter().enumerate() {
            shots.push((
                format!("{stem}-{}", slug(&f.display_name(i))),
                i.to_string(),
            ));
        }
    }
    let shots_py: Vec<String> = shots
        .iter()
        .map(|(name, only)| format!("({}, {only})", py_str(name)))
        .collect();
    Ok(format!(
        "# Written by StokesFOAM: renders images of the current view with pvbatch.\n\
         import os\n\
         from paraview.simple import *\n\
         import paraview.simple\n\n\
         {body}\n\
         out_dir = {out}\n\
         os.makedirs(out_dir, exist_ok=True)\n\
         shots = [{shots}]\n\
         total = len(shots)\n\
         surface = case_display.GetRepresentationType() if hasattr(case_display, \"GetRepresentationType\") else \"Surface\"\n\
         for k, (name, only) in enumerate(shots):\n    \
             print(\"STOKESFOAM_PROGRESS %d %d Rendering %s\" % (k, total, name), flush=True)\n    \
             for i, (_n, _f, d) in enumerate(filters):\n        \
                 d.Visibility = 1 if (only is None or only == i) else 0\n    \
             case_display.SetRepresentationType(surface if only is None else \"Outline\")\n    \
             path = os.path.join(out_dir, name + \".png\")\n    \
             SaveScreenshot(path, view, ImageResolution=[{w}, {h}], TransparentBackground={t})\n    \
             print(\"STOKESFOAM_IMAGE %s\" % path, flush=True)\n\
         print(\"STOKESFOAM_PROGRESS %d %d Done\" % (total, total), flush=True)\n",
        body = pipeline_body(view)?,
        out = py_str(&options.output_dir),
        shots = shots_py.join(", "),
        w = options.width,
        h = options.height,
        t = u8::from(options.transparent),
    ))
}

/// The image marker a render script prints after each file.
pub const IMAGE_MARKER: &str = "STOKESFOAM_IMAGE";

/// The images a finished render wrote, from its output.
pub fn images_in(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|l| l.trim().strip_prefix(IMAGE_MARKER))
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// Progress from the render script's markers.
pub struct ImageCollector;

impl ProgressParser for ImageCollector {
    fn line(&mut self, line: &str) -> Option<Progress> {
        crate::job::parse_marker(line)
    }
}

/// The outcome of a render: the images, or the Python error ParaView printed.
pub fn render_finisher() -> Finisher {
    Box::new(|code, tail| {
        let images = images_in(tail);
        match code {
            Some(0) if !images.is_empty() => JobOutcome::Succeeded {
                summary: format!(
                    "Rendered {} image{} with ParaView; {} attached to the report.",
                    images.len(),
                    if images.len() == 1 { "" } else { "s" },
                    if images.len() == 1 {
                        "it is"
                    } else {
                        "they are"
                    }
                ),
            },
            _ => {
                let error = tail
                    .iter()
                    .rev()
                    .find(|l| l.contains("Error") || l.contains("error:"))
                    .map(|l| l.trim().to_string());
                JobOutcome::Failed {
                    problem: match error {
                        Some(e) => format!("ParaView could not render the images: {e}"),
                        None => "ParaView could not render the images.".to_string(),
                    },
                    next_action: "Open the render log for ParaView's full output; check that \
                                  Settings > ParaView shows pvbatch, then render again."
                        .to_string(),
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::FilterSpec;

    #[test]
    fn test_slug() {
        assert_eq!(slug("Cut plane 1"), "cut-plane-1");
        assert_eq!(slug("  My Case (v2)!"), "my-case-v2");
        assert_eq!(slug("ü"), "");
    }

    #[test]
    fn test_script_renders_the_view_and_each_filter() {
        let mut v = ViewSpec::new("/c/c.foam", "c.foam");
        v.filters.push(FilterSpec::Slice {
            origin: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
        });
        let s = render_script(
            &v,
            &RenderOptions {
                output_dir: "/c/StokesFOAM/images".into(),
                stem: "Wing".into(),
                transparent: true,
                ..RenderOptions::default()
            },
        )
        .unwrap();
        assert!(s.contains("shots = [(\"wing-view\", None), (\"wing-cut-plane-1\", 0)]"));
        assert!(s.contains("ImageResolution=[1920, 1080], TransparentBackground=1"));
        assert!(render_script(
            &v,
            &RenderOptions {
                width: 1,
                ..RenderOptions::default()
            }
        )
        .is_err());
    }

    #[test]
    fn test_images_and_outcome() {
        let tail: Vec<String> = [
            "STOKESFOAM_PROGRESS 0 1 Rendering a",
            "STOKESFOAM_IMAGE /c/a.png",
            "STOKESFOAM_PROGRESS 1 1 Done",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(images_in(&tail), vec!["/c/a.png"]);
        assert!(matches!(
            (render_finisher())(Some(0), &tail),
            JobOutcome::Succeeded { .. }
        ));
        let tail = vec!["NameError: name 'x' is not defined".to_string()];
        match (render_finisher())(Some(1), &tail) {
            JobOutcome::Failed { problem, .. } => assert!(problem.contains("NameError")),
            o => panic!("{o:?}"),
        }
    }
}
