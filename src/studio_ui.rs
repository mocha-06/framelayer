use crate::{Command, Mode, Studio};
use crate::{
    capture::CaptureOptions,
    composition,
    crop::{self, Crop, CropKind},
    layout::{Layer, Layout as SceneLayout},
    resolution::Resolution,
};
use eframe::egui::{
    self, Align, Align2, Color32, FontFamily, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, TextStyle, Ui, Vec2, pos2, vec2,
};
use std::time::Duration;

const BLUE: Color32 = Color32::from_rgb(56, 69, 205);
const RED: Color32 = Color32::from_rgb(175, 45, 59);
const WHITE: Color32 = Color32::WHITE;

struct Palette {
    paper: Color32,
    surface: Color32,
    ink: Color32,
    secondary: Color32,
    line: Color32,
    accent: Color32,
    accent_bg: Color32,
    success: Color32,
    success_bg: Color32,
    error: Color32,
    error_bg: Color32,
}

impl Palette {
    fn new(dark: bool) -> Self {
        let rgb = Color32::from_rgb;
        if dark {
            Self {
                paper: rgb(18, 20, 25),
                surface: rgb(28, 31, 38),
                ink: rgb(241, 244, 254),
                secondary: rgb(189, 198, 220),
                line: rgb(56, 62, 74),
                accent: rgb(171, 184, 255),
                accent_bg: rgb(48, 56, 92),
                success: rgb(127, 229, 192),
                success_bg: rgb(28, 64, 57),
                error: rgb(255, 174, 179),
                error_bg: rgb(78, 40, 53),
            }
        } else {
            Self {
                paper: rgb(246, 247, 251),
                surface: WHITE,
                ink: rgb(24, 30, 48),
                secondary: rgb(77, 87, 109),
                line: rgb(215, 220, 232),
                accent: BLUE,
                accent_bg: rgb(236, 239, 255),
                success: rgb(14, 98, 76),
                success_bg: rgb(225, 246, 236),
                error: RED,
                error_bg: rgb(255, 234, 235),
            }
        }
    }

    fn for_ui(ui: &Ui) -> Self {
        Self::new(ui.visuals().dark_mode)
    }
}

fn display_font() -> FontFamily {
    FontFamily::Name("studio-heading".into())
}

pub(super) fn install(ctx: &egui::Context, theme: egui::Theme) {
    let mut fonts = egui::FontDefinitions::default();
    let mut headings = fonts.families[&FontFamily::Proportional].clone();
    for (name, file) in [
        (
            "hiragino-body",
            "/System/Library/Fonts/ヒラギノ角ゴシック W4.ttc",
        ),
        (
            "hiragino-heading",
            "/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc",
        ),
    ] {
        if let Ok(bytes) = std::fs::read(file) {
            fonts.font_data.insert(
                name.into(),
                egui::FontData::from_owned(bytes)
                    .tweak(egui::FontTweak {
                        // Center Hiragino's visible glyphs without moving the line or hit box.
                        y_offset_factor: 0.22,
                        ..Default::default()
                    })
                    .into(),
            );
            if name == "hiragino-body" {
                fonts
                    .families
                    .get_mut(&FontFamily::Proportional)
                    .unwrap()
                    .insert(0, name.into());
                headings.push(name.into());
            } else {
                headings.insert(0, name.into());
            }
        }
    }
    fonts.families.insert(display_font(), headings);
    ctx.set_fonts(fonts);
    ctx.set_theme(theme);
    ctx.all_styles_mut(|s| {
        let p = Palette::new(s.visuals.dark_mode);
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(16.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(16.));
        s.text_styles
            .insert(TextStyle::Small, FontId::proportional(14.));
        s.spacing.item_spacing = vec2(10., 8.);
        s.spacing.button_padding = vec2(10., 6.);
        s.spacing.interact_size.y = 32.;
        s.visuals.panel_fill = p.paper;
        s.visuals.window_fill = p.surface;
        s.visuals.extreme_bg_color = p.surface;
        s.visuals.override_text_color = Some(p.ink);
        s.visuals.hyperlink_color = p.accent;
        s.visuals.selection.bg_fill = p.accent_bg;
        s.visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
        let w = &mut s.visuals.widgets;
        for (state, fill, border) in [
            (&mut w.inactive, p.surface, p.line),
            (&mut w.hovered, p.accent_bg, p.accent),
            (&mut w.active, p.accent_bg, p.accent),
            (&mut w.open, p.accent_bg, p.accent),
        ] {
            state.corner_radius = 8.into();
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0_f32, border);
            state.fg_stroke = Stroke::new(1.5_f32, p.ink);
            state.expansion = 0.;
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line);
        w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.ink);
    });
}

fn heading(label: &str, size: f32) -> RichText {
    RichText::new(label).font(FontId::new(size, display_font()))
}

fn card(ui: &Ui) -> Frame {
    let p = Palette::for_ui(ui);
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.line))
        .corner_radius(10)
        .inner_margin(15)
}

#[derive(Clone, Copy)]
enum Icon {
    Layers,
    Screen,
    Settings,
    File,
    Clock,
}

fn icon(painter: &egui::Painter, center: Pos2, kind: Icon, size: f32, color: Color32) {
    let p = |x: f32, y: f32| center + vec2(x - 12., y - 12.) * (size / 24.);
    let line = Stroke::new((size / 13.).clamp(1.4, 2.8), color);
    let rect = |x, y, r, b| Rect::from_min_max(p(x, y), p(r, b));
    match kind {
        Icon::Layers => {
            painter.rect_stroke(rect(7., 2., 22., 15.), 2., line, StrokeKind::Inside);
            painter.line_segment([p(3., 9.), p(3., 20.)], line);
            painter.line_segment([p(3., 20.), p(16., 20.)], line);
        }
        Icon::Screen => {
            painter.rect_stroke(rect(2., 3., 22., 17.), 3., line, StrokeKind::Inside);
            painter.line_segment([p(12., 17.), p(12., 21.)], line);
            painter.line_segment([p(7., 21.), p(17., 21.)], line);
        }
        Icon::Settings => {
            for (x, y) in [(5., 9.), (12., 16.), (19., 7.)] {
                painter.line_segment([p(x, 3.), p(x, 21.)], line);
                painter.circle_filled(p(x, y), size * 0.12, color);
            }
        }
        Icon::File => {
            painter.rect_stroke(rect(4., 2., 20., 22.), 3., line, StrokeKind::Inside);
            for y in [10., 15.] {
                painter.line_segment([p(8., y), p(16., y)], line);
            }
        }
        Icon::Clock => {
            painter.circle_stroke(center, size * 0.41, line);
            painter.line_segment([p(12., 6.), center], line);
            painter.line_segment([center, p(16., 14.)], line);
        }
    }
}

