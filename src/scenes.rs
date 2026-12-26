use crate::{Command, Mode, Studio, capture::AudioOptions, layout::Layer};
use eframe::egui::vec2;
use eframe::egui::{self, Ui};

const NAMES: [&str; 3] = ["シーン1", "シーン2", "シーン3"];

struct Preset {
    grid: crate::grid::Grid,
    layers: Vec<Layer>,
    active: usize,
    audio: bool,
    mixer: AudioOptions,
    monitor: Option<usize>,
}

#[derive(Default)]
pub struct Desk {
    pub grid: crate::grid::Grid,
    pub divider: Option<usize>,
    current: usize,
    names: [Option<String>; NAMES.len()],
    rename: Option<(usize, String)>,
    saved: [Option<Preset>; NAMES.len()],
    monitor: Option<usize>,
    pub comments: bool,
    pub settings: bool,
}

impl Desk {
    pub fn load_names(&mut self) {
        self.names = std::array::from_fn(crate::settings::scene_name);
    }
    fn name(&self, index: usize) -> &str {
        self.names[index].as_deref().unwrap_or(NAMES[index])
    }
    fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some((slot, draft)) = &mut self.rename else {
            return;
        };
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        egui::Window::new("シーン名を変更")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(draft)
                        .hint_text(NAMES[*slot])
                        .desired_width(280.),
                );
                ui.small("空欄で保存すると初期名に戻ります");
                ui.horizontal(|ui| {
                    save = ui.button("保存").clicked()
                        || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    cancel = ui.button("キャンセル").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
        if save && !cancel && open {
            let name = draft.trim();
            crate::settings::save_scene_name(*slot, name);
            self.names[*slot] = (!name.is_empty()).then(|| name.to_owned());
        }
        if save || cancel || !open {
            self.rename = None;
        }
    }
    pub fn reset_sources(&mut self) {
        self.grid = Default::default();
        self.saved = Default::default();
        self.monitor = None;
    }
    pub fn remove_slot(&mut self, slot: usize) {
        self.monitor = self.monitor.and_then(|i| match i.cmp(&slot) {
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(i - 1),
            std::cmp::Ordering::Less => Some(i),
        });
    }
    pub fn swap_slots(&mut self, a: usize, b: usize) {
        self.monitor = self.monitor.map(|i| {
            if i == a {
                b
            } else if i == b {
                a
            } else {
                i
            }
        });
    }
}

impl Studio {
    pub(super) fn can_switch(&self) -> bool {
        self.pending.is_none()
            && !self.close_sent
            && !self.selecting_crop
            && !matches!(self.mode, Mode::Recording(_))
    }

    fn switch_scene(&mut self, next: usize) {
        if !self.can_switch() || self.desk.current == next {
            return;
        }
        self.desk.saved[self.desk.current] = Some(Preset {
            grid: self.desk.grid,
            layers: self.selected.clone(),
            active: self.active,
            audio: self.audio,
            mixer: self.mixer.clone(),
            monitor: self.desk.monitor,
        });
        self.desk.current = next;
        self.drag = None;
        // An unused slot starts as a copy of the current scene.
        if let Some(saved) = self.desk.saved[next].take() {
            self.desk.grid = saved.grid;
            self.selected = saved.layers;
            self.active = saved.active;
            self.audio = saved.audio;
            self.mixer = saved.mixer;
            self.desk.monitor = saved.monitor;
        }
        if self.mode == Mode::Preview {
            self.textures.clear();
            let cmd = if self.selected.is_empty() {
                Command::Stop
            } else {
                self.preview_command()
            };
            self.command(cmd, "シーン切替中");
        }
    }

