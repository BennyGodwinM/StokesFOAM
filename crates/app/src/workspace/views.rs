//! The workspace's own tool views — read-only views of data other screens own, so they can sit
//! in any stage's dock or on another monitor (Resolve-style: the residuals on a second screen
//! while the case is edited on the first) — and the rail a collapsed side panel is drawn as.

use super::tools;
use run_control::residual::ResidualSample;

/// Residuals: the running (or last) solver run's residual history, log scale, filling the panel.
/// Screen states: empty (no run yet) and populated, each said in text.
pub fn residuals(ui: &mut egui::Ui, samples: &[ResidualSample], status: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.strong("Residuals");
        if !status.is_empty() {
            ui.label(status);
        }
    });
    if samples.is_empty() {
        ui.label(
            "No residuals yet. Start a run on the Run & Monitor screen (F5) to plot them here.",
        );
        return;
    }
    let fields: std::collections::BTreeSet<&String> =
        samples.iter().flat_map(|s| s.fields.keys()).collect();
    egui_plot::Plot::new("workspace_residuals_plot")
        .height(ui.available_height().max(120.0))
        .x_axis_label("Iteration")
        .y_axis_label("log10 residual")
        .legend(egui_plot::Legend::default())
        .show(ui, |plot_ui| {
            for field in fields {
                let points: egui_plot::PlotPoints = samples
                    .iter()
                    .filter_map(|s| {
                        s.fields
                            .get(field)
                            .filter(|r| **r > 0.0)
                            .map(|r| [s.iteration as f64, r.log10()])
                    })
                    .collect();
                plot_ui.line(egui_plot::Line::new(points).name(field));
            }
        });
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
    let icon = spec.map_or("▸", |s| s.icon);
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