fn mark(ui: &mut Ui, kind: Icon, size: f32, tile: Color32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(rect, (size * 0.28) as u8, tile);
    icon(ui.painter(), rect.center(), kind, size * 0.64, color);
}

fn card_title(ui: &mut Ui, text: &str, kind: Icon) {
    ui.horizontal(|ui| {
        let p = Palette::for_ui(ui);
        let (r, _) = ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
        icon(ui.painter(), r.center(), kind, 20., p.secondary);
        ui.label(heading(text, 18.));
    });
}

fn rule(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter().hline(
        r.x_range(),
        r.center().y,
        Stroke::new(1.0_f32, Palette::for_ui(ui).line),
    );
}

fn switch(ui: &mut Ui, label: &str, value: &mut bool, editable: bool) {
    let p = Palette::for_ui(ui);
    let (r, mut response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 32.),
        if editable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if editable && response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, editable, *value, label)
    });
    if editable {
        response
            .clone()
            .on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(16.),
        if editable { p.ink } else { p.secondary },
    );
    let track = Rect::from_center_size(r.right_center() - vec2(20., 0.), vec2(40., 24.));
    let fill = match (*value, editable) {
        (true, true) => BLUE,
        (true, false) => Color32::from_rgb(108, 120, 164),
        (false, _) => Color32::from_rgb(111, 122, 144),
    };
    ui.painter().rect_filled(track, 12., fill);
    ui.painter().circle_filled(
        pos2(
            if *value {
                track.right() - 12.
            } else {
                track.left() + 12.
            },
            track.center().y,
        ),
        9.,
        WHITE,
    );
    if response.has_focus() || (editable && response.hovered()) {
        ui.painter().rect_stroke(
            track.expand(2.),
            14.,
            Stroke::new(1.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
}

fn multi_picker(ui: &mut Ui, key: &str, label: &str, contents: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(key);
    let mut open = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    let button = ui.add_sized(
        [ui.available_width(), 32.],
        egui::Button::new(label).selected(open),
    );
    if button.clicked() {
        open = !open;
    }
    let center = button.rect.right_center() - vec2(18., 0.);
    let dy = if open { -3. } else { 3. };
    ui.painter().add(egui::Shape::line(
        vec![
            center + vec2(-5., -dy),
            center + vec2(0., dy),
            center + vec2(5., -dy),
        ],
        Stroke::new(1.8_f32, ui.visuals().text_color()),
    ));
    if open {
        let p = Palette::for_ui(ui);
        let list = Frame::new()
            .fill(p.paper)
            .stroke((1., p.line))
            .corner_radius(6)
            .inner_margin(6)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.;
                ui.spacing_mut().icon_width = 18.;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let widgets = &mut ui.visuals_mut().widgets;
                for state in [
                    &mut widgets.inactive,
                    &mut widgets.hovered,
                    &mut widgets.active,
                    &mut widgets.open,
                ] {
                    state.corner_radius = 2.into();
                    state.bg_stroke = Stroke::new(1.3_f32, p.secondary);
                    state.fg_stroke = Stroke::new(2_f32, p.accent);
                }
                // Reserve rows independently of how much space remains in this column.
                let gap = ui.spacing().item_spacing.y;
                let row = ui.spacing().interact_size.y + gap;
                let rows = ((ui.clip_rect().height() - 76.) / row)
                    .floor()
                    .clamp(3., 8.);
                let height = rows * row - gap;
                egui::ScrollArea::vertical()
                    .id_salt(id)
                    .auto_shrink([false, true])
                    .min_scrolled_height(height)
                    .max_height(height)
                    .show(ui, contents);
            })
            .response;
        if button.clicked() {
            ui.scroll_to_rect_animation(
                button.rect.union(list.rect),
                None,
                egui::style::ScrollAnimation::none(),
            );
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape))
            || (list.clicked_elsewhere() && button.clicked_elsewhere())
        {
            open = false;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, open));
}

fn volume_row(ui: &mut Ui, label: &str, gain: &mut u8) {
    ui.horizontal(|ui| {
        let w = (ui.available_width() * 0.24).min(135.);
        ui.allocate_ui_with_layout(vec2(w, 32.), Layout::left_to_right(Align::Center), |ui| {
            ui.add(egui::Label::new(label).truncate())
                .on_hover_text(label);
        });
        volume_control(ui, gain);
    });
}

pub(super) fn filled_slider(ui: &mut Ui, width: f32, slider: egui::Slider<'_>) -> egui::Response {
    ui.scope(|ui| {
        let dark = ui.visuals().dark_mode;
        let style = ui.style_mut();
        style.spacing.slider_width = width.max(60.);
        style.spacing.slider_rail_height = 8.;
        style.spacing.interact_size.y = 23.;
        let visuals = &mut style.visuals;
        visuals.widgets.inactive.bg_fill = if dark {
            Color32::from_rgb(91, 104, 124)
        } else {
            Color32::from_rgb(172, 183, 201)
        };
        visuals.widgets.inactive.corner_radius = 4.into();
        visuals.selection.bg_fill = if dark {
            Color32::from_rgb(87, 157, 255)
        } else {
            BLUE
        };
        ui.add(slider.show_value(false).trailing_fill(true))
    })
    .inner
}

fn volume_control(ui: &mut Ui, gain: &mut u8) -> Rect {
    ui.horizontal(|ui| {
        let field = 66.;
        let width = ui.available_width() - field - ui.spacing().item_spacing.x;
        let bar = filled_slider(ui, width, egui::Slider::new(gain, 0..=100))
            .on_hover_text("ドラッグで音量を調整")
            .rect;
        ui.add_sized(
            [field, 30.],
            egui::DragValue::new(gain).range(0..=100).suffix("%"),
        )
        .on_hover_text("クリックで音量を入力");
        bar
    })
    .inner
}

