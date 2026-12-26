mod capture;
mod composition;
mod crop;
mod destination;
mod editor;
mod engine;
mod grid;
mod grid_ui;
mod layout;
mod rehearsal;
mod resolution;
mod scenes;
mod session;
mod settings;
mod studio_ui;

use eframe::egui;
use engine::{Command, Event};
use std::{path::PathBuf, sync::mpsc, time::Instant};

const APP_NAME: &str = "FrameLayer";

#[derive(PartialEq)]
enum Mode {
    Idle,
    Preview,
    Recording(Instant),
}

struct Studio {
    desk: scenes::Desk,
    settings: settings::Settings,
    commands: mpsc::Sender<Command>,
    events: mpsc::Receiver<Event>,
    frames: capture::Frames,
    textures: Vec<Option<egui::TextureHandle>>,
    sources: Vec<engine::VideoSource>,
    active: usize,
    drag: Option<editor::Drag>,
    selecting_crop: bool,
    draft_crop: Option<crop::Crop>,
    crop_drag_center: Option<[f32; 2]>,
    selected: Vec<layout::Layer>,
    mode: Mode,
    pending: Option<&'static str>,
    close_sent: bool,
    closed: bool,
    audio: bool,
    audio_apps: Vec<(i32, String)>,
    mixer: capture::AudioOptions,
    rehearsal: bool,
    cursor: bool,
    directory: PathBuf,
    notice: Option<String>,
    saved: Option<PathBuf>,
}

impl Studio {
    fn new(ctx: &egui::Context, settings: settings::Settings) -> Self {
        studio_ui::install(ctx, settings.theme);
        let frames = capture::Frames::default();
        let (commands, events) = engine::launch(ctx.clone(), frames.clone());
        let directory = destination::load();
        Self {
            desk: Default::default(),
            settings,
            commands,
            events,
            frames,
            textures: Vec::new(),
            sources: vec![],
            active: 0,
            drag: None,
            selecting_crop: false,
            draft_crop: None,
            crop_drag_center: None,
            selected: Vec::new(),
            mode: Mode::Idle,
            pending: None,
            close_sent: false,
            closed: false,
            audio: false,
            audio_apps: Vec::new(),
            mixer: capture::AudioOptions::default(),
            rehearsal: false,
            cursor: true,
            directory,
            notice: None,
            saved: None,
        }
    }

    fn command(&mut self, cmd: Command, label: &'static str) {
        self.notice = None;
        self.pending = Some(label);
        self.send_command(cmd);
    }

    fn send_command(&mut self, cmd: Command) {
        if self.commands.send(cmd).is_err() {
            self.notice = Some("録画処理が終了しました。アプリを再起動してください。".into());
            self.pending = None;
            self.closed = true;
        }
    }

    fn reset(&mut self) {
        self.mode = Mode::Idle;
        self.selecting_crop = false;
        self.draft_crop = None;
        self.textures.clear();
        self.frames.lock().unwrap().clear();
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.events.try_recv() {
            self.pending = None;
            match event {
                Event::Sources { video, apps } => {
                    self.desk.reset_sources();
                    self.sources = video;
                    self.active = 0;
                    self.mixer
                        .apps
                        .retain(|(pid, _)| apps.iter().any(|(id, _)| id == pid));
                    self.audio_apps = apps;
                    self.selected = if self.sources.is_empty() {
                        Vec::new()
                    } else {
                        vec![layout::Layer::new(0, 0)]
                    };
                    if self.sources.is_empty() {
                        self.notice = Some("利用できるソースがありません。".into());
                    }
                }
                Event::Preview => {
                    self.textures.clear();
                    self.mode = Mode::Preview;
                }
                Event::Recording => self.mode = Mode::Recording(Instant::now()),
                Event::Saved(path) => {
                    self.saved = Some(path);
                    self.mode = Mode::Preview;
                }
                Event::Idle => self.reset(),
                Event::Failed(e) => {
                    self.reset();
                    self.notice = Some(e);
                    self.close_sent = false;
                }
                Event::Closed => {
                    self.closed = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        let images: Vec<_> = self
            .frames
            .lock()
            .unwrap()
            .iter_mut()
            .map(Option::take)
            .collect();
        self.textures.resize_with(images.len(), || None);
        for (texture, image) in self.textures.iter_mut().zip(images) {
            if let Some(image) = image {
                match texture {
                    Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
                    None => {
                        *texture =
                            Some(ctx.load_texture("preview", image, egui::TextureOptions::LINEAR))
                    }
                }
            }
        }
    }
}

impl eframe::App for Studio {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.closed {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if !self.close_sent {
                self.close_sent = true;
                self.command(Command::Close, "終了処理中");
            }
        }
        self.workspace(ctx);
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1140., 730.])
            .with_min_inner_size([480., 420.]),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            let mut app = Studio::new(&cc.egui_ctx, settings::Settings::load());
            app.desk.load_names();
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod preview_tests;
