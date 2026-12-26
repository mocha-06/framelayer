use super::*;
use egui::{Event, Pos2, Rect, Shape, vec2};
use grid::Arrangement;
use layout::Layer;

fn app(ctx: &egui::Context, theme: egui::Theme) -> (Studio, mpsc::Receiver<Command>) {
    let mut app = Studio::new(
        ctx,
        settings::Settings {
            theme,
            fps: 30,
            resolution: resolution::Resolution::Auto,
        },
    );
    let (tx, rx) = mpsc::channel();
    app.commands = tx;
    for i in 0..12 {
        app.sources.push(engine::VideoSource {
            label: format!("Video {i}"),
            size: [1920, 1080],
            is_display: true,
            display_pixels: None,
        });
        app.audio_apps.push((i, format!("Audio {i}")));
    }
    app.selected.push(Layer::new(0, 0));
    app.mode = Mode::Preview;
    (app, rx)
}

fn draw(ctx: &egui::Context, app: &mut Studio, events: Vec<Event>) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1140., 730.))),
            ..Default::default()
        },
        |ctx| app.workspace(ctx),
    )
}

fn text(out: &egui::FullOutput, prefix: &str) -> Vec<Pos2> {
    out.shapes
        .iter()
        .filter_map(|s| {
            if let Shape::Text(t) = &s.shape
                && t.galley.text().starts_with(prefix)
            {
                let rect = Rect::from_min_size(t.pos, t.galley.size());
                if s.clip_rect.contains_rect(rect) {
                    return Some(rect.center());
                }
            }
            None
        })
        .collect()
}

fn click(ctx: &egui::Context, app: &mut Studio, label: &str) {
    draw(ctx, app, vec![]);
    let out = draw(ctx, app, vec![]);
    let pos = *text(&out, label)
        .first()
        .unwrap_or_else(|| panic!("missing {label}"));
    click_at(ctx, app, pos);
}

fn click_at(ctx: &egui::Context, app: &mut Studio, pos: Pos2) {
    for pressed in [true, false] {
        draw(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
}

#[test]
fn preview_keeps_monitor_and_sends_input_changes_before_record() {
    let ctx = egui::Context::default();
    let (mut app, rx) = app(&ctx, egui::Theme::Dark);
    app.audio = false;
    click(&ctx, &mut app, "1件を選択");
    let out = draw(&ctx, &mut app, vec![]);
    assert!(!text(&out, "シーン1").is_empty());
    let rows = text(&out, "Video ");
    assert!(rows.len() >= 5, "{rows:?}");
    click(&ctx, &mut app, "Video 1");
    assert!(matches!(rx.try_recv(),Ok(Command::Preview{layers,..}) if layers.len()==2));
    app.pending = None;
    click(&ctx, &mut app, "音声を取り込むアプリ");
    let out = draw(&ctx, &mut app, vec![]);
    assert!(!text(&out, "シーン1").is_empty());
    let rows = text(&out, "Audio ");
    assert!(rows.len() >= 5, "{rows:?}");
    click(&ctx, &mut app, "Audio 2");
    click(&ctx, &mut app, "録画開始");
    assert!(matches!(rx.try_recv(),Ok(Command::Mixer(0,m)) if m.apps==[(2,100)]));
    assert!(matches!(rx.try_recv(), Ok(Command::Record(..))));
}

#[test]
fn preview_last_removal_stops_capture() {
    let ctx = egui::Context::default();
    let (mut app, rx) = app(&ctx, egui::Theme::Light);
    click(&ctx, &mut app, "1件を選択");
    click(&ctx, &mut app, "Video 0");
    assert!(app.selected.is_empty());
    assert!(matches!(rx.try_recv(), Ok(Command::Stop)));
}

#[test]
fn grid_and_wipe_have_colored_rails_in_both_themes() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        let (mut app, _rx) = app(&ctx, theme);
        app.selected.extend((1..4).map(|i| Layer::new(i, i)));
        app.desk.grid.mode = Arrangement::Hybrid(1);
        app.active = 3;
        app.selected[3].scale = 0.53;
        let mut paint = || {
            ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.grid_controls(ui);
                    app.layer_controls(ui);
                });
            })
        };
        let _ = paint();
        let out = paint();
        let rails: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r) if r.rect.height() == 8. && r.rect.width() > 20. => Some(r.fill),
                _ => None,
            })
            .collect();
        assert_eq!(rails.len(), 6, "{rails:?}");
        for pair in rails.as_chunks::<2>().0 {
            assert_ne!(pair[0], pair[1]);
        }
    }
}

#[test]
fn microphone_gain_is_sent_without_reconnecting_and_recording_locks_controls() {
    let ctx = egui::Context::default();
    let (mut app, rx) = app(&ctx, egui::Theme::Light);
    click(&ctx, &mut app, "マイク（既定の入力）");
    assert!(matches!(rx.try_recv(),Ok(Command::Mixer(0,m)) if m.microphone==Some(100)));
    let out = draw(&ctx, &mut app, vec![]);
    let center = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Rect(r)
                if r.rect.height() == 8.
                    && r.rect.width() > 120.
                    && s.clip_rect.contains_rect(r.rect) =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .expect("microphone slider visible");
    click_at(&ctx, &mut app, center);
    assert!(
        matches!(rx.try_recv(),Ok(Command::Mixer(0,m)) if matches!(m.microphone,Some(45..=55)))
    );
    assert!(app.pending.is_none());
    let gain = app.mixer.microphone;
    app.mode = Mode::Recording(std::time::Instant::now());
    click(&ctx, &mut app, "マイク（既定の入力）");
    assert_eq!(app.mixer.microphone, gain);
    assert!(rx.try_recv().is_err());
}

#[test]
fn selecting_an_app_reconnects_when_it_replaces_system_audio() {
    let ctx = egui::Context::default();
    let (mut app, rx) = app(&ctx, egui::Theme::Dark);
    app.audio = true;
    click(&ctx, &mut app, "音声を取り込むアプリ");
    click(&ctx, &mut app, "Audio 1");
    assert!(
        matches!(rx.try_recv(),Ok(Command::Preview{options,audio,..}) if !options.audio && audio.apps==[(1,100)])
    );
    assert!(!app.audio);
}

#[test]
fn recording_uses_selected_directory_without_moving_previous_file() {
    for count in [1, 2] {
        let ctx = egui::Context::default();
        let (mut app, rx) = app(&ctx, egui::Theme::Dark);
        if count == 2 {
            app.selected.push(Layer::new(1, 1));
        }
        let previous = app.directory.join("previous.mp4");
        app.saved = Some(previous.clone());
        app.directory = std::env::temp_dir();
        click(&ctx, &mut app, "録画開始");
        assert!(
            matches!(rx.try_recv(),Ok(Command::Record(dir,layout)) if dir==std::env::temp_dir() && layout.areas.len()==count)
        );
        assert_eq!(app.saved, Some(previous));
    }
}
