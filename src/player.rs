//! Real-time playback: a clock, frame dropping, live keybindings, resize handling.

use crate::config::Settings;
use crate::ffmpeg::{self, Audio, Decoder, Frame, Meta, Source};
use crate::layout::{center, fit};
use crate::pipeline::Pipeline;
use crate::presets;
use crate::render::Renderer;
use crate::simd::Kernel;
use anyhow::{bail, Result};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::{cursor, execute, terminal};
use std::io::{Stdout, Write};
use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

/// Media clock: maps wall time to presentation time, honoring speed and pause.
pub struct Clock {
    base: Instant,
    base_pts: f64,
    speed: f64,
    paused: bool,
}

impl Clock {
    pub fn new(pts: f64, speed: f64) -> Self {
        Clock {
            base: Instant::now(),
            base_pts: pts,
            speed,
            paused: false,
        }
    }
    pub fn now(&self) -> f64 {
        if self.paused {
            self.base_pts
        } else {
            self.base_pts + self.base.elapsed().as_secs_f64() * self.speed
        }
    }
    pub fn set(&mut self, pts: f64) {
        self.base = Instant::now();
        self.base_pts = pts;
    }
    pub fn set_paused(&mut self, paused: bool) {
        if paused != self.paused {
            let now = self.now();
            self.paused = paused;
            self.set(now);
        }
    }
    pub fn set_speed(&mut self, speed: f64) {
        let now = self.now();
        self.speed = speed;
        self.set(now);
    }
}

/// Puts the terminal in raw mode on the alternate screen, and restores it on drop.
struct TermGuard;

impl TermGuard {
    fn enter() -> Result<Self> {
        terminal::enable_raw_mode()?;
        let guard = TermGuard;
        execute!(
            std::io::stdout(),
            terminal::EnterAlternateScreen,
            cursor::Hide,
            terminal::Clear(terminal::ClearType::All)
        )?;
        Ok(guard)
    }
}

impl Drop for TermGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

