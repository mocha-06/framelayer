use crate::{
    capture::{self, AudioOptions, CaptureOptions, Catalog, Frames},
    session::Scene,
};
use eframe::egui;
use std::{path::PathBuf, sync::mpsc, thread, time::Duration};

pub enum Command {
    Refresh,
    Preview {
        layers: Vec<crate::layout::Layer>,
        options: CaptureOptions,
        audio: AudioOptions,
    },
    Mixer(usize, AudioOptions),
    Record(PathBuf, crate::layout::Layout),
    Finish,
    Stop,
    Close,
}

pub enum Event {
    Sources {
        video: Vec<VideoSource>,
        apps: Vec<(i32, String)>,
    },
    Preview,
    Recording,
    Saved(PathBuf),
    Idle,
    Failed(String),
    Closed,
}

pub struct VideoSource {
    pub label: String,
    pub size: [u32; 2],
    pub is_display: bool,
    pub display_pixels: Option<[u32; 2]>,
}

pub fn launch(
    ctx: egui::Context,
    frames: Frames,
) -> (mpsc::Sender<Command>, mpsc::Receiver<Event>) {
    let (commands, inbox) = mpsc::channel();
    let (events, outbox) = mpsc::channel();
    thread::spawn(move || {
        let mut catalog = Catalog::default();
        let mut session: Option<Scene> = None;
        let emit = |event| {
            let _ = events.send(event);
            ctx.request_repaint();
        };
        loop {
            let command = match inbox.recv_timeout(Duration::from_millis(100)) {
                Ok(cmd) => Some(cmd),
                Err(mpsc::RecvTimeoutError::Disconnected) => Some(Command::Close),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
            };
            if matches!(command, Some(Command::Close)) {
                if let Some(mut session) = session.take() {
                    if session.is_recording() {
                        match session.finish() {
                            Ok(path) => emit(Event::Saved(path)),
                            Err(e) => {
                                let _ = session.stop();
                                emit(Event::Failed(e.to_string()));
                                continue;
                            }
                        }
                    }
                    let _ = session.stop();
                }
                emit(Event::Closed);
                break;
            }
            let result = (|| -> Result<Option<Event>, Box<dyn std::error::Error>> {
                if let Some(error) = session.as_mut().and_then(Scene::failure) {
                    return Err(error.into());
                }
                Ok(match command {
                    None => None,
                    Some(Command::Refresh) => {
                        catalog = capture::sources().map_err(|e| {
                            format!(
                                "ソースを取得できません。画面収録の許可を確認してください。 {e}"
                            )
                        })?;
                        Some(Event::Sources {
                            video: catalog
                                .sources
                                .iter()
                                .map(|s| VideoSource {
                                    label: s.name.clone(),
                                    size: s.source_size,
                                    is_display: s.is_display(),
                                    display_pixels: s.display_pixels(),
                                })
                                .collect(),
                            apps: catalog
                                .apps
                                .iter()
                                .map(|app| (app.process_id(), app.application_name()))
                                .collect(),
                        })
                    }
                    Some(Command::Preview {
                        layers,
                        options,
                        audio,
                    }) => {
                        let selected = layers
                            .iter()
                            .map(|layer| {
                                catalog
                                    .sources
                                    .get(layer.source)
                                    .ok_or("ソースをもう一度選択してください")
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        if session.as_ref().is_some_and(Scene::is_recording) {
                            return Err("録画中は範囲を変更できません".into());
                        }
                        if let Some(previous) = session.take() {
                            previous.stop()?;
                        }
                        frames.lock().unwrap().clear();
                        let mut scene =
                            Scene::start(&selected, &layers, options, frames.clone(), ctx.clone())?;
                        if let Err(error) = scene.sync_audio(selected[0], &catalog, audio) {
                            let _ = scene.stop();
                            return Err(error);
                        }
                        session = Some(scene);
                        Some(Event::Preview)
                    }
                    Some(Command::Mixer(main, audio)) => {
                        if let Some(scene) = session.as_mut()
                            && !scene.is_recording()
                        {
                            let source = catalog
                                .sources
                                .get(main)
                                .ok_or("メイン映像を選択してください")?;
                            scene.sync_audio(source, &catalog, audio)?;
                        }
                        None
                    }
                    Some(Command::Record(dir, layout)) => {
                        session
                            .as_mut()
                            .ok_or("プレビューを開始してください")?
                            .record(&dir, layout)?;
                        Some(Event::Recording)
                    }
                    Some(Command::Finish) => Some(Event::Saved(
                        session.as_mut().ok_or("録画がありません")?.finish()?,
                    )),
                    Some(Command::Stop) => {
                        if let Some(s) = session.take() {
                            s.stop()?;
                        }
                        Some(Event::Idle)
                    }
                    Some(Command::Close) => unreachable!(),
                })
            })();
            match result {
                Ok(Some(event)) => emit(event),
                Ok(None) => {}
                Err(error) => {
                    if let Some(s) = session.take() {
                        let _ = s.stop();
                    }
                    emit(Event::Failed(error.to_string()));
                }
            }
        }
    });
    (commands, outbox)
}
