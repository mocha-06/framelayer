use crate::{Studio, grid::Arrangement};
use eframe::egui::{self, Color32, Rect, Ui, pos2, vec2};

impl Studio {
    pub fn grid_controls(&mut self, ui: &mut Ui) {
        let count = self.selected.len();
        if count < 2 || self.selecting_crop {
            return;
        }
        let enabled = self.can_switch();
        let grid = &mut self.desk.grid;
        ui.horizontal_wrapped(|ui| {
            if !enabled {
                ui.disable();
            }
            ui.label("配置");
            ui.selectable_value(&mut grid.mode, Arrangement::Overlay, "重ねる");
            ui.selectable_value(&mut grid.mode, Arrangement::Grid, "グリッド");
            if ui
                .add_enabled(
                    count >= 3,
                    egui::Button::new("グリッド＋ワイプ")
                        .selected(matches!(grid.mode, Arrangement::Hybrid(_))),
                )
                .clicked()
                && !matches!(grid.mode, Arrangement::Hybrid(_))
            {
                grid.mode = Arrangement::Hybrid(1);
            }
            if matches!(grid.mode, Arrangement::Hybrid(_)) && count == 4 {
                ui.separator();
                ui.selectable_value(&mut grid.mode, Arrangement::Hybrid(1), "ワイプ1枚");
                ui.selectable_value(&mut grid.mode, Arrangement::Hybrid(2), "ワイプ2枚");
            }
            let cells = grid.cells(count);
            if cells > 0 {
                ui.separator();

                for (axis, name) in ["左右", "上下"]
                    .into_iter()
                    .enumerate()
                    .take(if cells == 2 { 1 } else { 2 })
                {
                    ui.allocate_ui_with_layout(
                        vec2(210., 32.),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(name);
                            crate::studio_ui::filled_slider(
                                ui,
                                100.,
                                egui::Slider::new(&mut grid.ratios[axis], 15..=85),
                            )
                            .on_hover_text("ドラッグで分割比率を調整");
                            let n = grid.ratios[axis];
                            ui.label(format!("{n} : {}", 100 - n));
                        },
                    );
                }
                if ui.button("均等に戻す").clicked() {
                    grid.ratios = [50, 50];
                }
            }
        });
    }
}

pub struct Dividers {
    lines: Vec<Rect>,
}
impl Dividers {
    pub fn paint(ui: &Ui, canvas: Rect, cells: usize, ratios: [u32; 2]) -> Self {
        let mut lines = Vec::new();
        let x = canvas.left() + canvas.width() * ratios[0] as f32 / 100.;
        let y = canvas.top() + canvas.height() * ratios[1] as f32 / 100.;
        if cells >= 2 {
            lines.push(Rect::from_center_size(
                pos2(x, canvas.center().y),
                vec2(2., canvas.height()),
            ));
        }
        if cells >= 3 {
            let left = if cells == 3 { x } else { canvas.left() };
            lines.push(Rect::from_min_max(
                pos2(left, y - 1.),
                pos2(canvas.right(), y + 1.),
            ));
        }
        for (axis, line) in lines.iter().enumerate() {
            let color = Color32::from_rgb(117, 181, 255);
            ui.painter().rect_filled(*line, 0., color);
            let grip = if axis == 0 {
                vec2(7., 26.)
            } else {
                vec2(26., 7.)
            };
            ui.painter()
                .rect_filled(Rect::from_center_size(line.center(), grip), 3., color);
        }
        Self { lines }
    }

    pub fn hit(&self, p: egui::Pos2) -> Option<usize> {
        self.lines.iter().position(|r| r.expand(5.).contains(p))
    }
    pub fn ratio(axis: usize, canvas: Rect, p: egui::Pos2) -> u32 {
        (100. * (p - canvas.min)[axis] / canvas.size()[axis])
            .round()
            .clamp(15., 85.) as u32
    }
}
