use crate::{
    Mode, Studio,
    composition::MAX_SOURCES,
    grid_ui::Dividers,
    layout::{self, Layer},
};
use eframe::egui::{self, Color32, CursorIcon, Rect, Sense, StrokeKind, Ui, pos2, vec2};

pub struct Drag {
    origin: egui::Pos2,
    target: Rect,
    resize: bool,
    scale: f32,
}

fn handle(rect: Rect) -> Rect {
    Rect::from_center_size(rect.max, vec2(20., 20.))
}

impl Studio {
    pub fn remove_layer(&mut self, slot: usize) {
        self.desk.remove_slot(slot);
        let removed = self.selected.remove(slot);
        self.desk.grid.normalize(self.selected.len());
        for layer in &mut self.selected {
            if layer.depth > removed.depth {
                layer.depth -= 1;
            }
        }
        self.active = self.active.saturating_sub(usize::from(slot <= self.active));
        if slot == 0 || self.selected.len() == 1 {
            self.reset_layout();
        }
    }

    fn reset_layout(&mut self) {
        self.desk.grid.ratios = [50, 50];
        for (slot, l) in self.selected.iter_mut().enumerate() {
            *l = Layer {
                crop: l.crop,
                ..Layer::new(l.source, slot)
            };
        }
    }

    pub(super) fn swap_inputs(&mut self, a: usize, b: usize) {
        layout::swap_inputs(&mut self.selected, a, b);
        self.desk.swap_slots(a, b);
    }

    fn finish_reorder(&mut self, slot: usize) {
        self.active = slot;
        self.drag = None;
        if self.mode == Mode::Preview {
            self.textures.clear();
            self.command(self.preview_command(), "映像を並べ替え中");
        }
    }

    fn move_input(&mut self, from: usize, to: usize) {
        let mut slot = from;
        while slot != to {
            let next = if slot < to { slot + 1 } else { slot - 1 };
            self.swap_inputs(slot, next);
            slot = next;
        }
        self.finish_reorder(to);
    }

