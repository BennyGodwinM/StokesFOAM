//! The workspace's own tool views — read-only views of data other screens own, so they can sit
//! in any stage's dock or on another monitor (Resolve-style: the residuals on a second screen
//! while the case is edited on the first) — and the rail a collapsed side panel is drawn as.

use super::tools;

/// Residuals: the running (or last) solver run's residual history, log scale, filling the panel —
/// drawn by S-04's own plot function (`run_monitoring::residual_plot`), so docked and detached it
/// has the same series colours and axes. `residuals` are the drawn series, `(field, points)`.
/// Screen states: empty (no run yet) and populated, each said in text.
pub fn residuals(ui: &mut egui::Ui, residuals: Vec<(&str, Vec<[f64; 2]>)>, status: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.strong("Residuals");
        if !status.is_empty() {
            ui.label(status);
        }
    });
    if residuals.iter().all(|(_, points)| points.is_empty()) {
        ui.label(
            "No residuals yet. Start a run on the Run & Monitor screen (F5) to plot them here.",
        );
        return;
    }
    let height = ui.available_height().max(120.0);
    crate::screens::run_monitoring::residual_plot(
        ui,
        "workspace_residuals_plot",
        height,
        residuals,
    );
}

/// Width (points) below which the Mesh Quality table reflows to one card per check.
pub const TABLE_REFLOW_BELOW: f32 = 360.0;

/// Mesh Quality: the last mesh's checks — a table where there is room, one stacked card per
/// check in a narrow panel (nothing clips at any width).
pub fn mesh_quality(ui: &mut egui::Ui, checks: &[meshing::quality_parser::QualityCheck]) {
    ui.strong("Mesh Quality");
    if checks.is_empty() {
        ui.label("No mesh checks yet. Generate a mesh on the Mesh screen to see its quality here.");
        return;
    }
    let failed = checks.iter().filter(|c| !c.passed).count();
    ui.label(if failed == 0 {
        format!("All {} checks pass.", checks.len())
    } else {
        format!("{failed} of {} checks fail.", checks.len())
    });
    let tokens = crate::theme::tokens_for(ui.visuals());
    let verdict = |passed: bool| {
        if passed {
            egui::RichText::new("Pass")
        } else {
            egui::RichText::new("Fail")
                .color(crate::theme::color32(tokens.error))
                .strong()
        }
    };
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if ui.available_width() < TABLE_REFLOW_BELOW {
                for check in checks {
                    ui.group(|ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(egui::RichText::new(&check.name).strong()).wrap());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("Value {}", shown_value(check)));
                            ui.label(format!("Limit {}", check.limit));
                            ui.label(verdict(check.passed));
                        });
                    });
                }
            } else {
                egui::Grid::new("workspace_mesh_quality")
                    .striped(true)
                    .num_columns(4)
                    .show(ui, |ui| {
                        ui.strong("Check");
                        ui.strong("Value");
                        ui.strong("Limit");
                        ui.strong("Result");
                        ui.end_row();
                        for check in checks {
                            ui.add(egui::Label::new(&check.name).wrap());
                            ui.label(shown_value(check));
                            ui.label(&check.limit);
                            ui.label(verdict(check.passed));
                            ui.end_row();
                        }
                    });
            }
        });
}

fn shown_value(check: &meshing::quality_parser::QualityCheck) -> String {
    if check.value_text.is_empty() {
        format!("{}", check.value)
    } else {
        check.value_text.clone()
    }
}

/// The rail a side or bottom panel collapses to: its icon and name, as one button that expands
/// it again. Returns whether it was clicked (or activated by keyboard).
pub fn rail(ui: &mut egui::Ui, tool: &str) -> bool {
    let spec = tools::spec_of(tool);
    let icon = spec.map_or("›", |s| s.icon);
    let vertical = !matches!(spec.map(|s| s.edge), Some(tools::Edge::Bottom));
    let label = if vertical {
        // One character per line: a narrow rail still names the panel.
        let letters: String = tool
            .chars()
            .filter(|c| !c.is_whitespace())
            .take(12)
            .map(|c| format!("\n{c}"))
            .collect();
        format!("{icon}{letters}")
    } else {
        format!("{icon} {tool} — expand")
    };
    let response = ui
        .add(egui::Button::new(label).frame(false))
        .on_hover_text(format!("Expand {tool}"));
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(shape: &egui::Shape, strokes: &mut Vec<egui::Color32>, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, strokes, texts)),
            egui::Shape::Path(p) if p.points.len() > 2 => {
                if let egui::epaint::ColorMode::Solid(c) = p.stroke.color {
                    strokes.push(c);
                }
            }
            egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
            _ => {}
        }
    }

    /// The Residuals tool (docked, or detached onto another monitor) draws S-04's plot: its
    /// series in the theme's series colours, in the same order, on the same `1e-N` log axis — not
    /// egui_plot's own palette and a "log10 residual" axis of its own.
    #[test]
    fn test_the_residuals_tool_uses_the_run_screens_series_colours_and_axis() {
        let ctx = egui::Context::default();
        crate::theme::install_style(&ctx);
        let series = |scale: f64| -> Vec<[f64; 2]> {
            (1..=60)
                .map(|i| [i as f64, scale * 10f64.powf(-(i as f64) / 15.0)])
                .collect()
        };
        let mut strokes = Vec::new();
        let mut texts = Vec::new();
        let mut visuals = None;
        for _ in 0..3 {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 500.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        visuals = Some(ui.visuals().clone());
                        residuals(
                            ui,
                            vec![("Ux", series(1.0)), ("p", series(0.1))],
                            "Iteration 60",
                        );
                    });
                },
            );
            strokes.clear();
            texts.clear();
            for clipped in &output.shapes {
                walk(&clipped.shape, &mut strokes, &mut texts);
            }
        }
        let visuals = visuals.unwrap();
        for i in 0..2 {
            let want = crate::theme::series_color(&visuals, i);
            assert!(
                strokes.contains(&want),
                "series {i} is drawn in {want:?}: {strokes:?}"
            );
        }
        assert!(
            texts.iter().any(|t| t.starts_with("1e-")),
            "the log axis reads 1e-N: {texts:?}"
        );
        assert!(!texts.iter().any(|t| t == "log10 residual"), "{texts:?}");
    }
}
