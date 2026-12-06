//! Everything that talks to ffmpeg, ffprobe and ffplay.

use anyhow::{anyhow, bail, Context, Result};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    File(String),
    Url(String),
    /// Camera index: avfoundation device on macOS, /dev/videoN on Linux.
    Webcam(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub width: usize,
    pub height: usize,
    pub fps: f64,
    pub duration: Option<f64>,
    pub has_audio: bool,
}

/// One decoded frame: packed RGB24 and its presentation time in seconds.
pub struct Frame {
    pub pts: f64,
    pub rgb: Vec<u8>,
}

pub fn parse_source(s: &str) -> Source {
    if s == "webcam" {
        return Source::Webcam(0);
    }
    if let Some(n) = s.strip_prefix("webcam:").and_then(|n| n.parse().ok()) {
        return Source::Webcam(n);
    }
    if s.contains("://") {
        return Source::Url(s.to_string());
    }
    Source::File(s.to_string())
}

impl Source {
    pub fn is_live(&self) -> bool {
        matches!(self, Source::Webcam(_))
    }

    /// The `-f ... -i ...` arguments that open this source.
    pub fn input_args(&self) -> Vec<String> {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        match self {
            Source::File(p) | Source::Url(p) => v(&["-i", p]),
            Source::Webcam(n) if cfg!(target_os = "macos") => v(&[
                "-f",
                "avfoundation",
                "-framerate",
                "30",
                "-i",
                &format!("{n}:none"),
            ]),
            Source::Webcam(n) => v(&["-f", "v4l2", "-i", &format!("/dev/video{n}")]),
        }
    }

    /// Something ffplay can open for audio, if this source has a separate audio path.
    fn audio_input(&self) -> Option<&str> {
        match self {
            Source::File(p) | Source::Url(p) => Some(p),
            Source::Webcam(_) => None,
        }
    }
}

/// Page URLs (YouTube and similar) are turned into a direct media URL with yt-dlp
/// when it is installed. Direct media URLs and files pass through unchanged.
pub fn resolve(src: Source) -> Result<Source> {
    let Source::Url(url) = &src else {
        return Ok(src);
    };
    let page = ["youtube.com/", "youtu.be/", "vimeo.com/", "twitch.tv/"]
        .iter()
        .any(|h| url.contains(h));
    if !page {
        return Ok(src);
    }
    let out = Command::new("yt-dlp")
        .args(["-g", "-f", "best[height<=720]/best", "--no-playlist", url])
        .stdin(Stdio::null())
        .output()
        .map_err(|_| anyhow!("{url} is a web page, not a media file; install yt-dlp to play it"))?;
    if !out.status.success() {
        bail!(
            "yt-dlp failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let direct = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    if direct.is_empty() {
        bail!("yt-dlp returned no media URL for {url}");
    }
    Ok(Source::Url(direct))
}

fn install_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "brew install ffmpeg"
    } else if cfg!(windows) {
        "winget install ffmpeg"
    } else {
        "sudo apt install ffmpeg (or your package manager's ffmpeg)"
    }
}

/// Check that `bin` runs, with an install hint if it does not.
pub fn require(bin: &str) -> Result<()> {
    let ok = Command::new(bin)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        Ok(())
    } else {
        bail!("{bin} not found; install ffmpeg with: {}", install_hint())
    }
}

pub fn available(bin: &str) -> bool {
    require(bin).is_ok()
}

fn parse_rate(s: &str) -> Option<f64> {
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
    (d > 0.0 && n > 0.0).then_some(n / d)
}

/// Parse `ffprobe -of default=nw=1` output listing streams then format duration.
pub fn parse_probe(text: &str) -> Result<Meta> {
    let mut kind = "";
    let (mut width, mut height, mut avg, mut r) = (None, None, None, None);
    let (mut duration, mut has_audio, mut seen_video) = (None, false, false);
    for line in text.lines() {
        let Some((k, v)) = line.trim().split_once('=') else {
            continue;
        };
        match k {
            "codec_type" => {
                kind = if v == "video" && seen_video {
                    "other"
                } else {
                    v
                };
                seen_video |= v == "video";
                has_audio |= v == "audio";
            }
            "width" if kind == "video" => width = v.parse().ok(),
            "height" if kind == "video" => height = v.parse().ok(),
            "avg_frame_rate" if kind == "video" => avg = parse_rate(v),
            "r_frame_rate" if kind == "video" => r = parse_rate(v),
            "duration" => duration = v.parse::<f64>().ok().filter(|d| *d > 0.0),
            _ => {}
        }
    }
    let (Some(width), Some(height)) = (width, height) else {
        bail!("no video stream found");
    };
    let fps = avg.or(r).filter(|f| *f <= 240.0).unwrap_or(30.0);
    Ok(Meta {
        width,
        height,
        fps,
        duration,
        has_audio,
    })
}

