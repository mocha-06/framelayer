use crate::{
    crop::{self, Crop},
    rehearsal::Feed,
    resolution::Resolution,
};
use eframe::egui::{self, Color32, ColorImage};
use screencapturekit::cm::{CMSampleBufferExt, CMSampleBufferSCExt};
use screencapturekit::cv::CVPixelBufferLockFlags;
use screencapturekit::prelude::*;
use screencapturekit::recording_output::{
    RecordingCallbacks, SCRecordingOutput, SCRecordingOutputCodec, SCRecordingOutputConfiguration,
    SCRecordingOutputFileType,
};
use screencapturekit::stream::StreamCallbacks;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub type Frames = Arc<Mutex<Vec<Option<ColorImage>>>>;

pub enum Target {
    Display(SCDisplay, Vec<SCRunningApplication>),
    Window(SCWindow),
}

pub struct Source {
    pub name: String,
    pub source_size: [u32; 2],
    target: Target,
}

impl Source {
    pub fn is_display(&self) -> bool {
        matches!(self.target, Target::Display(..))
    }

    pub fn display_pixels(&self) -> Option<[u32; 2]> {
        let Target::Display(display, _) = &self.target else {
            return None;
        };
        let filter = self.filter().ok()?;
        let scale = f64::from(filter.point_pixel_scale());
        if !scale.is_finite() || scale <= 0. {
            return None;
        }
        let size = display.frame().size;
        Some([size.width, size.height].map(|points| (points * scale).round() as u32))
    }

    fn source_rect(&self, crop: Crop) -> Result<screencapturekit::cg::CGRect> {
        let Target::Display(display, _) = &self.target else {
            return Err("範囲選択にはディスプレイを選んでください".into());
        };
        let frame = display.frame().size;
        let x = f64::from(crop.min[0]) * frame.width;
        let y = f64::from(crop.min[1]) * frame.height;
        let width = f64::from(crop.max[0] - crop.min[0]) * frame.width;
        let height = f64::from(crop.max[1] - crop.min[1]) * frame.height;
        if width < 2. || height < 2. {
            return Err("録画範囲が小さすぎます".into());
        }
        Ok(screencapturekit::cg::CGRect::new(x, y, width, height))
    }

    fn filter(&self) -> Result<SCContentFilter> {
        Ok(match &self.target {
            Target::Display(display, apps) => SCContentFilter::create()
                .with_display(display)
                .with_excluding_applications(&apps.iter().collect::<Vec<_>>(), &[])
                .build()?,
            Target::Window(window) => SCContentFilter::create().with_window(window).build()?,
        })
    }
}

