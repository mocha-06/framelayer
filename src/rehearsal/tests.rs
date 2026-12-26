use super::{FPS, SAMPLES, audio::Packet, encoder::Encoder, video::Frame};
use crate::{composition, layout::Region};

#[test]
fn crop_uses_stride_and_centers_main_without_exposing_outer_pixels() {
    let mut dst = vec![255; 8 * 4 * 4];
    let mut pixels = vec![123; 24 * 4];
    for y in 0..4 {
        pixels[y * 24 + 4..y * 24 + 12].fill(45);
    }
    let frame = Frame {
        data: &pixels,
        stride: 24,
        size: [4, 4],
    };
    let area = Region {
        x: 0,
        y: 0,
        width: 8,
        height: 4,
    };
    let crop = Region {
        x: 1,
        y: 0,
        width: 2,
        height: 4,
    };
    frame
        .paint(&mut dst, [8, 4], area, Some(crop), true)
        .unwrap();
    for row in dst.as_chunks::<32>().0 {
        assert_eq!(&row[12..20], &[45; 8]);
        assert_eq!(&row[..12], &[0; 12]);
        assert_eq!(&row[20..], &[0; 12]);
    }
    assert!(
        frame
            .paint(&mut dst, [8, 4], area, Some(Region { x: 3, ..crop }), true)
            .is_err()
    );
}

#[test]
#[ignore = "requires FFmpeg and VideoToolbox"]
fn local_mp4_has_expected_pixels_gain_and_duration() {
    let path =
        std::env::temp_dir().join(format!("framelayer-rehearsal-{}.mp4", std::process::id()));
    let mut encoder = Encoder::start(&path, [320, 180], true).unwrap();
    let mut canvas = vec![0; 320 * 180 * 4];
    let pixels = [255u8, 0, 0, 255].repeat(80 * 80);
    let frame = Frame {
        data: &pixels,
        size: [80, 80],
        stride: 320,
    };
    let area = Region {
        x: 120,
        y: 40,
        width: 100,
        height: 100,
    };
    for index in 0..FPS as usize {
        canvas.fill(0);
        frame
            .paint(&mut canvas, [320, 180], area, None, false)
            .unwrap();
        let mut mix = [[0.; 2]; SAMPLES];
        let start = (index * SAMPLES) as i64;
        let tone = Packet {
            start,
            samples: (0..SAMPLES)
                .map(|i| {
                    let value = ((start + i as i64) as f32 * std::f32::consts::TAU / 48.).sin();
                    [value, value]
                })
                .collect(),
        };
        tone.mix(start, 0.25, &mut mix);
        tone.mix(start, 0.125, &mut mix);
        encoder.write(&canvas, &mix).unwrap();
    }
    assert_eq!(encoder.finish().unwrap(), path);
    let decode = |args: &[&str]| {
        let result = composition::ffmpeg()
            .unwrap()
            .args(["-loglevel", "error", "-i"])
            .arg(&path)
            .args(args)
            .arg("-")
            .output()
            .unwrap();
        assert!(result.status.success());
        result.stdout
    };
    let video = decode(&["-an", "-pix_fmt", "rgb24", "-f", "rawvideo"]);
    assert_eq!(video.len(), 320 * 180 * 3 * 30);
    assert!(video[(90 * 320 + 160) * 3 + 2] > 210);
    assert!(video[0..3].iter().all(|x| *x < 20));
    let sound = decode(&["-vn", "-f", "f32le", "-ac", "2", "-ar", "48000"]);
    let n = sound.len() / 8;
    assert!(n.abs_diff(48000) <= 1024, "samples={n}");
    let power = sound
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b).powi(2))
        .sum::<f32>()
        / (2 * n) as f32;
    assert!(
        (power.sqrt() - 0.375 / std::f32::consts::SQRT_2).abs() < 0.035,
        "rms={}",
        power.sqrt()
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
#[ignore = "requires FFmpeg and VideoToolbox"]
fn timed_worker_reuses_static_screen_and_finishes_on_stop() {
    use super::{Feed, Output};
    use crate::layout::{Layer, Layout};
    use screencapturekit::{
        cm::{CMSampleBuffer, CMSampleBufferExt, CMTime},
        cv::{CVPixelBuffer, CVPixelBufferLockFlags},
    };
    let size = [1280, 720];
    let buffer = CVPixelBuffer::create(1280, 720, u32::from_be_bytes(*b"BGRA")).unwrap();
    {
        let mut lock = buffer.lock(CVPixelBufferLockFlags::NONE).unwrap();
        // SAFETY: the test owns the packed BGRA buffer exclusively under its write lock.
        unsafe { lock.as_slice_mut() }.unwrap().fill(128);
    }
    let sample =
        CMSampleBuffer::create_for_image_buffer(&buffer, CMTime::ZERO, CMTime::ZERO).unwrap();
    let feed = Feed::default();
    feed.push(std::sync::Arc::new(sample), 3);
    let path = std::env::temp_dir().join(format!("framelayer-clock-{}.mp4", std::process::id()));
    let layout = Layout::new(size, &[Layer::new(0, 0)], Default::default(), |_| size);
    let output = Output::start(path.clone(), layout, vec![feed], vec![]).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(600));
    assert_eq!(output.finish().unwrap(), path);
    let fps = composition::ffmpeg()
        .unwrap()
        .args(["-v", "error", "-i"])
        .arg(&path)
        .args(["-f", "framemd5", "-"])
        .output()
        .unwrap();
    let frames = String::from_utf8(fps.stdout)
        .unwrap()
        .lines()
        .filter(|line| line.starts_with("0,"))
        .count();
    assert!((15..=24).contains(&frames), "{frames} frames");
    std::fs::remove_file(path).unwrap();
}
