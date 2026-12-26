//! Local real-time output. No network endpoints or per-source files.
mod audio;
mod encoder;
mod video;

use crate::layout::Layout;
use audio::Track;
use encoder::Encoder;
use screencapturekit::cm::{CMClock, CMSampleBuffer};
use std::{
    collections::VecDeque,
    io,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

pub const FPS: u32 = 30;
const SAMPLES: usize = 48000 / FPS as usize;

#[derive(Clone, Default)]
pub struct Feed(Arc<Mutex<VecDeque<Arc<CMSampleBuffer>>>>);
impl Feed {
    pub fn push(&self, sample: Arc<CMSampleBuffer>, limit: usize) {
        let mut q = self.0.lock().unwrap();
        if q.len() >= limit {
            q.pop_front();
        }
        q.push_back(sample);
    }
    fn at(&self, time: f64) -> Option<Arc<CMSampleBuffer>> {
        let q = self.0.lock().unwrap();
        q.iter()
            .rev()
            .find(|s| {
                s.presentation_timestamp()
                    .as_seconds()
                    .is_some_and(|pts| pts <= time)
            })
            .or_else(|| q.front())
            .cloned()
    }
    fn pop(&self) -> Option<Arc<CMSampleBuffer>> {
        self.0.lock().unwrap().pop_front()
    }
}

#[cfg(test)]
type SlowFrames = Arc<Mutex<std::collections::HashSet<usize>>>;

pub struct Output {
    #[cfg(test)]
    slow: SlowFrames,
    stop: mpsc::Sender<Instant>,
    worker: Option<thread::JoinHandle<io::Result<PathBuf>>>,
}

impl Output {
    pub fn start(
        path: PathBuf,
        layout: Layout,
        video: Vec<Feed>,
        audio: Vec<(Feed, u8)>,
    ) -> io::Result<Self> {
        if video.iter().any(|feed| feed.at(f64::MAX).is_none()) {
            return Err(io::Error::other(
                "すべての映像が表示されてから開始してください",
            ));
        }
        let encoder = Encoder::start(&path, layout.size, !audio.is_empty())?;
        let (stop, rx) = mpsc::channel();
        #[cfg(test)]
        let slow = SlowFrames::default();
        #[cfg(test)]
        let measured = slow.clone();
        let worker = thread::Builder::new()
            .name("local-rehearsal".into())
            .spawn(move || {
                render(
                    encoder,
                    layout,
                    video,
                    audio,
                    rx,
                    #[cfg(test)]
                    measured,
                )
                .map_err(|e| {
                    io::Error::other(format!("リハーサルの出力エラー: {e} · {}", path.display()))
                })
            })?;
        Ok(Self {
            stop,
            #[cfg(test)]
            slow,
            worker: Some(worker),
        })
    }

    pub fn ended(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| w.is_finished())
    }

    pub fn finish(mut self) -> io::Result<PathBuf> {
        let _ = self.stop.send(Instant::now());
        self.worker
            .take()
            .unwrap()
            .join()
            .map_err(|_| io::Error::other("リハーサルが異常終了しました"))?
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = self.stop.send(Instant::now());
            let _ = worker.join();
        }
    }
}

fn render(
    mut encoder: Encoder,
    layout: Layout,
    video: Vec<Feed>,
    audio: Vec<(Feed, u8)>,
    stop: mpsc::Receiver<Instant>,
    #[cfg(test)] slow: SlowFrames,
) -> io::Result<PathBuf> {
    let mut canvas = vec![0; layout.size[0] as usize * layout.size[1] as usize * 4];
    let mut tracks: Vec<_> = audio
        .into_iter()
        .map(|(feed, gain)| Track::new(feed, gain))
        .collect();
    let epoch = CMClock::host_time_clock()
        .time()
        .as_seconds()
        .ok_or_else(|| io::Error::other("録画時刻を取得できません"))?;
    let start = Instant::now();
    #[cfg(test)]
    let mut timings = Vec::new();
    let mut until = None;
    for index in 0u64.. {
        let t = index as f64 / FPS as f64;
        // Allow audio callbacks to arrive before finalizing this time slice.
        let deadline = start + Duration::from_secs_f64(t + 0.065);
        if until.is_none() {
            match stop.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(end) => until = Some(end.saturating_duration_since(start).as_secs_f64()),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        if index > 0 && until.is_some_and(|end| t >= end) {
            break;
        }
        if deadline.elapsed() > Duration::from_secs(2) {
            return Err(io::Error::other(
                "合成が追いつきません。解像度を下げてください",
            ));
        }
        #[cfg(test)]
        let tick = Instant::now();
        video::compose(&layout, &video, epoch + t, &mut canvas)?;
        let mut mix = [[0.; 2]; SAMPLES];
        for track in &mut tracks {
            track.render(epoch, (index * SAMPLES as u64) as i64, &mut mix)?;
        }
        encoder.write(&canvas, &mix)?;
        #[cfg(test)]
        timings.push(tick.elapsed());
    }
    #[cfg(test)]
    {
        slow.lock().unwrap().extend(
            timings
                .iter()
                .enumerate()
                .filter_map(|(i, t)| (t.as_secs_f64() > 1. / FPS as f64).then_some(i)),
        );
        sync_test::report_ticks(timings);
    }
    let path = encoder.finish()?;
    if tracks.iter().any(|t| !t.received) {
        return Err(io::Error::other(
            "音声を受信できなかった入力があります。保存動画の音声を確認してください",
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod sync_test;
#[cfg(test)]
mod tests;