pub fn probe(src: &Source) -> Result<Meta> {
    if let Source::File(p) = src {
        if !std::path::Path::new(p).exists() {
            bail!("{p}: no such file");
        }
    }
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries"])
        .arg("stream=codec_type,width,height,avg_frame_rate,r_frame_rate:format=duration")
        .args(["-of", "default=nw=1"])
        .args(src.input_args())
        .stdin(Stdio::null())
        .output()
        .context("running ffprobe")?;
    if !out.status.success() {
        if src.is_live() {
            // Some camera drivers refuse probing; assume a common mode.
            return Ok(Meta {
                width: 1280,
                height: 720,
                fps: 30.0,
                duration: None,
                has_audio: false,
            });
        }
        bail!(
            "ffprobe could not open the input: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    parse_probe(&String::from_utf8_lossy(&out.stdout))
}

/// ffmpeg decoding to raw RGB24 at a fixed size and rate, read on a background thread
/// into a small bounded queue.
pub struct Decoder {
    child: Child,
    pub rx: Receiver<Frame>,
    stderr: Arc<Mutex<String>>,
}

impl Decoder {
    /// Decode `src` from `start` seconds, scaled to `w` x `h` at `fps`, for at most `limit` seconds.
    pub fn spawn(
        src: &Source,
        start: f64,
        w: usize,
        h: usize,
        fps: f64,
        limit: Option<f64>,
    ) -> Result<Self> {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error"]);
        if start > 0.0 && !src.is_live() {
            cmd.args(["-ss", &format!("{start:.3}")]);
        }
        cmd.args(src.input_args());
        if let Some(t) = limit {
            cmd.args(["-t", &format!("{:.3}", t.max(0.0))]);
        }
        cmd.args([
            "-an",
            "-sn",
            "-vf",
            &format!("scale={w}:{h}:flags=area,format=rgb24"),
        ])
        .args([
            "-r",
            &format!("{fps}"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        let mut child = cmd.spawn().context("starting ffmpeg")?;
        let mut stdout = child.stdout.take().expect("piped stdout");
        let mut err_pipe = child.stderr.take().expect("piped stderr");
        let stderr = Arc::new(Mutex::new(String::new()));
        let sink = stderr.clone();
        thread::spawn(move || {
            let mut s = String::new();
            let _ = err_pipe.read_to_string(&mut s);
            *sink.lock().unwrap() = s;
        });
        let (tx, rx) = sync_channel(3);
        let len = w * h * 3;
        thread::spawn(move || {
            for i in 0u64.. {
                let mut rgb = vec![0u8; len];
                if stdout.read_exact(&mut rgb).is_err() {
                    break;
                }
                let pts = start + i as f64 / fps;
                if tx.send(Frame { pts, rgb }).is_err() {
                    break;
                }
            }
        });
        Ok(Decoder { child, rx, stderr })
    }

    /// What ffmpeg printed to stderr (complete once the stream has ended).
    pub fn error_text(&mut self) -> String {
        let _ = self.child.wait();
        // the stderr thread finishes right after the process exits
        for _ in 0..50 {
            let s = self.stderr.lock().unwrap().clone();
            if !s.is_empty() {
                return s.trim().to_string();
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        String::new()
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Audio played by ffplay from a given position. Dropping it stops playback.
pub struct Audio(Child);

impl Audio {
    pub fn spawn(src: &Source, start: f64, speed: f32) -> Option<Audio> {
        let input = src.audio_input()?;
        let mut cmd = Command::new("ffplay");
        cmd.args([
            "-nodisp",
            "-autoexit",
            "-loglevel",
            "quiet",
            "-ss",
            &format!("{start:.3}"),
        ]);
        if speed != 1.0 {
            cmd.args(["-af", &format!("atempo={:.3}", speed.clamp(0.5, 100.0))]);
        }
        cmd.args(["-i", input])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn().ok().map(Audio)
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sources() {
        assert_eq!(parse_source("clip.mp4"), Source::File("clip.mp4".into()));
        assert_eq!(
            parse_source("https://x.org/a.mp4"),
            Source::Url("https://x.org/a.mp4".into())
        );
        assert_eq!(parse_source("webcam"), Source::Webcam(0));
        assert_eq!(parse_source("webcam:2"), Source::Webcam(2));
    }

    #[test]
    fn parses_ffprobe_output() {
        let text = "codec_type=video\nwidth=1920\nheight=1080\nr_frame_rate=30000/1001\navg_frame_rate=30000/1001\n\
                    codec_type=audio\nr_frame_rate=0/0\navg_frame_rate=0/0\nduration=12.500000\n";
        let m = parse_probe(text).unwrap();
        assert_eq!((m.width, m.height), (1920, 1080));
        assert!((m.fps - 29.97).abs() < 0.01);
        assert_eq!(m.duration, Some(12.5));
        assert!(m.has_audio);
    }

    #[test]
    fn probe_falls_back_to_r_frame_rate_and_unknown_duration() {
        let text = "codec_type=video\nwidth=64\nheight=48\nr_frame_rate=25/1\navg_frame_rate=0/0\nduration=N/A\n";
        let m = parse_probe(text).unwrap();
        assert_eq!(m.fps, 25.0);
        assert_eq!(m.duration, None);
        assert!(!m.has_audio);
    }

    #[test]
    fn probe_without_video_is_an_error() {
        assert!(parse_probe("codec_type=audio\nduration=3.0\n").is_err());
    }

    #[test]
    fn missing_binary_error() {
        let e = require("asciivid-no-such-binary").unwrap_err().to_string();
        assert!(e.contains("asciivid-no-such-binary not found"), "{e}");
        assert!(
            e.contains("brew install ffmpeg") || e.contains("apt install ffmpeg"),
            "{e}"
        );
    }
}