#[derive(Default)]
pub struct Catalog {
    pub sources: Vec<Source>,
    pub apps: Vec<SCRunningApplication>,
    pub display: Option<SCDisplay>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct AudioOptions {
    pub apps: Vec<(i32, u8)>,
    pub microphone: Option<u8>,
}

pub fn sources() -> Result<Catalog> {
    let content = SCShareableContent::create()
        .with_exclude_desktop_windows(true)
        .with_on_screen_windows_only(true)
        .get()?;
    let pid = std::process::id() as i32;
    let studio: Vec<_> = content
        .applications()
        .into_iter()
        .filter(|a| a.process_id() == pid)
        .collect();
    let displays = content.displays();
    let display = displays.first().cloned();
    let mut apps: Vec<_> = content
        .applications()
        .into_iter()
        .filter(|app| app.process_id() != pid && !app.application_name().is_empty())
        .collect();
    apps.sort_by_key(SCRunningApplication::application_name);
    let mut seen = std::collections::HashSet::new();
    apps.retain(|app| seen.insert(app.process_id()));
    let mut sources = Vec::new();
    for (index, display) in displays.into_iter().enumerate() {
        sources.push(Source {
            name: format!("ディスプレイ {}", index + 1),
            source_size: [display.width(), display.height()],
            target: Target::Display(display, studio.clone()),
        });
    }
    let mut windows = Vec::new();
    for window in content.windows() {
        if window.window_layer() != 0 {
            continue;
        }
        let Some(title) = window.title().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let Some(app) = window.owning_application() else {
            continue;
        };
        if app.process_id() == pid {
            continue;
        }
        let frame = window.frame().size;
        if frame.width < 2.0 || frame.height < 2.0 {
            continue;
        }
        windows.push(Source {
            name: format!("{} · {title}", app.application_name()),
            source_size: [frame.width as u32, frame.height as u32],
            target: Target::Window(window),
        });
    }
    windows.sort_by(|a, b| a.name.cmp(&b.name));
    sources.extend(windows);
    Ok(Catalog {
        sources,
        apps,
        display,
    })
}

fn preview_image(
    bytes: &[u8],
    width: usize,
    height: usize,
    stride: usize,
    region: Option<crate::layout::Region>,
) -> Option<ColorImage> {
    if width == 0
        || height == 0
        || stride < width.checked_mul(4)?
        || bytes.len() < stride.checked_mul(height)?
    {
        return None;
    }
    let (left, top, width, height) = if let Some(r) = region {
        if r.x + r.width > width as u32 || r.y + r.height > height as u32 {
            return None;
        }
        (
            r.x as usize,
            r.y as usize,
            r.width as usize,
            r.height as usize,
        )
    } else {
        (0, 0, width, height)
    };
    let step = width.div_ceil(800).max(height.div_ceil(600));
    let size = [width.div_ceil(step), height.div_ceil(step)];
    let mut pixels = Vec::with_capacity(size[0] * size[1]);
    for row in bytes
        .chunks_exact(stride)
        .skip(top)
        .take(height)
        .step_by(step)
    {
        pixels.extend(
            row[left * 4..(left + width) * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .step_by(step)
                .map(|p| Color32::from_rgb(p[2], p[1], p[0])),
        );
    }
    Some(ColorImage { size, pixels })
}

pub struct CaptureOptions {
    pub rehearsal: bool,
    pub audio: bool,
    pub cursor: bool,
    pub fps: u32,
    pub resolution: Resolution,
    pub crop: Option<Crop>,
}

pub struct Session {
    pub video: Feed,
    pub sound: Feed,
    stream: SCStream,
    pub errors: mpsc::Receiver<String>,
    recording: Option<Recording>,
}

struct Recording {
    output: SCRecordingOutput,
    path: PathBuf,
    terminal: mpsc::Receiver<std::result::Result<(), String>>,
    started: mpsc::Receiver<Instant>,
}

impl Session {
    pub fn start(
        source: &Source,
        options: CaptureOptions,
        area: Option<[u32; 2]>,
        window_crop: Option<crate::layout::Region>,
        slot: usize,
        frames: Frames,
        ctx: egui::Context,
    ) -> Result<Self> {
        let filter = source.filter()?;
        let [w, h] = area.unwrap_or_else(|| {
            options
                .resolution
                .output_size(crop::source_size(options.crop, source.source_size))
        });
        let mut config = SCStreamConfiguration::new()
            .with_width(w)
            .with_height(h)
            .with_fps(options.fps)
            .with_pixel_format(PixelFormat::BGRA)
            .with_shows_cursor(options.cursor)
            .with_captures_audio(options.audio)
            .with_excludes_current_process_audio(true);
        if options.rehearsal {
            config = config.with_queue_depth(6);
        }
        if let Some(crop) = options.crop {
            config.set_source_rect(source.source_rect(crop)?);
        }
        if options.crop.is_some() || area.is_some() || options.resolution != Resolution::Auto {
            config.set_preserves_aspect_ratio(true)?;
            config.set_scales_to_fit(true);
            config.set_background_color(0., 0., 0.);
        }
        let (notify, errors) = mpsc::channel();
        let delegate = StreamCallbacks::new().on_error(move |e| {
            let _ = notify.send(e.to_string());
        });
        let mut stream = SCStream::new_with_delegate(&filter, &config, delegate)?;
        let video = Feed::default();
        let tap = options.rehearsal.then(|| video.clone());
        let sound = Self::audio_feed(&mut stream, options.rehearsal && options.audio, false)?;
        let last = Mutex::new(None::<Instant>);
        stream.add_output_handler(
            move |sample: CMSampleBuffer, _| {
                if sample.frame_status().is_some_and(|s| !s.has_content()) {
                    return;
                }
                let held;
                let sample = if let Some(feed) = &tap {
                    held = Arc::new(sample);
                    feed.push(held.clone(), 3);
                    held.as_ref()
                } else {
                    &sample
                };
                let mut last = last.lock().unwrap();
                if last.is_some_and(|t| t.elapsed() < Duration::from_millis(65)) {
                    return;
                }
                let Some(buffer) = sample.pixel_buffer() else {
                    return;
                };
                let Ok(guard) = buffer.lock(CVPixelBufferLockFlags::READ_ONLY) else {
                    return;
                };
                // BGRA is a single packed plane. The read lock covers all accesses to its bytes.
                let Some(bytes) = (unsafe { guard.as_slice() }) else {
                    return;
                };
                if let Some(image) = preview_image(
                    bytes,
                    guard.width(),
                    guard.height(),
                    guard.bytes_per_row(),
                    window_crop,
                ) {
                    if let Some(frame) = frames.lock().unwrap().get_mut(slot) {
                        *frame = Some(image);
                    }
                    *last = Some(Instant::now());
                    ctx.request_repaint();
                }
            },
            SCStreamOutputType::Screen,
        )?;
        stream.start_capture()?;
        Ok(Self {
            video,
            sound,
            stream,
            errors,
            recording: None,
        })
    }

    fn audio_feed(stream: &mut SCStream, enabled: bool, microphone: bool) -> Result<Feed> {
        let feed = Feed::default();
        if enabled {
            let tap = feed.clone();
            let kind = if microphone {
                SCStreamOutputType::Microphone
            } else {
                SCStreamOutputType::Audio
            };
            stream.add_output_handler(
                move |sample: CMSampleBuffer, _| tap.push(Arc::new(sample), 32),
                kind,
            )?;
        }
        Ok(feed)
    }

    pub fn start_app_audio(
        display: &SCDisplay,
        app: &SCRunningApplication,
        rehearsal: bool,
    ) -> Result<Self> {
        let filter = SCContentFilter::create()
            .with_display(display)
            .with_including_applications(&[app], &[])
            .build()?;
        Self::start_audio(filter, false, None, rehearsal)
    }

    pub fn start_microphone(source: &Source, crop: Option<Crop>, rehearsal: bool) -> Result<Self> {
        let rect = crop.map(|crop| source.source_rect(crop)).transpose()?;
        Self::start_audio(source.filter()?, true, rect, rehearsal)
    }

    fn start_audio(
        filter: SCContentFilter,
        microphone: bool,
        rect: Option<screencapturekit::cg::CGRect>,
        rehearsal: bool,
    ) -> Result<Self> {
        let mut config = SCStreamConfiguration::new()
            .with_width(128)
            .with_height(72)
            .with_fps(30)
            .with_shows_cursor(false)
            .with_excludes_current_process_audio(true)
            .with_captures_audio(!microphone);
        if let Some(rect) = rect {
            config.set_source_rect(rect);
        }
        if microphone {
            config.set_captures_microphone(true)?;
        }
        let (notify, errors) = mpsc::channel();
        let delegate = StreamCallbacks::new().on_error(move |error| {
            let _ = notify.send(error.to_string());
        });
        let mut stream = SCStream::new_with_delegate(&filter, &config, delegate)?;
        stream.add_output_handler(|_: CMSampleBuffer, _| {}, SCStreamOutputType::Screen)?;
        let sound = Self::audio_feed(&mut stream, rehearsal, microphone)?;
        stream.start_capture()?;
        Ok(Self {
            video: Feed::default(),
            sound,
            stream,
            errors,
            recording: None,
        })
    }

    pub fn record(&mut self, directory: &Path) -> Result<()> {
        if self.recording.is_some() {
            return Err("録画中です".into());
        }
        self.record_to(recording_path(directory)?)
    }

    pub fn record_to(&mut self, path: PathBuf) -> Result<()> {
        let config = SCRecordingOutputConfiguration::new()?
            .with_output_url(&path)?
            .with_video_codec(SCRecordingOutputCodec::H264)
            .with_output_file_type(SCRecordingOutputFileType::MP4);
        let (send, terminal) = mpsc::channel();
        let finished = send.clone();
        let (start, started) = mpsc::channel();
        let callbacks = RecordingCallbacks::new()
            .on_start(move || {
                let _ = start.send(Instant::now());
            })
            .on_finish(move || {
                let _ = finished.send(Ok(()));
            })
            .on_fail(move |error| {
                let _ = send.send(Err(error));
            });
        let output = SCRecordingOutput::new_with_delegate(&config, callbacks)
            .ok_or("録画には macOS 15 以降が必要です")?;
        self.stream.add_recording_output(&output)?;
        self.recording = Some(Recording {
            output,
            path,
            terminal,
            started,
        });
        Ok(())
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn terminal_event(&self) -> Option<std::result::Result<(), String>> {
        self.recording.as_ref()?.terminal.try_recv().ok()
    }

    pub fn finish(&mut self) -> Result<PathBuf> {
        self.finish_clip().map(|(path, _)| path)
    }

    pub fn finish_clip(&mut self) -> Result<(PathBuf, Option<Instant>)> {
        let rec = self.recording.as_ref().ok_or("録画が開始されていません")?;
        self.stream.remove_recording_output(&rec.output)?;
        let rec = self.recording.take().unwrap();
        rec.terminal.recv_timeout(Duration::from_secs(10))??;
        if std::fs::metadata(&rec.path)?.len() == 0 {
            return Err("録画ファイルが空です".into());
        }
        Ok((rec.path, rec.started.try_recv().ok()))
    }

    pub fn stop(self) -> Result<()> {
        self.stream.stop_capture()?;
        Ok(())
    }
}

pub fn recording_path(directory: &Path) -> Result<PathBuf> {
    if directory == crate::destination::standard() {
        std::fs::create_dir_all(directory)
            .map_err(|e| format!("保存先を作成できません。{} · {e}", directory.display()))?;
    }
    crate::destination::validate(directory)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    Ok(directory.join(format!(
        "{}-{stamp}-{}.mp4",
        crate::APP_NAME,
        std::process::id()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_keeps_directory_and_uses_display_name() {
        let dir = std::env::temp_dir();
        let path = recording_path(&dir).unwrap();
        assert_eq!(path.parent(), Some(dir.as_path()));
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("FrameLayer-")
        );
        assert_eq!(path.extension().unwrap(), "mp4");
    }

    #[test]
    fn preview_skips_row_padding_and_converts_bgra() {
        let bytes = [3, 2, 1, 0, 99, 99, 99, 99, 6, 5, 4, 0, 99, 99, 99, 99];
        let image = preview_image(&bytes, 1, 2, 8, None).unwrap();
        assert_eq!(
            image.pixels,
            [Color32::from_rgb(1, 2, 3), Color32::from_rgb(4, 5, 6)]
        );
        assert!(preview_image(&bytes[..10], 1, 2, 8, None).is_none());
    }

    #[test]
    fn window_preview_excludes_pixels_outside_crop() {
        let mut bgra = vec![0; 8 * 8 * 4];
        for y in 2..6 {
            for x in 2..6 {
                bgra[(y * 8 + x) * 4 + 2] = 255;
            }
        }
        let region = Crop::between([0.25, 0.25], [0.75, 0.75])
            .unwrap()
            .window_region([8, 8]);
        let image = preview_image(&bgra, 8, 8, 32, region).unwrap();
        assert_eq!(image.size, [4, 4]);
        assert!(image.pixels.iter().all(|p| *p == Color32::RED));
    }
}
