use crate::{
    capture::{self, AudioOptions, CaptureOptions, Catalog, Frames, Session, Source},
    composition,
    crop::{self, Crop},
    layout::{Layer, Layout, Region},
    resolution::Resolution,
};
use eframe::egui;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    App(i32),
    Microphone,
}

struct AudioStream {
    input: Input,
    stream: Session,
    gain: u8,
    name: String,
}

impl AudioOptions {
    fn inputs(&self) -> impl Iterator<Item = (Input, u8)> + '_ {
        self.apps
            .iter()
            .map(|&(pid, gain)| (Input::App(pid), gain))
            .chain(self.microphone.map(|gain| (Input::Microphone, gain)))
            .filter(|(_, gain)| *gain > 0)
    }
}

pub struct Scene {
    rehearsal: bool,
    output: Option<crate::rehearsal::Output>,
    streams: Vec<Session>,
    audio: Vec<AudioStream>,
    system_audio: bool,
    window_crops: Vec<Option<Region>>,

    fps: u32,
    crop: Option<Crop>,
    recording: Option<CompositeRecording>,
}

struct CompositeRecording {
    layout: Layout,
    ffmpeg: Command,
    output: PathBuf,
    parts: PathBuf,
}

impl Scene {
    pub fn start(
        sources: &[&Source],
        layers: &[Layer],
        options: CaptureOptions,
        frames: Frames,
        ctx: egui::Context,
    ) -> Result<Self> {
        let first = sources.first().ok_or("映像ソースを選んでください")?;
        if sources.len() > composition::MAX_SOURCES {
            return Err("最大4ソースまで選択できます".into());
        }
        let multiple = sources.len() > 1;
        let size = composition::canvas(
            options.resolution,
            crop::source_size(layers[0].crop, first.source_size),
            sources.len(),
        );

        let window_crops = sources
            .iter()
            .zip(layers)
            .map(|(source, layer)| {
                if let Some(crop) = layer.crop
                    && !source.is_display()
                {
                    let full = Resolution::Auto.output_size(source.source_size);
                    return crop
                        .window_region(full)
                        .map(Some)
                        .ok_or("ウィンドウの選択範囲が小さすぎます");
                }
                Ok(None)
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut scene = Self {
            rehearsal: options.rehearsal,
            output: None,
            window_crops,
            streams: Vec::new(),
            audio: Vec::new(),
            system_audio: options.audio,

            fps: options.fps,
            crop: layers[0].crop.filter(|_| first.is_display()),
            recording: None,
        };
        frames.lock().unwrap().resize(sources.len(), None);
        for (index, source) in sources.iter().enumerate() {
            let options = CaptureOptions {
                audio: options.audio && index == 0,
                crop: layers[index].crop.filter(|_| source.is_display()),
                ..options
            };
            match Session::start(
                source,
                options,
                if scene.window_crops[index].is_some() {
                    Some(Resolution::Auto.output_size(source.source_size))
                } else {
                    multiple.then(|| {
                        if index == 0 {
                            size
                        } else {
                            layers[index].capture_size(source.source_size)
                        }
                    })
                },
                scene.window_crops[index],
                index,
                frames.clone(),
                ctx.clone(),
            ) {
                Ok(stream) => scene.streams.push(stream),
                Err(error) => {
                    let _ = scene.stop();
                    return Err(error);
                }
            }
        }
        Ok(scene)
    }

    pub fn sync_audio(
        &mut self,
        main: &Source,
        catalog: &Catalog,
        options: AudioOptions,
    ) -> Result<()> {
        // Keep video and unchanged audio inputs running while editing the mix.
        for i in (0..self.audio.len()).rev() {
            if !options.inputs().any(|(key, _)| key == self.audio[i].input) {
                self.audio.remove(i).stream.stop()?;
            }
        }
        for (input, gain) in options.inputs() {
            if let Some(active) = self.audio.iter_mut().find(|a| a.input == input) {
                active.gain = gain;
                continue;
            }
            let (stream, name) = match input {
                Input::App(pid) => {
                    let display = catalog
                        .display
                        .as_ref()
                        .ok_or("音声の取得に使うディスプレイがありません")?;
                    let app = catalog
                        .apps
                        .iter()
                        .find(|app| app.process_id() == pid)
                        .ok_or("音声を取り込むアプリの一覧を更新してください")?;
                    let stream = Session::start_app_audio(display, app, self.rehearsal).map_err(
                        |error| {
                            format!(
                                "{}の音声を開始できませんでした。{error}",
                                app.application_name()
                            )
                        },
                    )?;
                    (stream, app.application_name())
                }
                Input::Microphone => {
                    let stream=Session::start_microphone(main,self.crop,self.rehearsal).map_err(|error|format!("マイクを開始できませんでした。macOSのマイク許可を確認してください。{error}"))?;
                    (stream, "マイク".into())
                }
            };
            self.audio.push(AudioStream {
                input,
                stream,
                gain,
                name,
            });
        }
        Ok(())
    }

    pub fn failure(&mut self) -> Option<String> {
        if self
            .output
            .as_ref()
            .is_some_and(crate::rehearsal::Output::ended)
        {
            return self.output.take()?.finish().err().map(|e| e.to_string());
        }
        self.streams
            .iter()
            .chain(self.audio.iter().map(|a| &a.stream))
            .find_map(|stream| {
                stream.errors.try_recv().ok().or_else(|| {
                    stream.terminal_event().map(|result| {
                        result.err().unwrap_or_else(|| {
                            "録画がシステムによって終了しました。保存先を確認してください。".into()
                        })
                    })
                })
            })
            .map(|error| match &self.recording {
                Some(rec) => format!("{error} 録画素材の保存先: {}", rec.parts.display()),
                None => error,
            })
    }

    pub fn is_recording(&self) -> bool {
        self.output.is_some() || self.streams.iter().any(Session::is_recording)
    }

    pub fn record(&mut self, directory: &Path, mut layout: Layout) -> Result<()> {
        if self.is_recording() {
            return Err("録画中です".into());
        }
        if self.rehearsal {
            layout.window_crops.clone_from(&self.window_crops);
            let video = self.streams.iter().map(|s| s.video.clone()).collect();
            let mut audio: Vec<_> = self
                .audio
                .iter()
                .map(|a| (a.stream.sound.clone(), a.gain))
                .collect();
            if self.system_audio {
                audio.push((self.streams[0].sound.clone(), 100));
            }
            self.output = Some(crate::rehearsal::Output::start(
                capture::recording_path(directory)?,
                layout,
                video,
                audio,
            )?);
            return Ok(());
        }
        if self.streams.len() == 1 && self.audio.is_empty() && self.window_crops[0].is_none() {
            return self.streams[0].record(directory);
        }
        layout.window_crops.clone_from(&self.window_crops);
        let ffmpeg = composition::ffmpeg()?;
        let output = capture::recording_path(directory)?;
        let parts = output.with_extension("parts");
        std::fs::create_dir(&parts)?;
        for (index, stream) in self.streams.iter_mut().enumerate() {
            if let Err(error) = stream.record_to(parts.join(format!("source-{index}.mp4"))) {
                return Err(format!("{error} 録画素材の保存先: {}", parts.display()).into());
            }
        }
        for (index, AudioStream { stream, name, .. }) in self.audio.iter_mut().enumerate() {
            if let Err(error) = stream.record_to(parts.join(format!("audio-{index}.mp4"))) {
                return Err(format!(
                    "{name}の録画開始に失敗しました。{error} 録画素材の保存先: {}",
                    parts.display()
                )
                .into());
            }
        }
        self.recording = Some(CompositeRecording {
            layout,
            ffmpeg,
            output,
            parts,
        });
        Ok(())
    }

    pub fn finish(&mut self) -> Result<PathBuf> {
        if let Some(output) = self.output.take() {
            return Ok(output.finish()?);
        }
        if self.streams.len() == 1 && self.audio.is_empty() && self.window_crops[0].is_none() {
            return self.streams[0].finish();
        }
        let recording = self.recording.take().ok_or("録画がありません")?;
        // Finalize all streams even if one output fails.
        let clips: Vec<_> = self.streams.iter_mut().map(Session::finish_clip).collect();
        let audio: Vec<_> = self
            .audio
            .iter_mut()
            .map(|a| (a.stream.finish_clip(), a.gain, a.name.as_str()))
            .collect();
        let result = (|| -> Result<()> {
            let clips = clips
                .into_iter()
                .map(|clip| {
                    let (path, start) = clip?;
                    Ok((
                        path,
                        start.ok_or("素材の録画開始時刻を取得できませんでした")?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            let staged = recording.parts.join("composite.mp4");
            let mut tracks = Vec::new();
            if self.system_audio && composition::has_audio(&clips[0].0)? {
                tracks.push(composition::AudioTrack {
                    path: clips[0].0.clone(),
                    start: clips[0].1,
                    gain: 100,
                });
            }
            for (clip, gain, name) in audio {
                let (path, start) = clip?;
                if !composition::has_audio(&path)? {
                    return Err(format!("{name}の音声トラックを取得できませんでした。アプリの再生状態やマイクの許可を確認してください。").into());
                }
                let start = start.ok_or("音声の録画開始時刻を取得できませんでした")?;
                tracks.push(composition::AudioTrack { path, start, gain });
            }
            composition::save(
                recording.ffmpeg,
                &clips,
                &tracks,
                &recording.layout,
                self.fps,
                &staged,
            )?;
            std::fs::rename(staged, &recording.output)?;
            Ok(())
        })();
        if let Err(error) = result {
            return Err(format!("{error} 録画素材の保存先: {}", recording.parts.display()).into());
        }
        for index in 0..self.streams.len() {
            let _ = std::fs::remove_file(recording.parts.join(format!("source-{index}.mp4")));
        }
        for index in 0..self.audio.len() {
            let _ = std::fs::remove_file(recording.parts.join(format!("audio-{index}.mp4")));
        }
        if let Err(error) = std::fs::remove_dir(&recording.parts) {
            return Err(format!(
                "動画は保存しましたが、一時素材を削除できませんでした。{} {error}",
                recording.parts.display()
            )
            .into());
        }
        Ok(recording.output)
    }

    pub fn stop(self) -> Result<()> {
        let results: Vec<_> = self
            .streams
            .into_iter()
            .chain(self.audio.into_iter().map(|a| a.stream))
            .map(Session::stop)
            .collect();
        results.into_iter().collect::<Result<Vec<_>>>()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio_inputs_skip_zero_and_keep_their_identity() {
        let mut mix = AudioOptions {
            apps: vec![(4, 0), (9, 61)],
            microphone: Some(82),
        };
        assert_eq!(
            mix.inputs().collect::<Vec<_>>(),
            [(Input::App(9), 61), (Input::Microphone, 82)]
        );
        mix.apps[0].1 = 25;
        mix.microphone = Some(0);
        assert_eq!(
            mix.inputs().collect::<Vec<_>>(),
            [(Input::App(4), 25), (Input::App(9), 61)]
        );
    }
}
