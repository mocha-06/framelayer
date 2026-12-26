use crate::resolution::Resolution;
use std::{path::Path, process::Command, time::Instant};

pub const MAX_SOURCES: usize = 4;

use crate::layout::Layout;
pub fn canvas(resolution: Resolution, source: [u32; 2], count: usize) -> [u32; 2] {
    if count > 1 && resolution == Resolution::Auto {
        return Resolution::FullHd.output_size(source);
    }
    resolution.output_size(source)
}

fn media_tool(name: &str) -> std::io::Result<Command> {
    for executable in [
        name.to_owned(),
        format!("/opt/homebrew/bin/{name}"),
        format!("/usr/local/bin/{name}"),
    ] {
        if Command::new(&executable)
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Ok(Command::new(executable));
        }
    }
    Err(std::io::Error::other(format!(
        "合成録画には{name}が必要です。READMEのインストール手順を確認してください。"
    )))
}

pub fn ffmpeg() -> std::io::Result<Command> {
    media_tool("ffmpeg")
}

fn probe_stream(path: &Path, stream: &str, field: &str) -> std::io::Result<String> {
    let result = media_tool("ffprobe")?
        .args([
            "-v",
            "error",
            "-select_streams",
            stream,
            "-show_entries",
            field,
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()?;
    if !result.status.success() {
        return Err(std::io::Error::other(
            String::from_utf8_lossy(&result.stderr).into_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

pub fn has_audio(path: &Path) -> std::io::Result<bool> {
    Ok(!probe_stream(path, "a:0", "stream=index")?.is_empty())
}

pub struct AudioTrack {
    pub path: std::path::PathBuf,
    pub start: Instant,
    pub gain: u8,
}

pub fn save(
    mut ffmpeg: Command,
    clips: &[(std::path::PathBuf, Instant)],
    audio: &[AudioTrack],
    layout: &Layout,
    fps: u32,
    output: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let latest = clips
        .iter()
        .map(|(_, start)| *start)
        .max()
        .ok_or("録画素材がありません")?;
    ffmpeg.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-n",
        "-filter_complex_threads",
        "2",
    ]);
    let mut filters = Vec::new();
    for (index, (path, start)) in clips.iter().enumerate() {
        ffmpeg.arg("-i").arg(path);
        let delay = latest.duration_since(*start).as_secs_f64();
        let mut transform = String::new();
        if let Some(r) = layout.window_crops[index] {
            transform = format!(",crop={}:{}:{}:{}", r.width, r.height, r.x, r.y);
            if index == 0 {
                let [w, h] = layout.size;
                transform.push_str(&format!(",scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"));
            }
        }
        filters.push(format!(
            "[{index}:v]trim=start={delay:.6},setpts=PTS-STARTPTS{transform},setsar=1[v{index}]"
        ));
    }
    // Keep the main stream's timing even when another layer is at the back.
    let mut base = "v0".to_owned();
    if clips.len() > 1 {
        filters.push("[v0]split[main][clock];[clock]drawbox=color=black:t=fill[bg]".into());
        base = "bg".into();
        for &(index, area) in &layout.areas {
            let next = format!("mix{index}");
            let input = if index == 0 {
                "main".into()
            } else {
                format!("v{index}")
            };
            filters.push(format!("[{input}]scale={}:{},setsar=1[s{index}];[{base}][s{index}]overlay=x={}:y={}:shortest=1[{next}]",area.width,area.height,area.x,area.y));
            base = next;
        }
    }
    let mut audio_labels = String::new();
    for (index, track) in audio.iter().enumerate() {
        let input = clips.len() + index;
        ffmpeg.arg("-i").arg(&track.path);
        let trim = latest.saturating_duration_since(track.start).as_secs_f64();
        let delay = track.start.saturating_duration_since(latest).as_millis();
        let gain = f64::from(track.gain) / 100.;
        filters.push(format!("[{input}:a:0]atrim=start={trim:.6},asetpts=PTS-STARTPTS,aformat=sample_rates=48000:channel_layouts=stereo,adelay={delay}:all=1,volume={gain:.2}[a{index}]"));
        audio_labels.push_str(&format!("[a{index}]"));
    }
    if !audio.is_empty() {
        // Cap silence padding to the duration shared by the video clips.
        let mut duration = f64::INFINITY;
        for (path, start) in clips {
            let length: f64 = probe_stream(path, "v:0", "stream=duration")?.parse()?;
            duration = duration.min(length - latest.duration_since(*start).as_secs_f64());
        }
        if !duration.is_finite() || duration <= 0. {
            return Err("録画素材の共通区間がありません".into());
        }
        filters.push(format!("{audio_labels}amix=inputs={}:duration=longest:normalize=0,alimiter=limit=0.95:level=0:latency=1,apad=whole_dur={duration:.6},atrim=duration={duration:.6}[audio]", audio.len()));
    }
    ffmpeg
        .arg("-filter_complex")
        .arg(filters.join(";"))
        .arg("-map")
        .arg(format!("[{base}]"));
    if !audio.is_empty() {
        ffmpeg.args([
            "-map",
            "[audio]",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-shortest",
        ]);
    }
    let result = ffmpeg
        .args([
            "-c:v",
            "h264_videotoolbox",
            "-allow_sw",
            "1",
            "-pix_fmt",
            "yuv420p",
            "-r",
        ])
        .arg(fps.to_string())
        .args([
            "-b:v",
            if layout.size[0].max(layout.size[1]) >= 3840 {
                "32M"
            } else {
                "12M"
            },
            "-movflags",
            "+faststart",
        ])
        .arg(output)
        .output()?;
    if !result.status.success() {
        return Err(format!(
            "FFmpegで合成できませんでした。{}",
            String::from_utf8_lossy(&result.stderr).trim()
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Layer;

    #[test]
    #[ignore = "requires FFmpeg and VideoToolbox"]
    fn two_grid_cells_and_two_independent_insets_match_saved_pixels() {
        use crate::grid::{Arrangement, Grid};
        let dir = std::env::temp_dir().join(format!("studio-grid-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let start = Instant::now();
        let mut clips = Vec::new();
        for color in ["red", "blue", "lime", "magenta"] {
            let path = dir.join(format!("{color}.mkv"));
            assert!(
                ffmpeg()
                    .unwrap()
                    .args([
                        "-loglevel",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        &format!("color=c={color}:s=320x180:r=30:d=1"),
                        "-c:v",
                        "ffv1"
                    ])
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success()
            );
            clips.push((path, start));
        }
        let mut layers: [Layer; 4] = std::array::from_fn(|i| Layer::new(i, i));
        layers[2].position = [0.05, 0.25];
        layers[3].position = [0.65, 0.5];
        layers[3].scale = 0.2;
        crate::layout::reorder(&mut layers, 3, false);
        let grid = Grid {
            mode: Arrangement::Hybrid(2),
            ratios: [60, 50],
        };
        let layout = Layout::new([320, 180], &layers, grid, |_| [320, 180]);
        let output = dir.join("grid.mp4");
        save(ffmpeg().unwrap(), &clips, &[], &layout, 30, &output).unwrap();
        let frame = ffmpeg()
            .unwrap()
            .args(["-loglevel", "error", "-i"])
            .arg(output)
            .args(["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        assert_eq!(frame.stdout.len(), 320 * 180 * 3);
        for (x, y, expected) in [
            (180, 90, [255, 0, 0]),
            (204, 90, [0, 0, 255]),
            (48, 62, [0, 255, 0]),
            (240, 108, [255, 0, 255]),
            (192, 12, [0, 0, 0]),
        ] {
            let i = (y * 320 + x) * 3;
            let pixel = &frame.stdout[i..i + 3];
            assert!(
                pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 35),
                "{x},{y} = {pixel:?}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requires FFmpeg and VideoToolbox"]
    fn composite_pixels_match_preview_layout() {
        let dir = std::env::temp_dir().join(format!("studio-layout-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut clips = vec![];
        let start = Instant::now();
        for color in ["red", "blue"] {
            let path = dir.join(format!("{color}.mkv"));
            assert!(
                ffmpeg()
                    .unwrap()
                    .args([
                        "-loglevel",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        &format!("color=c=yellow:s=320x180:r=30:d=1,drawbox=x=80:y=46:w=160:h=88:color={color}:t=fill"),
                        "-c:v",
                        "ffv1"
                    ])
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success()
            );
            clips.push((path, start));
        }
        let mut layers = [Layer::new(0, 0), Layer::new(1, 1)];
        layers[0].scale = 0.5;
        layers[1].scale = 0.5;
        layers[1].position = [0.25, 0.25];
        crate::layout::reorder(&mut layers, 1, false);
        let mut layout = Layout::new([320, 180], &layers, Default::default(), |_| [320, 180]);
        let region = crate::crop::Crop::between([0.25, 0.25], [0.75, 0.75])
            .unwrap()
            .window_region([320, 180]);
        assert_eq!(
            region,
            Some(crate::layout::Region {
                x: 80,
                y: 46,
                width: 160,
                height: 88
            })
        );
        layout.window_crops[0] = region;
        let wide =
            crate::crop::Crop::framed([0.5, 0.5], [320, 180], crate::crop::CropKind::Wide(4))
                .unwrap();
        layout.window_crops[1] = Some(wide.window_region([320, 180]).unwrap());
        let output = dir.join("result.mp4");
        save(ffmpeg().unwrap(), &clips, &[], &layout, 30, &output).unwrap();
        let frame = ffmpeg()
            .unwrap()
            .args(["-loglevel", "error", "-i"])
            .arg(output)
            .args(["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        assert_eq!(frame.stdout.len(), 320 * 180 * 3);
        let pixel = |x: usize, y: usize| {
            let i = (y * 320 + x) * 3;
            &frame.stdout[i..i + 3]
        };
        assert!(pixel(110, 70)[0] > 200);
        assert!(pixel(200, 110)[2] > 200);
        assert!(pixel(280, 150).iter().all(|&v| v < 20));
        assert!(pixel(230, 120)[2] > 200);
        assert!(pixel(12, 12)[1] < 40);
        let mut single = Layout::new([320, 180], &layers[..1], Default::default(), |_| [320, 180]);
        single.window_crops[0] = region;
        let main = dir.join("main.mp4");
        save(ffmpeg().unwrap(), &clips[..1], &[], &single, 30, &main).unwrap();
        let frame = ffmpeg()
            .unwrap()
            .args(["-loglevel", "error", "-i"])
            .arg(main)
            .args(["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        assert_eq!(frame.stdout.len(), 320 * 180 * 3);
        assert!(frame.stdout.as_chunks::<3>().0.iter().all(|p| p[1] < 70));
        assert!(frame.stdout[(90 * 320 + 160) * 3] > 200);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