/// Undo raw mode and the alternate screen. Safe to call more than once (used by the panic hook).
pub fn restore_terminal() {
    let mut out = std::io::stdout();
    let _ = out.write_all(b"\x1b[0m");
    let _ = execute!(out, cursor::Show, terminal::LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
}

const SEEK_SMALL: f64 = 5.0;
const SEEK_BIG: f64 = 30.0;
const STATUS_INTERVAL: Duration = Duration::from_millis(250);

struct Player {
    src: Source,
    meta: Meta,
    s: Settings,
    fps: f64,
    live: bool,
    audio_ok: bool,
    kernel: Kernel,
    out: Stdout,
    term: (usize, usize),
    pipeline: Pipeline,
    renderer: Renderer,
    decoder: Option<Decoder>,
    received: u64,
    eof: bool,
    pending: Option<Frame>,
    last: Option<Frame>,
    clock: Clock,
    audio: Option<Audio>,
    /// Input time playback stops at (from --seek + --duration).
    end: Option<f64>,
    frame_buf: Vec<u8>,
    // stats
    shown: u64,
    dropped: u64,
    last_bytes: usize,
    fps_window: (Instant, u32),
    measured_fps: f64,
    status_at: Instant,
    status_line: String,
    help: bool,
}

pub fn run(src: Source, meta: Meta, s: Settings) -> Result<()> {
    let _guard = TermGuard::enter()?;
    let fps = s.fps.map(f64::from).unwrap_or(meta.fps);
    let live = src.is_live();
    let audio_ok = meta.has_audio && !live && ffmpeg::available("ffplay");
    let end = s.duration.map(|d| s.seek + d);
    let clock = Clock::new(s.seek, s.speed as f64);
    let mut p = Player {
        src,
        meta,
        fps,
        live,
        audio_ok,
        kernel: Kernel::detect(),
        out: std::io::stdout(),
        term: (0, 0),
        pipeline: Pipeline::new(1, 1, Kernel::detect()),
        renderer: Renderer::new(),
        decoder: None,
        received: 0,
        eof: false,
        pending: None,
        last: None,
        clock,
        audio: None,
        end,
        frame_buf: Vec::with_capacity(1 << 20),
        shown: 0,
        dropped: 0,
        last_bytes: 0,
        fps_window: (Instant::now(), 0),
        measured_fps: 0.0,
        status_at: Instant::now(),
        status_line: String::new(),
        help: false,
        s,
    };
    p.relayout(true)?;
    p.restart(p.s.seek)?;
    p.run_loop()
}

impl Player {
    fn run_loop(&mut self) -> Result<()> {
        loop {
            if event::poll(self.wait_time())? {
                loop {
                    if !self.handle(event::read()?)? {
                        return Ok(());
                    }
                    if !event::poll(Duration::ZERO)? {
                        break;
                    }
                }
            }
            if !self.pump()? {
                return Ok(());
            }
            if self.clock.paused && self.status_at.elapsed() >= STATUS_INTERVAL {
                self.write_status(false)?;
            }
        }
    }

    /// How long to wait for input before the next frame is due.
    fn wait_time(&self) -> Duration {
        if self.clock.paused {
            return Duration::from_millis(100);
        }
        match &self.pending {
            Some(f) if !self.live => {
                let dt = (f.pts - self.clock.now()) / self.clock.speed;
                Duration::from_secs_f64(dt.clamp(0.0, 0.05))
            }
            _ => Duration::ZERO,
        }
    }

    /// Start decoding (and audio) from `pos`.
    fn restart(&mut self, pos: f64) -> Result<()> {
        self.decoder = None;
        self.pending = None;
        self.eof = false;
        self.received = 0;
        let (w, h) = self.pipeline.frame_size();
        let limit = self.end.map(|e| e - pos);
        self.decoder = Some(Decoder::spawn(&self.src, pos, w, h, self.fps, limit)?);
        self.clock.set(pos);
        self.restart_audio();
        Ok(())
    }

    fn restart_audio(&mut self) {
        self.audio = None;
        if self.audio_ok && !self.s.mute && !self.clock.paused {
            let pos = self.clock.now();
            if self.end.is_none_or(|e| pos < e) {
                self.audio = Audio::spawn(&self.src, pos, self.s.speed);
                // the clock starts when audio starts
                self.clock.set(pos);
            }
        }
    }

    /// Receive frames, drop the late ones, draw the one that is due. Returns false at the end.
    fn pump(&mut self) -> Result<bool> {
        let Some(dec) = &self.decoder else {
            return Ok(true);
        };
        if self.clock.paused && !self.live {
            return Ok(true);
        }
        if self.pending.is_none() && !self.eof {
            match dec.rx.recv_timeout(Duration::from_millis(10)) {
                Ok(f) => {
                    self.received += 1;
                    self.pending = Some(f);
                }
                Err(RecvTimeoutError::Timeout) => return Ok(true),
                Err(RecvTimeoutError::Disconnected) => self.eof = true,
            }
        }
        if let Some(mut f) = self.pending.take() {
            let now = self.clock.now();
            if self.live || f.pts <= now {
                // Skip ahead to the newest frame that is already due.
                loop {
                    match dec.rx.try_recv() {
                        Ok(n) => {
                            self.received += 1;
                            if self.live || n.pts <= now {
                                self.dropped += 1;
                                f = n;
                            } else {
                                self.pending = Some(n);
                                break;
                            }
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            self.eof = true;
                            break;
                        }
                    }
                }
                if !self.clock.paused {
                    self.draw(&f)?;
                }
                self.last = Some(f);
            } else {
                self.pending = Some(f);
            }
        }
        if self.eof && self.pending.is_none() {
            if self.received == 0 && self.last.is_none() {
                let err = self
                    .decoder
                    .as_mut()
                    .map(|d| d.error_text())
                    .unwrap_or_default();
                bail!(
                    "ffmpeg produced no frames{}",
                    if err.is_empty() {
                        String::new()
                    } else {
                        format!(": {err}")
                    }
                );
            }
            if self.s.looping && !self.live {
                self.restart(self.s.seek)?;
            } else {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn redraw(&mut self) -> Result<()> {
        if let Some(f) = self.last.take() {
            let r = self.draw(&f);
            self.last = Some(f);
            r?;
        } else {
            self.write_status(true)?;
        }
        Ok(())
    }

    /// Map, diff and write one frame (plus the status line) in a single write.
    fn draw(&mut self, f: &Frame) -> Result<()> {
        let grid = self.pipeline.process(&f.rgb, &self.s);
        let bytes = self.renderer.render_diff(grid);
        self.last_bytes = bytes.len();
        self.frame_buf.clear();
        self.frame_buf.extend_from_slice(b"\x1b[?2026h");
        self.frame_buf.extend_from_slice(bytes);
        self.push_status(false);
        self.frame_buf.extend_from_slice(b"\x1b[?2026l");
        self.out.write_all(&self.frame_buf)?;
        self.out.flush()?;
        self.shown += 1;
        self.fps_window.1 += 1;
        let el = self.fps_window.0.elapsed().as_secs_f64();
        if el >= 1.0 {
            self.measured_fps = self.fps_window.1 as f64 / el;
            self.fps_window = (Instant::now(), 0);
        }
        Ok(())
    }

    fn write_status(&mut self, force: bool) -> Result<()> {
        self.frame_buf.clear();
        self.push_status(force);
        self.out.write_all(&self.frame_buf)?;
        self.out.flush()?;
        Ok(())
    }

    /// Append the status line (or key help) to the frame buffer when it is due.
    fn push_status(&mut self, force: bool) {
        if !force && self.status_at.elapsed() < STATUS_INTERVAL {
            return;
        }
        self.status_at = Instant::now();
        let text = if self.help {
            "q quit  space pause  arrows seek  ^0-9 seek%  l loop  1-5 presets  ,/. speed  r ramp  c color  e mode  d dither  i invert  f fill  -/+ contrast  [/] bright  g/G gamma  m mute  s status  ? help".to_string()
        } else if self.s.status {
            self.status_text()
        } else {
            String::new()
        };
        let line: String = text.chars().take(self.term.0).collect();
        if !force && line == self.status_line {
            return;
        }
        self.status_line.clone_from(&line);
        let _ = write!(
            self.frame_buf,
            "\x1b[{};1H\x1b[0m\x1b[2m{line}\x1b[0m\x1b[K",
            self.term.1
        );
        self.renderer.forget_pen();
    }

    fn status_text(&self) -> String {
        let t = |s: f64| format!("{}:{:02}", (s / 60.0) as u64, s as u64 % 60);
        let pos = t(self.clock.now());
        let dur = self.meta.duration.map(t).unwrap_or_else(|| "live".into());
        let s = &self.s;
        let play = if self.clock.paused { "||" } else { ">" };
        let loop_m = if s.looping { "loop*" } else { "loop-" };
        let fill = if s.fill { " fill*" } else { "" };
        let inv = if s.invert { " inv" } else { "" };
        format!(
            " {play} {pos}/{dur} {loop_m} {:.2}x | ramp:{} color:{}{fill} mode:{} dither:{}{inv} | 1-5 presets ^0-9 seek% ?:help ",
            s.speed,
            s.ramp.name(),
            s.color.name(),
            s.mode.name(),
            s.dither.name(),
        )
    }

    /// Recompute the grid for the terminal size. Restarts decoding if the grid changed.
    fn relayout(&mut self, initial: bool) -> Result<()> {
        let (tc, tr) = terminal::size()?;
        self.term = (tc as usize, tr as usize);
        let avail = (self.term.0.max(1), self.term.1.saturating_sub(1).max(1));
        let (mut cols, mut rows) = fit(
            avail,
            (self.meta.width, self.meta.height),
            (self.s.width, self.s.height),
            self.s.cell_aspect,
        );
        cols = cols.min(avail.0);
        rows = rows.min(avail.1);
        let (ox, oy) = center(avail, (cols, rows));
        self.out.write_all(b"\x1b[0m\x1b[2J")?;
        self.status_line.clear();
        self.out.flush()?;
        self.renderer.set_origin(ox, oy);
        self.renderer.invalidate();
        if initial || (cols, rows) != (self.pipeline.cols, self.pipeline.rows) {
            self.pipeline = Pipeline::new(cols, rows, self.kernel);
            self.last = None;
            if !initial {
                let pos = self.clock.now();
                self.restart(pos)?;
                self.show_paused_frame()?;
            }
        } else {
            self.redraw()?;
        }
        Ok(())
    }

    fn seek(&mut self, delta: f64) -> Result<()> {
        self.seek_to(self.clock.now() + delta)
    }

    fn seek_to(&mut self, pos: f64) -> Result<()> {
        if self.live {
            return Ok(());
        }
        let max = self
            .meta
            .duration
            .map(|d| (d - 0.5).max(0.0))
            .unwrap_or(f64::MAX);
        let max = self.end.map_or(max, |e| max.min(e - 0.5));
        let pos = pos.clamp(0.0, max.max(0.0));
        self.restart(pos)?;
        self.show_paused_frame()
    }

    /// While paused nothing is pumped, so after a restart draw the first frame directly.
    fn show_paused_frame(&mut self) -> Result<()> {
        if !self.clock.paused {
            return Ok(());
        }
        if let Some(dec) = &self.decoder {
            if let Ok(f) = dec.rx.recv_timeout(Duration::from_secs(2)) {
                self.received += 1;
                self.draw(&f)?;
                self.last = Some(f);
            }
        }
        Ok(())
    }

    /// Apply one input event. Returns false to quit.
    fn handle(&mut self, ev: Event) -> Result<bool> {
        match ev {
            Event::Resize(..) => {
                self.relayout(false)?;
                return Ok(true);
            }
            Event::Key(k) if k.kind != KeyEventKind::Release => return self.key(k),
            _ => {}
        }
        Ok(true)
    }

    fn key(&mut self, k: KeyEvent) -> Result<bool> {
        if let KeyCode::Char(ch @ '0'..='9') = k.code {
            if k.modifiers.contains(KeyModifiers::CONTROL) {
                let n = ch as u8 - b'0';
                if let Some(pos) = presets::percent_seek(n, self.meta.duration) {
                    self.seek_to(pos)?;
                }
                self.status_at = Instant::now() - STATUS_INTERVAL;
                self.write_status(true)?;
                return Ok(true);
            }
        }

        let s = &mut self.s;
        let mut changed = true;
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => return Ok(false),
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => return Ok(false),
            KeyCode::Char(' ') => {
                let paused = !self.clock.paused;
                self.clock.set_paused(paused);
                if paused {
                    self.audio = None;
                } else {
                    self.pending = None;
                    if !self.live {
                        let pos = self.clock.now();
                        self.restart(pos)?;
                    }
                }
            }
            KeyCode::Left => self.seek(-SEEK_SMALL)?,
            KeyCode::Right => self.seek(SEEK_SMALL)?,
            KeyCode::Down => self.seek(-SEEK_BIG)?,
            KeyCode::Up => self.seek(SEEK_BIG)?,
            KeyCode::Char(',') | KeyCode::Char('<') => {
                s.speed = (s.speed / 1.25).max(0.25);
                self.clock.set_speed(s.speed as f64);
                self.restart_audio();
            }
            KeyCode::Char('.') | KeyCode::Char('>') => {
                s.speed = (s.speed * 1.25).min(4.0);
                self.clock.set_speed(s.speed as f64);
                self.restart_audio();
            }
            KeyCode::Char('r') => s.ramp = s.ramp.next(),
            KeyCode::Char('c') => s.color = s.color.next(),
            KeyCode::Char('e') => s.mode = s.mode.next(),
            KeyCode::Char('d') => s.dither = s.dither.next(),
            KeyCode::Char('i') => s.invert = !s.invert,
            KeyCode::Char('f') => s.fill = !s.fill,
            KeyCode::Char('l') => s.looping = !s.looping,
            KeyCode::Char('-') | KeyCode::Char('_') => s.contrast = (s.contrast - 0.1).max(0.0),
            KeyCode::Char('+') | KeyCode::Char('=') => s.contrast = (s.contrast + 0.1).min(5.0),
            KeyCode::Char('[') => s.brightness = (s.brightness - 0.05).max(-1.0),
            KeyCode::Char(']') => s.brightness = (s.brightness + 0.05).min(1.0),
            KeyCode::Char('g') => s.gamma = (s.gamma - 0.1).max(0.1),
            KeyCode::Char('G') => s.gamma = (s.gamma + 0.1).min(5.0),
            KeyCode::Char('m') => {
                s.mute = !s.mute;
                self.restart_audio();
            }
            KeyCode::Char('s') => {
                s.status = !s.status;
                self.help = false;
            }
            KeyCode::Char('?') | KeyCode::Char('h') => self.help = !self.help,
            KeyCode::Char(ch @ '1'..='5') => {
                let n = ch as u8 - b'0';
                changed = presets::apply(n, s);
            }
            _ => changed = false,
        }
        if changed {
            self.status_at = Instant::now() - STATUS_INTERVAL;
            self.redraw()?;
        }
        Ok(true)
    }
}
