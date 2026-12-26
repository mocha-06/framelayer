mod motion;
mod pcm;
use super::{FPS, Feed, Output};
use crate::{
    composition,
    grid::{Arrangement, Grid},
    layout::{Layer, Layout},
};
use screencapturekit::{
    cm::{CMClock, CMSampleBuffer, CMSampleBufferExt, CMTime},
    cv::{CVPixelBuffer, CVPixelBufferLockFlags},
};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) fn report_ticks(mut values: Vec<Duration>) {
    values.sort_unstable();
    let n = values.len();
    if n > 0 {
        eprintln!(
            "frames={n} compose+write p50={:?} p95={:?} max={:?} over_budget={}",
            values[n / 2],
            values[n * 95 / 100],
            values[n - 1],
            values.iter().filter(|d| d.as_secs_f64() > 1. / 30.).count()
        );
    }
}

fn usage(who: i32) -> (f64, f64) {
    let mut data = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage initializes the output struct on success.
    let r = unsafe {
        assert_eq!(libc::getrusage(who, data.as_mut_ptr()), 0);
        data.assume_init()
    };
    let sec = |v: libc::timeval| v.tv_sec as f64 + v.tv_usec as f64 / 1e6;
    (
        sec(r.ru_utime) + sec(r.ru_stime),
        r.ru_maxrss as f64 / 1048576.,
    )
}

fn picture(luma: u8) -> CVPixelBuffer {
    let b = CVPixelBuffer::create(1920, 1080, u32::from_be_bytes(*b"BGRA")).unwrap();
    let mut guard = b.lock(CVPixelBufferLockFlags::NONE).unwrap();
    // SAFETY: packed BGRA under an exclusive write lock, before sharing.
    unsafe { guard.as_slice_mut() }.unwrap().fill(luma);
    drop(guard);
    b
}

#[test]
#[ignore = "real-time Mac measurement, requires FFmpeg and VideoToolbox"]
fn rehearsal_sync_load() {
    measure(false);
}

#[test]
#[ignore = "real-time motion measurement, requires FFmpeg and VideoToolbox"]
fn rehearsal_motion_load() {
    measure(true);
}

