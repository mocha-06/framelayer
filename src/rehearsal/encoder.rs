use std::{
    io::{self, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    time::{Duration, Instant},
};

use super::{FPS, SAMPLES};
use crate::composition;

// Private, full-duplex socket pairs let FFmpeg read both inherited descriptors.
// Neither input has a pathname, a network listener or a temporary media file.
fn pipe() -> io::Result<(UnixStream, Stdio)> {
    let (writer, reader) = UnixStream::pair()?;
    writer.set_write_timeout(Some(Duration::from_secs(3)))?;
    Ok((writer, Stdio::from(OwnedFd::from(reader))))
}

pub(super) struct Encoder {
    child: Child,
    video: Option<UnixStream>,
    audio: Option<UnixStream>,
    path: PathBuf,
    bytes: usize,
}

impl Encoder {
    pub fn start(path: &Path, [w, h]: [u32; 2], sound: bool) -> io::Result<Self> {
        let mut cmd = composition::ffmpeg()?;
        let (video, input) = pipe()?;
        cmd.stdin(input).stderr(Stdio::null()).args([
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-n",
            "-thread_queue_size",
            "3",
            "-f",
            "rawvideo",
            "-pixel_format",
            "bgra",
            "-video_size",
            &format!("{w}x{h}"),
            "-framerate",
            &FPS.to_string(),
            "-i",
            "pipe:0",
        ]);
        let audio = if sound {
            let (audio, channel) = pipe()?;
            cmd.stdout(channel).args([
                "-thread_queue_size",
                "16",
                "-probesize",
                "32",
                "-analyzeduration",
                "1",
                "-f",
                "f32le",
                "-ar",
                "48000",
                "-ac",
                "2",
                "-i",
                "pipe:1",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
            ]);
            Some(audio)
        } else {
            cmd.stdout(Stdio::null());
            None
        };
        let child = cmd
            .args([
                "-c:v",
                "h264_videotoolbox",
                "-allow_sw",
                "1",
                "-realtime",
                "1",
                "-bf",
                "0",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "30",
                "-b:v",
                if w.max(h) >= 3840 { "32M" } else { "12M" },
                "-flush_packets",
                "1",
                "-f",
                "mp4",
            ])
            .arg(path)
            .spawn()?;
        Ok(Self {
            child,
            video: Some(video),
            audio,
            path: path.into(),
            bytes: w as usize * h as usize * 4,
        })
    }

    pub fn write(&mut self, frame: &[u8], mix: &[[f32; 2]; SAMPLES]) -> io::Result<()> {
        if frame.len() != self.bytes {
            return Err(io::Error::other("映像の寸法が一致しません"));
        }
        self.video.as_mut().unwrap().write_all(frame)?;
        if let Some(audio) = &mut self.audio {
            let mut pcm = [0u8; SAMPLES * 8];
            for (out, value) in pcm
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(mix.as_flattened())
            {
                *out = value.clamp(-1., 1.).to_le_bytes();
            }
            audio.write_all(&pcm)?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<PathBuf> {
        self.video.take();
        self.audio.take();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait()? {
                if status.success() && self.path.metadata()?.len() > 0 {
                    return Ok(self.path.clone());
                }
                return Err(io::Error::other(format!(
                    "MP4の書き出しに失敗しました ({status})"
                )));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(io::Error::other("MP4の保存がタイムアウトしました"))
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