    pub fn scene_strip(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            let wide = ui.available_width() > 665.;
            let width = if wide {
                158.
            } else {
                ((ui.available_width() - 150.) / 3.).max(75.)
            };
            ui.label(egui::RichText::new("シーン").strong());
            for i in 0..NAMES.len() {
                let name = self.desk.name(i);
                let current = self.desk.current == i;
                let hint = if current {
                    "現在のシーン"
                } else if self.desk.saved[i].is_none() {
                    "現在の配置と音量をコピーして開始"
                } else {
                    "配置と音量を復元"
                };
                let response = ui
                    .add_enabled(
                        self.can_switch(),
                        egui::Button::new("")
                            .min_size(vec2(width, 32.))
                            .selected(current),
                    )
                    .on_hover_text(format!("{name} · {hint}"));
                if wide {
                    let start = response.rect.left_center() + vec2(9., 0.);
                    let thumb = egui::Rect::from_center_size(start + vec2(17., 0.), vec2(34., 20.));
                    let colors = [
                        egui::Color32::from_rgb(68, 104, 178),
                        egui::Color32::from_rgb(109, 89, 165),
                        egui::Color32::from_rgb(36, 120, 119),
                    ];
                    ui.painter().rect_filled(thumb, 3., colors[i]);
                    let (layers, grid) = if !current && let Some(saved) = &self.desk.saved[i] {
                        (&saved.layers, saved.grid)
                    } else {
                        (&self.selected, self.desk.grid)
                    };
                    let cells = grid.cells(layers.len());
                    for (slot, layer) in layers.iter().enumerate().skip(1) {
                        let r = if slot < cells {
                            grid.fit(slot, cells, [340, 200], [340, 200])
                        } else {
                            layer.region([340, 200], [340, 200])
                        };
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                thumb.min + vec2(r.x as f32, r.y as f32) / 10.,
                                vec2(r.width as f32, r.height as f32) / 10.,
                            ),
                            1.,
                            egui::Color32::WHITE,
                        );
                    }
                }
                let offset = if wide { 52. } else { 7. };
                let text = egui::WidgetText::from(name).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    width - offset - 5.,
                    egui::TextStyle::Button,
                );
                ui.painter().galley(
                    response.rect.left_center() + vec2(offset, -text.size().y / 2.),
                    text,
                    ui.visuals().text_color(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Button,
                        self.can_switch(),
                        current,
                        name,
                    )
                });
                if response.clicked() {
                    self.switch_scene(i);
                }
            }
            if ui
                .add_enabled(self.can_switch(), egui::Button::new("名前変更"))
                .clicked()
            {
                let slot = self.desk.current;
                self.desk.rename = Some((slot, self.desk.name(slot).to_owned()));
            }
        });
        self.desk.rename_dialog(ui.ctx());
    }

    pub fn comment_monitor(&mut self, ui: &mut Ui, height: f32) {
        ui.label(egui::RichText::new("コメント確認").strong());
        let label = |slot: usize| {
            let role = self.desk.grid.role(slot, self.selected.len());
            format!(
                "{role} · {}",
                self.sources[self.selected[slot].source].label
            )
        };
        egui::ComboBox::from_id_salt("comment-source")
            .width(ui.available_width())
            .truncate()
            .selected_text(
                self.desk
                    .monitor
                    .map_or_else(|| "映像ソースを選択".into(), label),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.desk.monitor, None, "未選択");
                for slot in 0..self.selected.len() {
                    ui.selectable_value(&mut self.desk.monitor, Some(slot), label(slot));
                }
            });
        ui.small("映像ソースは録画にも含まれます。");
        if self.pending.is_none()
            && !self.selecting_crop
            && self.mode != Mode::Idle
            && let Some(slot) = self.desk.monitor
            && let Some(Some(tex)) = self.textures.get(slot)
        {
            let size = tex.size_vec2();
            let width = ui.available_width();
            egui::ScrollArea::both()
                .id_salt("comment-scroll")
                .max_height((height - 100.).max(90.))
                .show(ui, |ui| {
                    let scale = (width / size.x).max(1.);
                    ui.image((tex.id(), size * scale));
                });
        } else {
            ui.add_space(4.);
            ui.label("チャット用の映像を選ぶと、プレビュー中にここで確認できます。");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine::VideoSource, resolution::Resolution, settings::Settings};

    fn studio(ctx: &egui::Context) -> Studio {
        let mut app = Studio::new(
            ctx,
            Settings {
                theme: egui::Theme::Dark,
                fps: 60,
                resolution: Resolution::FullHd,
            },
        );
        for i in 0..2 {
            app.sources.push(VideoSource {
                label: format!("test {i}"),
                size: [1920, 1080],
                is_display: false,
                display_pixels: None,
            });
            app.selected.push(Layer::new(i, i));
        }
        app
    }

    #[test]
    fn switching_keeps_layers_audio_and_monitor_separate() {
        let mut app = studio(&egui::Context::default());
        app.desk.monitor = Some(1);
        app.mixer.apps.push((11, 40));
        app.mixer.microphone = Some(87);
        app.selected[1].position = [0.1, 0.2];
        let game = app.selected.clone();
        app.switch_scene(1);
        assert_eq!(app.selected, game);
        app.mixer.apps[0].1 = 10;
        app.mixer.microphone = None;
        app.swap_inputs(0, 1);
        app.switch_scene(2);
        app.remove_layer(0);
        assert_eq!(app.desk.monitor, None);
        app.switch_scene(0);
        assert_eq!(app.selected, game);
        assert_eq!(app.desk.monitor, Some(1));
        assert_eq!(app.mixer.microphone, Some(87));
        assert_eq!(app.mixer.apps[0].1, 40);
        app.switch_scene(1);
        assert_eq!(app.desk.monitor, Some(0));
        assert_eq!(app.selected[0].source, 1);
        assert_eq!(app.mixer.apps[0].1, 10);
        assert_eq!(app.mixer.microphone, None);
        app.desk.reset_sources();
        assert!(app.desk.saved.iter().all(Option::is_none));
        assert_eq!(app.desk.monitor, None);
    }

    #[test]
    fn preview_reconnects_but_recording_and_crop_lock_scene_changes() {
        let mut app = studio(&egui::Context::default());
        let (tx, rx) = std::sync::mpsc::channel();
        app.commands = tx;
        app.mode = Mode::Recording(std::time::Instant::now());
        app.switch_scene(1);
        app.mode = Mode::Preview;
        app.selecting_crop = true;
        app.switch_scene(2);
        assert_eq!(app.desk.current, 0);
        assert!(rx.try_recv().is_err());
        app.selecting_crop = false;
        app.switch_scene(1);
        assert!(matches!(rx.try_recv(),Ok(Command::Preview{layers,..}) if layers==app.selected));
        app.switch_scene(2);
        assert_eq!(app.desk.current, 1);
    }

    #[test]
    fn desk_renders_and_clicks_with_synthetic_preview() {
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let ctx = egui::Context::default();
            let mut app = studio(&ctx);
            ctx.set_theme(theme);
            let (tx, rx) = std::sync::mpsc::channel();
            app.commands = tx;
            app.mode = Mode::Preview;
            app.desk.comments = true;
            app.desk.monitor = Some(1);
            app.audio_apps.push((10, "Voice".into()));
            app.mixer.apps.push((10, 70));
            app.mixer.microphone = Some(80);
            for color in [egui::Color32::BLUE, egui::Color32::RED] {
                app.textures.push(Some(ctx.load_texture(
                    "test",
                    egui::ColorImage::new([160, 90], color),
                    Default::default(),
                )));
            }
            let mut paint = |events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(1140., 730.),
                        )),
                        ..Default::default()
                    },
                    |ctx| app.workspace(ctx),
                )
            };
            let _ = paint(vec![]);
            let out = paint(vec![]);
            let center = |label: &str| {
                out.shapes
                    .iter()
                    .find_map(|shape| {
                        if let egui::Shape::Text(t) = &shape.shape
                            && t.galley.text() == label
                        {
                            let pos = t.pos + t.galley.size() / 2.;
                            assert!(shape.clip_rect.contains(pos), "{label}");
                            return Some(pos);
                        }
                        None
                    })
                    .unwrap_or_else(|| panic!("missing {label}"))
            };
            let pos = center("シーン2");
            assert!(pos.y < center("録画開始").y);
            assert!(center("映像ソース").x < center("音声ミキサー").x);
            assert!(center("コメント確認").x > 760.);
            for pressed in [true, false] {
                let _ = paint(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
            assert_eq!(app.desk.current, 1);
            assert!(matches!(rx.try_recv(), Ok(Command::Preview { .. })));
        }
    }

    #[test]
    fn scene_names_are_independent_of_source_refresh() {
        let mut desk = Desk::default();
        assert_eq!(desk.name(0), "シーン1");
        desk.names[1] = Some("切り抜き用".into());
        desk.reset_sources();
        assert_eq!(desk.name(1), "切り抜き用");
        assert_eq!(desk.name(2), "シーン3");
    }

    #[test]
    fn grid_buttons_switch_wipe_count_and_lock_while_recording() {
        use crate::grid::Arrangement;
        let ctx = egui::Context::default();
        let mut app = studio(&ctx);
        app.selected.extend([Layer::new(0, 2), Layer::new(1, 3)]);
        let click = |app: &mut Studio, label: &str| {
            let mut paint = |events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(1140., 730.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| app.grid_controls(ui));
                    },
                )
            };
            let _ = paint(vec![]);
            let out = paint(vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape
                        && t.galley.text() == label
                    {
                        let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                        assert!(s.clip_rect.contains_rect(rect));
                        return Some(rect.center());
                    }
                    None
                })
                .unwrap();
            for pressed in [true, false] {
                let _ = paint(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
        };
        click(&mut app, "グリッド");
        assert_eq!(app.desk.grid.mode, Arrangement::Grid);
        click(&mut app, "グリッド＋ワイプ");
        assert_eq!(app.desk.grid.mode, Arrangement::Hybrid(1));
        click(&mut app, "ワイプ2枚");
        assert_eq!(app.desk.grid.mode, Arrangement::Hybrid(2));
        app.mode = Mode::Recording(std::time::Instant::now());
        click(&mut app, "重ねる");
        assert_eq!(app.desk.grid.mode, Arrangement::Hybrid(2));
    }

    #[test]
    fn hybrid_preserves_two_insets_across_scenes_and_handles_removals() {
        use crate::grid::{Arrangement, Grid};
        let mut app = studio(&egui::Context::default());
        app.selected.extend([Layer::new(0, 2), Layer::new(1, 3)]);
        let grid = Grid {
            mode: Arrangement::Hybrid(2),
            ratios: [67, 51],
        };
        app.desk.grid = grid;
        assert_eq!(grid.role(1, 4), "枠 2");
        assert_eq!(grid.role(2, 4), "ワイプ 1");
        assert_eq!(grid.role(3, 4), "ワイプ 2");
        app.switch_scene(1);
        app.remove_layer(3);
        assert_eq!(app.desk.grid.mode, Arrangement::Hybrid(1));
        app.remove_layer(2);
        assert_eq!(app.desk.grid.mode, Arrangement::Grid);
        app.remove_layer(1);
        assert_eq!(app.desk.grid.mode, Arrangement::Overlay);
        app.switch_scene(0);
        assert_eq!(app.desk.grid, grid);
        assert_eq!(app.selected.len(), 4);
    }

    #[test]
    fn preview_divider_and_insets_drag_independently_and_lock_during_recording() {
        use crate::grid::Arrangement;
        use egui::{Event, PointerButton, Rect, pos2};
        let ctx = egui::Context::default();
        let mut app = studio(&ctx);
        app.selected.extend([Layer::new(0, 2), Layer::new(1, 3)]);
        app.desk.grid.mode = Arrangement::Hybrid(2);
        app.mode = Mode::Preview;
        let canvas = Rect::from_min_size(pos2(20., 20.), vec2(800., 450.));
        let drag = |app: &mut Studio, start, end| {
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for events in [
                vec![],
                vec![Event::PointerMoved(start)],
                vec![button(start, true)],
                vec![Event::PointerMoved(end)],
                vec![button(end, false)],
            ] {
                let _ = ctx.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| app.paint_scene(ui, canvas, 800. / 1920.));
                    },
                );
            }
        };
        let initial = app.selected.clone();
        drag(&mut app, pos2(420., 220.), pos2(500., 220.));
        assert_eq!(app.desk.grid.ratios, [60, 50]);
        assert_eq!(initial, app.selected);
        drag(&mut app, pos2(670., 260.), pos2(220., 260.));
        assert_eq!(app.active, 2);
        assert_ne!(app.selected[2], initial[2]);
        assert_eq!(app.selected[3], initial[3]);
        let moved = app.selected[2];
        drag(&mut app, pos2(670., 130.), pos2(300., 130.));
        assert_eq!(app.active, 3);
        assert_ne!(app.selected[3], initial[3]);
        assert_eq!(app.selected[2], moved);
        app.mode = Mode::Recording(std::time::Instant::now());
        drag(&mut app, pos2(500., 220.), pos2(300., 220.));
        assert_eq!(app.desk.grid.ratios, [60, 50]);
    }

    #[test]
    fn source_row_drag_inserts_and_tracks_the_monitored_crop() {
        let ctx = egui::Context::default();
        let mut app = studio(&ctx);
        app.selected.push(Layer::new(0, 2));
        let crop = crate::crop::Crop::between([0.2, 0.2], [0.7, 0.8]);
        app.selected[2].crop = crop;
        app.desk.monitor = Some(2);
        let original = app.selected.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        app.commands = tx;
        fn drag(ctx: &egui::Context, app: &mut Studio, from: usize, to: Option<usize>) {
            let mut paint = |events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(600., 400.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| app.layer_list(ui, false));
                    },
                )
            };
            let _ = paint(vec![]);
            let output = paint(vec![]);
            let rows: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(t) = &shape.shape
                        && (t.galley.text() == "メイン" || t.galley.text().starts_with("ワイプ "))
                    {
                        return Some(t.pos + vec2(12., 8.));
                    }
                    None
                })
                .collect();
            let start = rows[from];
            let end = to.map_or(egui::pos2(250., 300.), |i| rows[i]);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let _ = paint(vec![egui::Event::PointerMoved(start)]);
            let _ = paint(vec![button(start, true)]);
            let _ = paint(vec![egui::Event::PointerMoved(end)]);
            let _ = paint(vec![button(end, false)]);
        }
        drag(&ctx, &mut app, 2, None);
        assert_eq!(app.selected, original);
        drag(&ctx, &mut app, 2, Some(0));
        assert_eq!(app.selected[0].crop, crop);
        assert_eq!(app.selected[0].scale, 1.);
        assert_eq!(app.selected[1].source, 0);
        assert_eq!(app.selected[2].source, 1);
        assert_eq!(app.desk.monitor, Some(0));
        assert!(rx.try_recv().is_err());
        app.mode = Mode::Recording(std::time::Instant::now());
        drag(&ctx, &mut app, 0, Some(2));
        assert_eq!(app.selected[0].crop, crop);
        app.mode = Mode::Preview;
        drag(&ctx, &mut app, 0, Some(2));
        assert_eq!(app.selected, original);
        assert_eq!(app.desk.monitor, Some(2));
        assert_eq!(app.active, 2);
        assert!(matches!(rx.try_recv(),Ok(Command::Preview{layers,..}) if layers==original));
        assert!(rx.try_recv().is_err());
    }
}