fn measure(moving: bool) {
    let seconds =
        std::env::var("FRAMELAYER_TEST_SECONDS").map_or(300, |n| n.parse::<usize>().unwrap());
    assert!((5..=1800).contains(&seconds));
    let path = std::env::temp_dir().join(format!("framelayer-sync-{}.mp4", std::process::id()));
    let layers: [Layer; 4] = std::array::from_fn(|i| Layer::new(i, i));
    let grid = Grid {
        mode: Arrangement::Hybrid(2),
        ..Default::default()
    };
    let layout = Layout::new([1920, 1080], &layers, grid, |_| [1920, 1080]);
    let areas = layout.areas.clone();
    let pattern = moving.then(motion::Pattern::new);
    let images = (!moving).then(|| {
        [
            picture(16),
            picture(235),
            picture(75),
            picture(120),
            picture(170),
        ]
    });
    let signals = [pcm::Signal::new(48000, 0), pcm::Signal::new(44100, 1)];
    let audio = [Feed::default(), Feed::default()];
    let video: Vec<_> = (0..4).map(|_| Feed::default()).collect();
    let publish = |pts, id, flash: bool| {
        for (i, feed) in video.iter().enumerate() {
            let generated;
            let image = if let Some(pattern) = &pattern {
                generated = pattern.frame(i, id, flash);
                &generated
            } else {
                &images.as_ref().unwrap()[if i == 0 { flash as usize } else { i + 1 }]
            };
            let frame =
                CMSampleBuffer::create_for_image_buffer(image, pts, CMTime::new(1, 30)).unwrap();
            feed.push(Arc::new(frame), 3);
        }
    };
    let clock = CMClock::host_time_clock();
    publish(clock.time(), 0, false);
    let before = [usage(libc::RUSAGE_SELF), usage(libc::RUSAGE_CHILDREN)];
    let output = Output::start(
        path.clone(),
        layout,
        video.clone(),
        audio.iter().cloned().map(|a| (a, 75)).collect(),
    )
    .unwrap();
    let epoch = clock.time().as_seconds().unwrap();
    let start = Instant::now();
    for i in 0..seconds * FPS as usize {
        let t = i as f64 / FPS as f64;
        let pts = CMTime::from_seconds(epoch + t, 1_000_000_000);
        let flash = (30..33).contains(&(i % 150));
        publish(pts, i, flash);
        std::thread::sleep(
            (start + Duration::from_secs_f64(t + 1. / 30.))
                .saturating_duration_since(Instant::now()),
        );
        for (feed, signal) in audio.iter().zip(&signals) {
            feed.push(Arc::new(signal.sample(pts, flash)), 32);
        }
        if output.ended() {
            break;
        }
        if (i + 1) % 1800 == 0 {
            eprintln!("elapsed={:.1}s", start.elapsed().as_secs_f64());
        }
    }
    let slow = output.slow.clone();
    output.finish().unwrap();
    let elapsed = start.elapsed().as_secs_f64();
    for (who, old) in [libc::RUSAGE_SELF, libc::RUSAGE_CHILDREN]
        .into_iter()
        .zip(before)
    {
        let (cpu, rss) = usage(who);
        eprintln!(
            "who={who} CPU={:.2}% peak_RSS={rss:.1}MiB elapsed={elapsed:.3}s",
            (cpu - old.0) * 100. / elapsed
        );
    }
    if moving {
        motion::inspect(&path, &areas, seconds * FPS as usize, &slow.lock().unwrap());
    }
    inspect(&path, seconds);
    std::fs::remove_file(path).unwrap();
}
fn inspect(path: &Path, seconds: usize) {
    let decode = |args: &[&str]| {
        let out = composition::ffmpeg()
            .unwrap()
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(args)
            .arg("-")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    let video = decode(&[
        "-an",
        "-vf",
        "crop=8:8:476:536,format=gray",
        "-f",
        "rawvideo",
    ]);
    let audio = decode(&["-vn", "-ar", "6000", "-ac", "2", "-f", "s16le"]);
    let frames = video.len() / 64;
    let count = seconds * 30;
    assert!(frames.abs_diff(count) <= 2, "{frames}/{count}");
    assert!((audio.len() / 4).abs_diff(frames * 200) <= 150);
    let mut previous = false;
    let mut flashes = Vec::new();
    for (i, frame) in video.as_chunks::<64>().0.iter().enumerate() {
        let on = frame[0] > 128;
        if on && !previous {
            flashes.push(i as i64 * 200);
        }
        previous = on;
    }
    let expected = (0..seconds).filter(|s| s % 5 == 1).count();
    assert_eq!(flashes.len(), expected);
    for ch in [0, 2] {
        let mut beeps = Vec::new();
        let mut last = -6000;
        for (i, pair) in audio.as_chunks::<4>().0.iter().enumerate() {
            if i16::from_le_bytes([pair[ch], pair[ch + 1]]).unsigned_abs() > 2000 {
                if i as i64 - last > 600 {
                    beeps.push(i as i64);
                }
                last = i as i64;
            }
        }
        assert_eq!(beeps.len(), expected);
        let diff: Vec<_> = beeps.iter().zip(&flashes).map(|(a, v)| a - v).collect();
        let max = diff.iter().map(|d| d.abs()).max().unwrap();
        let drift = diff.last().unwrap() - diff[0];
        eprintln!(
            "channel={} markers={expected} first={:.2}ms last={:.2}ms max_abs={:.2}ms drift={:.2}ms",
            ch / 2,
            diff[0] as f64 / 6.,
            *diff.last().unwrap() as f64 / 6.,
            max as f64 / 6.,
            drift as f64 / 6.
        );
        assert!(max <= 200 && drift.abs() <= 200);
    }
}