fn standby(ui: &Ui, rect: Rect, waiting: bool, hint: &str) {
    let painter = ui.painter_at(rect);
    let p = Palette::for_ui(ui);
    painter.rect_filled(rect, 6., p.paper);
    let center = rect.center();
    icon(
        &painter,
        center - vec2(0., 32.),
        Icon::Screen,
        32.,
        p.secondary,
    );
    painter.text(
        center + vec2(0., 6.),
        Align2::CENTER_CENTER,
        if waiting {
            "映像に接続中"
        } else {
            "プレビュー待機中"
        },
        FontId::new(19., display_font()),
        p.ink,
    );
    painter.text(
        center + vec2(0., 35.),
        Align2::CENTER_CENTER,
        hint,
        FontId::proportional(15.),
        p.secondary,
    );
}

impl Studio {
    fn main_source(&self) -> Option<&crate::engine::VideoSource> {
        self.sources.get(self.selected.first()?.source)
    }

    fn active_source(&self) -> Option<&crate::engine::VideoSource> {
        self.sources.get(self.selected.get(self.active)?.source)
    }

    pub fn scene_layout(&self) -> SceneLayout {
        SceneLayout::new(
            self.output_size().unwrap_or([2, 2]),
            &self.selected,
            self.desk.grid,
            |id| self.sources[id].size,
        )
    }

    fn output_size(&self) -> Option<[u32; 2]> {
        let size = self.main_source()?.size;
        if self.selecting_crop {
            return Some(Resolution::Auto.output_size(self.active_source()?.size));
        }
        Some(composition::canvas(
            self.settings.resolution,
            crop::source_size(self.selected[0].crop, size),
            self.selected.len(),
        ))
    }

    pub(super) fn preview_command(&self) -> Command {
        Command::Preview {
            layers: if self.selecting_crop {
                vec![Layer::new(self.selected[self.active].source, 0)]
            } else {
                self.selected.clone()
            },
            options: CaptureOptions {
                rehearsal: self.rehearsal && !self.selecting_crop,
                audio: !self.selecting_crop && self.audio && self.mixer.apps.is_empty(),
                cursor: !self.selecting_crop && self.cursor,
                fps: if self.selecting_crop || self.rehearsal {
                    crate::rehearsal::FPS
                } else {
                    self.settings.fps
                },
                resolution: if self.selecting_crop {
                    Resolution::Auto
                } else {
                    self.settings.resolution
                },
                crop: None,
            },
            audio: if self.selecting_crop {
                Default::default()
            } else {
                self.mixer.clone()
            },
        }
    }

    fn select_crop_on_canvas(&mut self, ui: &mut Ui, canvas: Rect) {
        let point = |[x, y]: [f32; 2]| canvas.min + vec2(x * canvas.width(), y * canvas.height());
        let rect_for = |range: Crop| Rect::from_min_max(point(range.min), point(range.max));
        if self.pending.is_none() {
            if let Some(range) = self.draft_crop
                && range.kind != CropKind::Free
            {
                let drag = ui.interact(
                    rect_for(range),
                    ui.id().with("move-fixed-crop"),
                    Sense::drag(),
                );
                if drag.drag_started() {
                    self.crop_drag_center = Some(range.center());
                }
                if (drag.dragged() || drag.drag_stopped())
                    && let Some(center) = self.crop_drag_center
                    && let Some(origin) = ui.input(|input| input.pointer.press_origin())
                    && let Some(pos) = drag.interact_pointer_pos()
                    && let Some(pixels) = self.crop_pixels()
                {
                    let delta = (pos - origin) / canvas.size();
                    self.draft_crop = Crop::framed(
                        [center[0] + delta.x, center[1] + delta.y],
                        pixels,
                        range.kind,
                    );
                }
                if drag.drag_stopped() {
                    self.crop_drag_center = None;
                }
                let cursor = if drag.dragged() {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                };
                drag.on_hover_cursor(cursor);
            } else {
                let drag = ui
                    .interact(canvas, ui.id().with("draw-crop"), Sense::drag())
                    .on_hover_cursor(egui::CursorIcon::Crosshair);
                if (drag.dragged() || drag.drag_stopped())
                    && let Some(end) = drag.interact_pointer_pos()
                    && let Some(start) = ui.input(|input| input.pointer.press_origin())
                {
                    let normalize = |p: Pos2| {
                        [
                            (p.x - canvas.left()) / canvas.width(),
                            (p.y - canvas.top()) / canvas.height(),
                        ]
                    };
                    self.draft_crop =
                        Crop::between(normalize(start), normalize(end)).filter(|range| {
                            let size =
                                range.source_size([canvas.width() as u32, canvas.height() as u32]);
                            size[0] >= 8 && size[1] >= 8
                        });
                }
            }
        }

        if let Some(range) = self.draft_crop {
            let rect = rect_for(range);
            let dim = Color32::from_black_alpha(130);
            let painter = ui.painter();
            for shaded in [
                Rect::from_min_max(canvas.min, pos2(canvas.right(), rect.top())),
                Rect::from_min_max(pos2(canvas.left(), rect.bottom()), canvas.max),
                Rect::from_min_max(pos2(canvas.left(), rect.top()), rect.left_bottom()),
                Rect::from_min_max(rect.right_top(), pos2(canvas.right(), rect.bottom())),
            ] {
                painter.rect_filled(shaded, 0., dim);
            }
            painter.rect_stroke(
                rect,
                0.,
                Stroke::new(2.0_f32, Color32::WHITE),
                StrokeKind::Inside,
            );
        }
    }

    fn crop_pixels(&self) -> Option<[u32; 2]> {
        let source = self.active_source()?;
        Some(if source.is_display {
            source.display_pixels.unwrap_or(source.size)
        } else {
            Resolution::Auto.output_size(source.size)
        })
    }

    pub fn start_crop(&mut self, slot: usize) {
        self.active = slot;
        self.selecting_crop = true;
        self.draft_crop = self.selected[slot].crop;
        self.crop_drag_center = None;
        self.command(self.preview_command(), "対象を表示中");
    }