    pub fn layer_list(&mut self, ui: &mut Ui, editable: bool) {
        let enabled = self.pending.is_none()
            && !self.selecting_crop
            && !self.close_sent
            && !matches!(self.mode, Mode::Recording(_));
        let movable = enabled && self.selected.len() > 1;
        let mut rows = Vec::with_capacity(self.selected.len());
        let mut moving = None;
        let mut promote = None;
        let mut crop_slot = None;
        for (i, l) in self.selected.iter().enumerate() {
            let role = self.desk.grid.role(i, self.selected.len());
            let name = &self.sources[l.source].label;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                let main = i == 0;
                let tip = if main {
                    "現在のメイン"
                } else {
                    "メインにする"
                };
                let button = ui
                    .add_enabled(
                        enabled || main,
                        egui::Button::new("")
                            .frame(false)
                            .min_size(vec2(30., 32.))
                            .sense(if main { Sense::hover() } else { Sense::click() }),
                    )
                    .on_hover_text(tip);
                button.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled && !main, tip)
                });
                let ink = if main || button.hovered() {
                    ui.visuals().hyperlink_color
                } else {
                    ui.visuals().weak_text_color()
                };
                let screen = Rect::from_center_size(button.rect.center(), vec2(22., 17.));
                ui.painter()
                    .rect_stroke(screen, 3., (1.5, ink), StrokeKind::Inside);
                let inner = screen.shrink(3.);
                let fill = if main {
                    inner
                } else {
                    Rect::from_min_max(inner.max - vec2(8., 6.), inner.max)
                };
                ui.painter().rect_filled(fill, 1., ink);
                if !main && button.clicked() {
                    promote = Some(i);
                }
                let label = if l.crop.is_some() {
                    format!("範囲指定 · {name}")
                } else {
                    name.clone()
                };
                let width = ui.available_width() - 60.;
                let button = egui::Button::new("")
                    .selected(self.active == i)
                    .sense(if movable {
                        Sense::click_and_drag()
                    } else {
                        Sense::click()
                    })
                    .min_size(vec2(width, 32.));
                let row = ui.add_enabled(enabled, button).on_hover_text(name);
                rows.push(row.rect);
                if movable {
                    if row.dragged() || row.drag_stopped() {
                        moving = Some((i, row.drag_stopped()));
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    } else if row.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::Grab);
                    }
                }
                row.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        enabled,
                        format!("{role} {label}"),
                    )
                });
                let color = if enabled {
                    ui.visuals().text_color()
                } else {
                    ui.visuals().weak_text_color()
                };
                let grip = if self.selected.len() > 1 && row.rect.width() > 160. {
                    for x in [9., 13.] {
                        for y in [-5., 0., 5.] {
                            ui.painter().circle_filled(
                                row.rect.left_center() + vec2(x, y),
                                1.2,
                                ui.visuals().weak_text_color(),
                            );
                        }
                    }
                    14.
                } else {
                    0.
                };
                let start = row.rect.left_center() + vec2(8. + grip, 0.);
                ui.painter().text(
                    start,
                    egui::Align2::LEFT_CENTER,
                    role,
                    egui::FontId::proportional(14.),
                    color,
                );
                let text = egui::WidgetText::from(label).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    (row.rect.width() - 86. - grip).max(1.),
                    egui::TextStyle::Body,
                );
                ui.painter()
                    .galley(start + vec2(70., -text.size().y / 2.), text, color);
                if row.clicked() {
                    self.active = i;
                }
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::new("範囲").selected(l.crop.is_some()),
                    )
                    .on_hover_text("この映像の録画範囲を選択")
                    .clicked()
                {
                    crop_slot = Some(i);
                }
            });
        }
        if let Some((from, released)) = moving
            && let Some(pointer) = ui.input(|input| input.pointer.interact_pos())
            && ui.clip_rect().contains(pointer)
            && let Some(to) = rows.iter().position(|r| {
                r.expand2(vec2(0., ui.spacing().item_spacing.y / 2.))
                    .contains(pointer)
            })
            && from != to
        {
            let target = rows[to];
            let y = if from < to {
                target.bottom() + 2.
            } else {
                target.top() - 2.
            };
            ui.painter()
                .hline(target.x_range(), y, (3., ui.visuals().hyperlink_color));
            if released {
                self.move_input(from, to);
            }
        }
        if let Some(slot) = crop_slot {
            self.start_crop(slot);
        }
        if let Some(slot) = promote {
            self.swap_inputs(0, slot);
            self.finish_reorder(0);
        }
        if editable && !self.selected.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let current = self.selected[self.active];
                if self.sources[current.source].is_display
                    && ui
                        .add_enabled(
                            self.selected.len() < MAX_SOURCES,
                            egui::Button::new("画面を複製"),
                        )
                        .clicked()
                {
                    self.active = self.selected.len();
                    self.selected.push(Layer {
                        crop: current.crop,
                        ..Layer::new(current.source, self.active)
                    });
                }
                if ui.button("選択を削除").clicked() {
                    self.remove_layer(self.active);
                }
            });
        }
    }

    pub fn layer_controls(&mut self, ui: &mut Ui) {
        if !self.editable_scene() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let depth = self.selected[self.active].depth;
            let cells = self.desk.grid.cells(self.selected.len());
            ui.label(self.desk.grid.role(self.active, self.selected.len()));
            if self.active >= cells {
                if cells > 0 {
                    ui.label("倍率");
                    let layer = &mut self.selected[self.active];
                    let mut pct = (layer.scale * 100.).round() as u32;
                    crate::studio_ui::filled_slider(ui, 90., egui::Slider::new(&mut pct, 6..=100));
                    ui.add(egui::DragValue::new(&mut pct).range(6..=100).suffix("%"));
                    if pct != (layer.scale * 100.).round() as u32 {
                        layer.scale = pct as f32 / 100.;
                    }
                }
                let movable = &self.selected[cells..];
                let can_back = movable.iter().any(|l| l.depth < depth);
                let can_front = movable.iter().any(|l| l.depth > depth);
                if ui
                    .add_enabled(can_back, egui::Button::new("最背面へ"))
                    .clicked()
                {
                    layout::reorder(&mut self.selected, self.active, false);
                }
                if ui
                    .add_enabled(can_front, egui::Button::new("最前面へ"))
                    .clicked()
                {
                    layout::reorder(&mut self.selected, self.active, true);
                }
            }
            if ui.button("配置をリセット").clicked() {
                self.reset_layout();
            }
            ui.small(if self.active < cells {
                "境界線をドラッグして比率を変更"
            } else {
                "ドラッグで移動 ・ 右下の四角でサイズ変更"
            });
        });
    }

    fn editable_scene(&self) -> bool {
        self.mode == Mode::Preview
            && self.pending.is_none()
            && !self.close_sent
            && !self.selecting_crop
            && self.selected.len() > 1
    }

    pub fn paint_scene(&mut self, ui: &mut Ui, canvas: Rect, scale: f32) {
        ui.painter().rect_filled(canvas, 0., Color32::BLACK);
        let targets = if self.selecting_crop {
            vec![(0, canvas)]
        } else {
            self.scene_layout()
                .areas
                .into_iter()
                .map(|(slot, a)| {
                    (
                        slot,
                        Rect::from_min_size(
                            canvas.min + vec2(a.x as f32, a.y as f32) * scale,
                            vec2(a.width as f32, a.height as f32) * scale,
                        ),
                    )
                })
                .collect()
        };
        let cells = self.desk.grid.cells(self.selected.len());
        let mut dividers = None;
        for (order, &(slot, target)) in targets.iter().enumerate() {
            if let Some(Some(tex)) = self.textures.get(slot) {
                let mut image_rect = target;
                if !self.selecting_crop
                    && slot == 0
                    && self.selected[0].crop.is_some()
                    && !self.sources[self.selected[0].source].is_display
                {
                    ui.painter().rect_filled(target, 0., Color32::BLACK);
                    let ratio = target.size() / tex.size_vec2();
                    image_rect = Rect::from_center_size(
                        target.center(),
                        tex.size_vec2() * ratio.x.min(ratio.y),
                    );
                }
                ui.painter().image(
                    tex.id(),
                    image_rect,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            if self.editable_scene() && order + 1 == cells {
                dividers = Some(Dividers::paint(ui, canvas, cells, self.desk.grid.ratios));
            }
        }
        if !self.editable_scene() {
            self.desk.divider = None;
            self.drag = None;
            return;
        }
        let selected = |index| targets.iter().find(|(i, _)| *i == index).unwrap().1;
        let corner = if self.active >= cells {
            handle(selected(self.active))
        } else {
            Rect::NOTHING
        };
        let divider_at = |p| {
            if targets
                .iter()
                .any(|(slot, r)| *slot >= cells && r.contains(p))
            {
                return None;
            }
            dividers.as_ref()?.hit(p)
        };
        let response = ui.interact(
            canvas.union(corner),
            ui.id().with("scene"),
            Sense::click_and_drag(),
        );
        if let Some(p) = response.hover_pos() {
            ui.ctx().set_cursor_icon(if corner.contains(p) {
                CursorIcon::ResizeNwSe
            } else if let Some(axis) = divider_at(p) {
                if axis == 0 {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::ResizeVertical
                }
            } else if cells > 0
                && !targets
                    .iter()
                    .any(|(slot, r)| *slot >= cells && r.contains(p))
            {
                CursorIcon::Default
            } else {
                CursorIcon::Grab
            });
        }
        if (response.drag_started() || response.clicked())
            && let Some(origin) = ui
                .input(|i| i.pointer.press_origin())
                .or(response.interact_pointer_pos())
        {
            let resize = corner.contains(origin);
            self.drag = None;
            let hit = targets.iter().rev().find(|(_, r)| r.contains(origin));
            self.desk.divider = if resize { None } else { divider_at(origin) };
            if self.desk.divider.is_none() && (resize || hit.is_some()) {
                if !resize && let Some(&(slot, _)) = hit {
                    self.active = slot;
                }
                if self.active >= cells {
                    self.drag = Some(Drag {
                        origin,
                        target: selected(self.active),
                        resize,
                        scale: self.selected[self.active].scale,
                    });
                }
            }
        }
        if (response.dragged() || response.drag_stopped())
            && let Some(p) = response.interact_pointer_pos()
        {
            if let Some(axis) = self.desk.divider {
                self.desk.grid.ratios[axis] = Dividers::ratio(axis, canvas, p);
            } else if let Some(drag) = &self.drag {
                drag.apply(&mut self.selected[self.active], canvas, p);
            }
            ui.ctx().request_repaint();
        }
        if response.drag_stopped() || response.clicked() {
            self.drag = None;
            self.desk.divider = None;
        }
        if self.active < cells {
            return;
        }
        let rect = selected(self.active);
        let color = Color32::from_rgb(52, 186, 255);
        ui.painter()
            .rect_stroke(rect, 0., (2., color), StrokeKind::Inside);
        ui.painter().rect_filled(handle(rect).shrink(4.), 2., color);
        ui.painter().rect_stroke(
            handle(rect).shrink(4.),
            2.,
            (1., Color32::WHITE),
            StrokeKind::Inside,
        );
    }
}

impl Drag {
    fn apply(&self, layer: &mut Layer, canvas: Rect, p: egui::Pos2) {
        let delta = p - self.origin;
        let mut size = self.target.size();
        let mut offset = self.target.min - canvas.min;
        if self.resize {
            let ratio = 1. + delta.dot(size) / size.length_sq();
            layer.scale = (self.scale * ratio).clamp(0.06, 1.);
            size *= layer.scale / self.scale;
        } else {
            offset += delta;
        }
        let to = offset.min(canvas.size() - size).max(egui::Vec2::ZERO);
        layer.position = [to.x / canvas.width(), to.y / canvas.height()];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_uses_canvas_origin_and_resizes_inward_at_edges() {
        let canvas = Rect::from_min_size(pos2(30., 60.), vec2(800., 400.));
        let target = Rect::from_min_size(pos2(630., 360.), vec2(200., 100.));
        let mut layer = Layer::new(0, 1);
        let mut drag = Drag {
            origin: target.max,
            target,
            resize: true,
            scale: layer.scale,
        };
        drag.apply(&mut layer, canvas, target.max + target.size());
        assert_eq!(layer.scale, 0.5);
        assert_eq!(layer.position, [0.5, 0.5]);
        drag.resize = false;
        layer.scale = drag.scale;
        drag.apply(&mut layer, canvas, target.max - vec2(800., 100.));
        assert_eq!(layer.position, [0., 0.5]);
    }
}