    fn crop_controls(&mut self, ui: &mut Ui) {
        if self.pending.is_some() || self.close_sent || matches!(self.mode, Mode::Recording(_)) {
            return;
        }
        let Some(source) = self.active_source() else {
            return;
        };
        let window = !source.is_display;
        if self.selecting_crop {
            if window && !self.rehearsal {
                ui.label("録画時は範囲外を含むウィンドウ全体を一時保存します。合成成功後に削除し、失敗時は復旧用に残します。");
            }
            let center = self.draft_crop.map_or([0.5, 0.5], Crop::center);
            let pixels = self.crop_pixels().unwrap_or(source.size);
            let limit = Crop::wide_limit(pixels);
            let kind = self.draft_crop.map_or(CropKind::Free, |r| r.kind);
            let fixed = source
                .display_pixels
                .and_then(|size| Crop::full_hd(center, size));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(kind == CropKind::Free, "自由選択")
                    .clicked()
                {
                    self.draft_crop = self.draft_crop.and_then(|r| Crop::between(r.min, r.max));
                }
                let wide = matches!(kind, CropKind::Wide(_));
                if ui
                    .add_enabled(limit > 0, egui::Button::new("16:9 固定").selected(wide))
                    .on_disabled_hover_text("32 × 18 以上の映像で選択できます")
                    .clicked()
                    && !wide
                {
                    let units = ((limit as f32 * 0.8).round() as u32)
                        .clamp(1, limit.saturating_sub(1).max(1));
                    self.draft_crop = Crop::framed(center, pixels, CropKind::Wide(units));
                }
                if !window
                    && ui
                        .add_enabled(
                            fixed.is_some(),
                            egui::Button::new("1920 × 1080 固定")
                                .selected(kind == CropKind::FullHd),
                        )
                        .on_disabled_hover_text("小さい画面では「16:9 固定」を使えます")
                        .clicked()
                {
                    self.draft_crop = fixed;
                }
            });
            if let Some(Crop {
                kind: CropKind::Wide(mut units),
                ..
            }) = self.draft_crop
            {
                ui.horizontal_wrapped(|ui| {
                    ui.label("枠の大きさ");
                    if filled_slider(ui, 185., egui::Slider::new(&mut units, 1..=limit)).changed() {
                        self.draft_crop = Crop::framed(center, pixels, CropKind::Wide(units));
                    }
                    ui.label(format!("{} × {} px", 32 * units, 18 * units));
                });
            }
            ui.label(
                if self.draft_crop.is_some_and(|r| r.kind != CropKind::Free) {
                    "枠の内側をドラッグして録画位置を調整します。"
                } else {
                    "プレビュー上をドラッグして録画範囲を囲んでください。"
                },
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.draft_crop.is_some(), egui::Button::new("範囲を適用"))
                    .clicked()
                {
                    self.selected[self.active].crop = self.draft_crop.take();
                    self.selecting_crop = false;
                    self.command(self.preview_command(), "録画範囲を適用中");
                }
                if ui.button("キャンセル").clicked() {
                    self.draft_crop = None;
                    self.selecting_crop = false;
                    self.command(self.preview_command(), "プレビューを更新中");
                }
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let label = if self.selected[self.active].crop.is_some() {
                "録画範囲を変更"
            } else {
                "録画範囲を選択"
            };
            if ui.button(label).clicked() {
                self.start_crop(self.active);
            }
            if self.selected[self.active].crop.is_some() && ui.button("画面全体に戻す").clicked()
            {
                self.selected[self.active].crop = None;
                if self.mode == Mode::Preview {
                    self.command(self.preview_command(), "プレビューを更新中");
                }
            }
        });
    }

    fn monitor(&mut self, ui: &mut Ui, height: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        if !(self.pending.is_some() && matches!(self.mode, Mode::Idle | Mode::Preview))
            && self.textures.iter().any(Option::is_some)
            && let Some(size) = self.output_size()
        {
            let full = vec2(size[0] as f32, size[1] as f32);
            let scale = (rect.width() / full.x).min(rect.height() / full.y);
            let canvas = Rect::from_center_size(rect.center(), full * scale);
            ui.painter()
                .rect_filled(rect, 0., Color32::from_rgb(12, 15, 23));
            self.paint_scene(ui, canvas, scale);
            if self.selecting_crop {
                self.select_crop_on_canvas(ui, canvas);
            }
        } else {
            let waiting = self.mode != Mode::Idle;
            let hint = if waiting {
                "最初のフレームを待っています"
            } else if self.sources.is_empty() {
                "「ソースを取得」で画面を選べます"
            } else {
                "映像を選んで「プレビュー開始」を押してください"
            };
            standby(ui, rect, waiting, hint);
        }
    }

    fn preview_card(&mut self, ui: &mut Ui) {
        let p = Palette::for_ui(ui);
        card(ui).show(ui, |ui| {
            self.scene_strip(ui);
            let before = ui.next_widget_position().y;
            self.grid_controls(ui);
            let controls = ui.next_widget_position().y - before;
            let height =
                ((ui.ctx().screen_rect().height() * 0.43).clamp(165., 500.) - controls).max(150.);
            // Reserve room below the canvas for the scrollable input cards.
            let height = if self.mode == Mode::Preview && !self.selecting_crop {
                height.min((ui.clip_rect().height() - 466. - controls).max(150.))
            } else {
                height
            };
            if self.desk.comments && !self.selecting_crop && ui.available_width() >= 720. {
                let width = ui.available_width();
                let side = (width * 0.27).clamp(225., 330.);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(width - side - ui.spacing().item_spacing.x, height),
                        Layout::top_down(Align::Min),
                        |ui| self.monitor(ui, height),
                    );
                    ui.allocate_ui_with_layout(
                        vec2(side, height),
                        Layout::top_down(Align::Min),
                        |ui| self.comment_monitor(ui, height),
                    );
                });
            } else {
                self.monitor(ui, height);
                if self.desk.comments && !self.selecting_crop {
                    self.comment_monitor(ui, height);
                }
            }
            ui.add_space(6.);
            if self.selecting_crop {
                self.crop_controls(ui);
                return;
            }
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
                icon(ui.painter(), r.center(), Icon::Clock, 19., p.secondary);
                let secs = if let Mode::Recording(t) = self.mode {
                    t.elapsed().as_secs()
                } else {
                    0
                };
                ui.label(
                    RichText::new(format!(
                        "{:02}:{:02}:{:02}",
                        secs / 3600,
                        secs / 60 % 60,
                        secs % 60
                    ))
                    .monospace()
                    .size(19.)
                    .color(p.ink),
                )
                .on_hover_text("録画時間");
                if ui.available_width() > 580.
                    && let Some([w, h]) = self.output_size()
                {
                    ui.colored_label(
                        p.secondary,
                        format!(
                            "{w} × {h}   ·   {} fps",
                            if self.rehearsal {
                                crate::rehearsal::FPS
                            } else {
                                self.settings.fps
                            }
                        ),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (action, cmd, progress, fill) = match self.mode {
                        Mode::Idle if self.sources.is_empty() => {
                            ("ソースを取得", Command::Refresh, "ソースを取得中", BLUE)
                        }
                        Mode::Idle => ("プレビュー開始", self.preview_command(), "接続中", BLUE),
                        Mode::Preview => (
                            if self.rehearsal {
                                "リハーサル開始"
                            } else {
                                "録画開始"
                            },
                            Command::Record(self.directory.clone(), self.scene_layout()),
                            "録画を開始中",
                            BLUE,
                        ),
                        Mode::Recording(_) => (
                            if self.rehearsal {
                                "停止して保存"
                            } else {
                                "録画を停止して保存"
                            },
                            Command::Finish,
                            "保存中",
                            RED,
                        ),
                    };
                    let button = egui::Button::new(
                        heading(self.pending.unwrap_or(action), 16.).color(WHITE),
                    )
                    .fill(fill)
                    .min_size(vec2(130., 42.));
                    let ready = self.pending.is_none()
                        && !self.close_sent
                        && (!self.selected.is_empty() || self.sources.is_empty());
                    if ui.add_enabled(ready, button).clicked() {
                        if matches!(cmd, Command::Record(..))
                            && self.directory != crate::destination::standard()
                            && let Err(message) = crate::destination::validate(&self.directory)
                        {
                            self.notice = Some(message);
                        } else {
                            self.command(cmd, progress);
                        }
                    }
                    let width = ui.available_width();
                    if width >= 64. {
                        let label = if width >= 175. {
                            let folder = self
                                .directory
                                .file_name()
                                .unwrap_or(self.directory.as_os_str());
                            format!("保存先　{}", folder.to_string_lossy())
                        } else {
                            "保存先".into()
                        };
                        ui.allocate_ui_with_layout(
                            vec2(width.min(230.), 32.),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                let button =
                                    egui::Button::new(label).truncate().min_size(vec2(60., 32.));
                                let path = self.directory.display().to_string();
                                if ui
                                    .add_enabled(self.can_switch(), button)
                                    .on_hover_text(format!("{path}\nクリックで保存先を変更"))
                                    .on_disabled_hover_text(path)
                                    .clicked()
                                {
                                    self.change_directory(false);
                                }
                            },
                        );
                    }
                });
            });
        });
    }

    fn audio_mixer(&mut self, ui: &mut Ui) {
        let editable = self.can_switch();
        let before = self.mixer.clone();
        let system = self.audio;
        card(ui).show(ui, |ui| {
            card_title(ui, "音声ミキサー", Icon::Settings);
            switch(
                ui,
                "メインのシステム音声",
                &mut self.audio,
                editable && self.mixer.apps.is_empty(),
            );
            ui.add_enabled_ui(editable, |ui| {
                multi_picker(ui, "audio-apps", "音声を取り込むアプリ", |ui| {
                    if self.audio_apps.is_empty() {
                        ui.label("選択できるアプリがありません");
                    }
                    for (pid, name) in &self.audio_apps {
                        let position = self.mixer.apps.iter().position(|(id, _)| id == pid);
                        let mut selected = position.is_some();
                        if ui.checkbox(&mut selected, name).changed() {
                            if let Some(position) = position {
                                self.mixer.apps.remove(position);
                            } else {
                                self.audio = false;
                                self.mixer.apps.push((*pid, 100));
                            }
                        }
                    }
                });
                for (pid, gain) in &mut self.mixer.apps {
                    if let Some((_, name)) = self.audio_apps.iter().find(|(id, _)| id == pid) {
                        ui.push_id(*pid, |ui| volume_row(ui, name, gain));
                    }
                }
            });
            let mut mic = self.mixer.microphone.is_some();
            switch(ui, "マイク（既定の入力）", &mut mic, editable);
            if mic {
                let gain = self.mixer.microphone.get_or_insert(100);
                ui.add_enabled_ui(editable, |ui| volume_row(ui, "マイク", gain));
            } else {
                self.mixer.microphone = None;
            }
        });
        if editable && self.mode == Mode::Preview {
            if system != self.audio {
                self.reconnect_inputs();
            } else if before != self.mixer
                && let Some(main) = self.selected.first()
            {
                self.send_command(Command::Mixer(main.source, self.mixer.clone()));
            }
        }
    }

    fn reconnect_inputs(&mut self) {
        self.drag = None;
        self.textures.clear();
        if self.selected.is_empty() {
            self.command(Command::Stop, "停止中");
        } else {
            self.command(self.preview_command(), "入力を更新中");
        }
    }

    fn source_card(&mut self, ui: &mut Ui) {
        let p = Palette::for_ui(ui);
        let editable = self.can_switch();
        let count = self.selected.len();
        card(ui).show(ui, |ui| {
            card_title(ui, "映像ソース", Icon::Screen);
            if !self.selecting_crop
                && !matches!(self.mode, Mode::Recording(_))
                && !self.sources.is_empty()
            {
                let label = format!(
                    "{}件を選択（最大{}件）",
                    self.selected.len(),
                    composition::MAX_SOURCES
                );
                ui.add_enabled_ui(editable, |ui| {
                    multi_picker(ui, "source", &label, |ui| {
                        for index in 0..self.sources.len() {
                            let position = self.selected.iter().position(|l| l.source == index);
                            let mut checked = position.is_some();
                            if ui
                                .add_enabled(
                                    checked || self.selected.len() < composition::MAX_SOURCES,
                                    egui::Checkbox::new(&mut checked, &self.sources[index].label),
                                )
                                .changed()
                            {
                                if let Some(position) = position {
                                    self.remove_layer(position);
                                } else {
                                    self.active = self.selected.len();
                                    self.selected.push(Layer::new(index, self.active));
                                }
                            }
                        }
                    })
                });
                if self.mode == Mode::Idle
                    && editable
                    && ui
                        .link("一覧を更新")
                        .on_hover_text("全シーンの映像と配置をリセットします")
                        .clicked()
                {
                    self.command(Command::Refresh, "ソースを取得中");
                }
            }
            if self.selected.is_empty() {
                ui.label(RichText::new("未選択").color(p.secondary));
            }
            self.layer_list(ui, editable);
            if count != self.selected.len() && self.mode == Mode::Preview && self.can_switch() {
                self.reconnect_inputs();
            }
            self.layer_controls(ui);
            if !self.selecting_crop {
                self.crop_controls(ui);
            }
            ui.add_space(2.);
            rule(ui);

            switch(
                ui,
                "カーソルを表示",
                &mut self.cursor,
                editable && self.mode == Mode::Idle,
            );
            if self.mode == Mode::Preview {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.pending.is_none() && !self.close_sent,
                            egui::Button::new("プレビュー終了"),
                        )
                        .clicked()
                    {
                        self.command(Command::Stop, "停止中");
                    }
                });
            }
        });
    }
    fn file_settings(&mut self, ui: &mut Ui) {
        let p = Palette::for_ui(ui);
        let editable = self.mode == Mode::Idle && self.pending.is_none() && !self.close_sent;
        card(ui).show(ui, |ui| {
            card_title(ui, "録画ファイル", Icon::File);
            ui.add_space(4.);
            let row = |ui: &mut Ui, label: &str, value: &str| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).size(15.).color(p.secondary));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(heading(value, 15.));
                    });
                });
            };
            row(ui, "形式", "MP4 · H.264");
            switch(ui, "配信リハーサル", &mut self.rehearsal, editable);
            if self.rehearsal {
                ui.small(
                    "Mac内でリアルタイム合成してMP4に保存します。外部送信なし・FFmpegが必要です。",
                );
                row(ui, "録画上限", "30 fps");
            } else {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("録画上限").size(15.).color(p.secondary));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(editable, |ui| {
                            egui::ComboBox::from_id_salt("capture-fps")
                                .width(100.)
                                .selected_text(format!("{} fps", self.settings.fps))
                                .show_ui(ui, |ui| {
                                    for fps in crate::settings::FRAME_RATES {
                                        if ui
                                            .selectable_value(
                                                &mut self.settings.fps,
                                                fps,
                                                format!("{fps} fps"),
                                            )
                                            .changed()
                                        {
                                            self.settings.save_fps();
                                        }
                                    }
                                });
                        })
                        .response
                        .on_hover_text("プレビュー開始前に設定できます");
                    });
                });
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("保存解像度").size(15.).color(p.secondary));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(editable, |ui| {
                        egui::ComboBox::from_id_salt("recording-resolution")
                            .width(100.)
                            .selected_text(self.settings.resolution.label())
                            .show_ui(ui, |ui| {
                                for resolution in Resolution::ALL {
                                    if ui
                                        .selectable_value(
                                            &mut self.settings.resolution,
                                            resolution,
                                            resolution.label(),
                                        )
                                        .changed()
                                    {
                                        self.settings.save_resolution();
                                    }
                                }
                            });
                    })
                    .response
                    .on_hover_text(
                        "プレビュー開始前に設定できます。縦長のソースは縦向きで保存します。",
                    );
                });
            });
            if let Some([w, h]) = self.output_size() {
                row(ui, "出力サイズ", &format!("{w} × {h}"));
            }
            rule(ui);
            ui.label(RichText::new("保存先").size(15.).color(p.secondary));
            let path = self.directory.display().to_string();
            ui.add(egui::Label::new(RichText::new(&path).size(15.).color(p.ink)).wrap())
                .on_hover_text(path);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.can_switch(), egui::Button::new("変更"))
                    .clicked()
                {
                    self.change_directory(false);
                }
                let standard = crate::destination::standard();
                if ui
                    .add_enabled(
                        self.can_switch() && self.directory != standard,
                        egui::Button::new("標準に戻す"),
                    )
                    .on_hover_text(standard.display().to_string())
                    .clicked()
                {
                    self.change_directory(true);
                }
            });
        });
    }

    fn input_cards(&mut self, ui: &mut Ui) {
        if ui.available_width() >= 760. {
            ui.columns(2, |columns| {
                self.source_card(&mut columns[0]);
                self.audio_mixer(&mut columns[1]);
            });
        } else {
            self.source_card(ui);
            self.audio_mixer(ui);
        }
        if let Some(path) = &self.saved
            && ui.link("保存した録画をFinderで表示").clicked()
            && let Err(e) = std::process::Command::new("open")
                .arg("-R")
                .arg(path)
                .spawn()
        {
            self.notice = Some(e.to_string());
        }
    }

    pub(super) fn workspace(&mut self, ctx: &egui::Context) {
        let p = Palette::new(ctx.style().visuals.dark_mode);
        let (status, color, fill) = match self.mode {
            Mode::Idle => ("待機中", p.secondary, p.paper),
            Mode::Preview => ("プレビュー中", p.success, p.success_bg),
            Mode::Recording(_) => {
                ctx.request_repaint_after(Duration::from_millis(200));
                (
                    if self.rehearsal {
                        "リハーサル中"
                    } else {
                        "録画中"
                    },
                    p.error,
                    p.error_bg,
                )
            }
        };
        egui::TopBottomPanel::top("masthead")
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .inner_margin(Margin::symmetric(20, 9)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    mark(ui, Icon::Layers, 30., BLUE, WHITE);
                    ui.label(heading(crate::APP_NAME, 21.));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        Frame::new()
                            .fill(fill)
                            .corner_radius(18)
                            .inner_margin(Margin::symmetric(12, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (r, _) =
                                        ui.allocate_exact_size(Vec2::splat(8.), Sense::hover());
                                    ui.painter().circle_filled(r.center(), 3.5, color);
                                    ui.label(RichText::new(status).size(14.).color(color));
                                });
                            });
                        ui.toggle_value(&mut self.desk.comments, "コメント");
                        ui.toggle_value(&mut self.desk.settings, "設定");
                    });
                });
            });
        if self.desk.settings {
            let mut open = true;
            egui::Window::new("設定")
                .open(&mut open)
                .resizable(false)
                .collapsible(false)
                .default_width(345.)
                .vscroll(true)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        for (theme, label) in [
                            (egui::Theme::Dark, "ダークモード"),
                            (egui::Theme::Light, "ライトモード"),
                        ] {
                            let choice = ui.radio_value(&mut self.settings.theme, theme, label);
                            if choice.changed() {
                                self.settings.save_theme();
                                ctx.set_theme(theme);
                                ctx.request_repaint();
                            }
                        }
                    });
                    self.file_settings(ui);
                });
            self.desk.settings = open;
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.paper))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("workspace", self.mode == Mode::Preview))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let pad = if ui.available_width() < 700. { 16 } else { 20 };
                        Frame::new()
                            .inner_margin(Margin::symmetric(pad, 16))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());

                                if let Some(err) = &self.notice {
                                    Frame::new()
                                        .fill(p.error_bg)
                                        .corner_radius(8)
                                        .inner_margin(12)
                                        .show(ui, |ui| {
                                            ui.colored_label(p.error, err);
                                        });
                                    ui.add_space(6.);
                                }
                                let top = ui.next_widget_position().y;
                                self.preview_card(ui);
                                let remaining = ui.clip_rect().height()
                                    - (ui.next_widget_position().y - top)
                                    - 36.;
                                if self.mode == Mode::Preview
                                    && !self.selecting_crop
                                    && remaining >= 210.
                                {
                                    egui::ScrollArea::vertical()
                                        .id_salt("preview-inputs")
                                        .max_height(remaining)
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| self.input_cards(ui));
                                } else {
                                    self.input_cards(ui);
                                }
                            });
                    });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_and_latin_text_are_visually_centered() {
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let ctx = egui::Context::default();
            install(&ctx, theme);
            let _ = ctx.run(Default::default(), |ctx| {
                ctx.fonts(|fonts| {
                    for (label, size, family) in [
                        ("シーン3", 16., FontFamily::Proportional),
                        ("保存", 16., FontFamily::Proportional),
                        ("キャンセル", 16., FontFamily::Proportional),
                        ("マイク（既定の入力）", 16., FontFamily::Proportional),
                        ("プレビュー開始", 16., display_font()),
                        ("FrameLayer", 21., display_font()),
                        ("音声ミキサー", 18., display_font()),
                    ] {
                        let text = fonts.layout_no_wrap(
                            label.into(),
                            FontId::new(size, family),
                            Color32::WHITE,
                        );
                        let offset = text.mesh_bounds.center().y - text.rect.center().y;
                        let tolerance = if label.is_ascii() { 2.0 } else { 1.0 };
                        assert!(
                            offset.abs() <= tolerance,
                            "{theme:?} {label} offset={offset}"
                        );
                    }
                });
            });
        }
    }

    #[test]
    fn startup_shows_name_and_first_action_in_both_themes() {
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let ctx = egui::Context::default();
            let mut app = Studio::new(
                &ctx,
                crate::settings::Settings {
                    theme,
                    fps: 30,
                    resolution: Resolution::Auto,
                },
            );
            for size in [vec2(1140., 730.), vec2(480., 420.)] {
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                let mut paint = || {
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| app.workspace(ctx),
                    )
                };
                let _ = paint();
                let output = paint();
                assert_eq!(ctx.style().visuals.dark_mode, theme == egui::Theme::Dark);
                assert!(output.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(t) if t.galley.text().starts_with("保存先") && screen.intersect(shape.clip_rect).contains_rect(Rect::from_min_size(t.pos,t.galley.size())))), "{theme:?} {size:?} 保存先");
                for label in ["FrameLayer", "プレビュー待機中", "ソースを取得"] {
                    assert!(
                        output.shapes.iter().any(|shape| {
                            if let egui::Shape::Text(text) = &shape.shape {
                                text.galley.text() == label
                                    && screen.intersect(shape.clip_rect).contains_rect(
                                        Rect::from_min_size(text.pos, text.galley.size()),
                                    )
                            } else {
                                false
                            }
                        }),
                        "{theme:?} {size:?} {label}"
                    );
                }
            }
        }
    }

    fn pointer(pos: Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    }

    #[test]
    fn mixer_rail_and_main_switch_work_in_both_themes() {
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let ctx = egui::Context::default();
            let mut app = Studio::new(
                &ctx,
                crate::settings::Settings {
                    theme,
                    fps: 30,
                    resolution: Resolution::Auto,
                },
            );
            for i in 0..2 {
                app.sources.push(crate::engine::VideoSource {
                    label: format!("Source {i}"),
                    size: [1920, 1080],
                    is_display: false,
                    display_pixels: None,
                });
                app.selected.push(Layer::new(i, i));
            }
            let mut gain = 60;
            let mut paint = |events: Vec<egui::Event>| {
                let mut rect = Rect::NOTHING;
                let output = ctx.run(
                    egui::RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(250., 400.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            app.layer_list(ui, true);
                            rect = volume_control(ui, &mut gain);
                        });
                    },
                );
                (output, rect, gain, app.selected[0].source)
            };
            let _ = paint(vec![]);
            let (out, bar, _, _) = paint(vec![]);
            let mut rails = vec![];
            let mut pip = None;
            let mut names = vec![];
            for shape in out.shapes {
                match shape.shape {
                    egui::Shape::Rect(r) if r.rect.height() == 8. && r.rect.width() > 50. => {
                        rails.push(r.fill)
                    }
                    egui::Shape::Rect(r) if r.rect.size() == vec2(8., 6.) => {
                        pip = Some(r.rect.center())
                    }
                    egui::Shape::Text(t) if t.galley.text().starts_with("Source") => {
                        names.push(t.pos.x)
                    }
                    _ => {}
                }
            }
            assert_eq!(names.len(), 2);
            assert_eq!(names[0], names[1]);
            assert_eq!(rails.len(), 2);
            assert_ne!(rails[0], rails[1]);
            assert!(!rails.contains(&Palette::new(theme == egui::Theme::Dark).surface));
            let icon = pip.unwrap();
            paint(pointer(icon, true));
            assert_eq!(paint(pointer(icon, false)).3, 1);
            let left = bar.left_center() + vec2(2., 0.);
            assert_eq!(paint(pointer(left, true)).2, 0);
            let right = bar.right_center() - vec2(2., 0.);
            assert_eq!(paint(vec![egui::Event::PointerMoved(right)]).2, 100);
            paint(pointer(right, false));
        }
    }

    #[test]
    fn workspace_pickers_show_eight_square_choices_below_and_allow_multiple_selections() {
        for (theme, audio) in [
            (egui::Theme::Dark, true),
            (egui::Theme::Light, false),
            (egui::Theme::Light, true),
            (egui::Theme::Dark, false),
        ] {
            let ctx = egui::Context::default();
            let mut app = Studio::new(
                &ctx,
                crate::settings::Settings {
                    theme,
                    fps: 30,
                    resolution: Resolution::Auto,
                },
            );
            for i in 0..20 {
                app.audio_apps.push((i, format!("Audio {i}")));
                app.sources.push(crate::engine::VideoSource {
                    label: format!("Video {i}"),
                    size: [1920, 1080],
                    is_display: false,
                    display_pixels: None,
                });
            }
            app.selected.push(Layer::new(0, 0));
            let mut paint = |events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1140., 730.))),
                        ..Default::default()
                    },
                    |ctx| app.workspace(ctx),
                )
            };
            let label = if audio {
                "音声を取り込むアプリ"
            } else {
                "1件を選択"
            };
            let prefix = if audio { "Audio " } else { "Video " };
            let visible = |out: &egui::FullOutput, prefix: &str| {
                out.shapes
                    .iter()
                    .filter_map(|s| {
                        if let egui::Shape::Text(t) = &s.shape
                            && t.galley.text().starts_with(prefix)
                        {
                            let rect = Rect::from_min_size(t.pos, t.galley.size());
                            if s.clip_rect.contains_rect(rect) {
                                return Some(rect.center());
                            }
                        }
                        None
                    })
                    .collect::<Vec<_>>()
            };
            let _ = paint(vec![]);
            let start = paint(vec![]);
            let button = visible(&start, label)[0];
            let _ = paint(pointer(button, true));
            let _ = paint(pointer(button, false));
            let _ = paint(vec![]);
            let out = paint(vec![]);
            let anchor = visible(&out, label)[0];
            let rows = visible(&out, prefix);
            assert!(
                rows.len() >= 8 && rows[0].y > anchor.y,
                "audio={audio} {anchor:?} {rows:?}"
            );
            let squares=out.shapes.iter().filter(|s| {
                matches!(&s.shape,egui::Shape::Rect(r) if r.rect.width()==18. && r.corner_radius.nw==2)
            }).count();
            assert!(squares >= 8, "{squares}");
            for p in &rows[1..3] {
                let _ = paint(vec![egui::Event::PointerMoved(*p)]);
                let _ = paint(pointer(*p, true));
                let _ = paint(pointer(*p, false));
            }
            if audio {
                assert_eq!(app.mixer.apps, [(1, 100), (2, 100)]);
            } else {
                assert_eq!(app.selected.len(), 3);
            }
        }
    }

    #[test]
    fn small_window_wipe_moves_and_resizes_in_wide_mode() {
        let ctx = egui::Context::default();
        let mut app = Studio::new(
            &ctx,
            crate::settings::Settings {
                theme: egui::Theme::Dark,
                fps: 30,
                resolution: Resolution::Auto,
            },
        );
        for i in 0..2 {
            app.sources.push(crate::engine::VideoSource {
                label: format!("Video {i}"),
                size: [1280, 720],
                is_display: false,
                display_pixels: None,
            });
            app.selected.push(Layer::new(i, i));
        }
        app.active = 1;
        app.selecting_crop = true;
        app.mode = Mode::Preview;
        let (tx, rx) = std::sync::mpsc::channel();
        app.commands = tx;
        let canvas = Rect::from_min_size(pos2(20., 20.), vec2(640., 360.));
        let mut paint = |events| {
            let out = ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 730.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(390.);
                        app.select_crop_on_canvas(ui, canvas);
                        app.crop_controls(ui);
                    });
                },
            );
            (out, app.draft_crop)
        };
        let button = |out: &egui::FullOutput, label: &str| {
            out.shapes
                .iter()
                .find_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape
                        && t.galley.text() == label
                    {
                        return Some(t.pos + t.galley.size() / 2.);
                    }
                    None
                })
                .unwrap_or_else(|| panic!("missing {label}"))
        };
        let (out, _) = paint(vec![]);
        let mode = button(&out, "16:9 固定");
        paint(pointer(mode, true));
        let (_, initial) = paint(pointer(mode, false));
        assert_eq!(initial.unwrap().source_size([1280, 720]), [1024, 576]);
        let (out, _) = paint(vec![]);
        let rail = out
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Rect(r) = &s.shape
                    && r.rect.width() > 170.
                    && r.rect.height() == 8.
                {
                    return Some(r.rect);
                }
                None
            })
            .unwrap();
        paint(pointer(rail.center(), true));
        let (_, smaller) = paint(pointer(rail.center(), false));
        let smaller = smaller.unwrap();
        assert!(smaller.source_size([1280, 720])[0] < 1024);
        paint(vec![egui::Event::PointerMoved(canvas.center())]);
        paint(pointer(canvas.center(), true));
        paint(vec![egui::Event::PointerMoved(canvas.right_bottom())]);
        let (out, moved) = paint(pointer(canvas.right_bottom(), false));
        let moved = moved.unwrap();
        assert_eq!(moved.kind, smaller.kind);
        assert_eq!(moved.max, [1., 1.]);
        let apply = button(&out, "範囲を適用");
        paint(pointer(apply, true));
        paint(pointer(apply, false));
        let Command::Preview { layers, .. } = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(layers[0].crop, None);
        assert_eq!(layers[1].crop, Some(moved));
    }
}
