//! Rendering a whole input to a file: text frames, a self-contained HTML player, or a GIF.

use crate::color::to_rgb;
use crate::config::Settings;
use crate::ffmpeg::{Decoder, Meta, Source};
use crate::font::{glyph, pixel};
use crate::grid::{CellGrid, Color};
use crate::layout::fit;
use crate::pipeline::Pipeline;
use crate::simd::Kernel;
use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};

/// Default foreground and background used where cells keep the terminal defaults.
pub const DEFAULT_FG: [u8; 3] = [204, 204, 204];
pub const DEFAULT_BG: [u8; 3] = [0, 0, 0];
/// GIF pixels per cell: 8x8 glyphs drawn 8 wide and 16 tall to match a 1:2 cell.
const GIF_CELL: (usize, usize) = (8, 16);
/// Separates frames in .txt exports (a form feed on its own line).
pub const TEXT_FRAME_SEP: &str = "\x0c\n";

pub fn run(src: &Source, meta: &Meta, s: &Settings, path: &Path) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if src.is_live() && s.duration.is_none() {
        bail!("exporting from a webcam needs --duration");
    }
    let want_w = s.width.unwrap_or(if ext == "gif" { 80 } else { 100 });
    let (cols, rows) = fit(
        (want_w as usize, usize::MAX),
        (meta.width, meta.height),
        (Some(want_w), s.height),
        s.cell_aspect,
    );
    let fps = s.fps.map(f64::from).unwrap_or(meta.fps);
    let mut sink: Box<dyn Sink> = match ext.as_str() {
        "txt" => Box::new(TextSink(BufWriter::new(
            File::create(path).with_context(|| format!("creating {}", path.display()))?,
        ))),
        "html" | "htm" => Box::new(HtmlSink {
            path: path.to_path_buf(),
            fps,
            frames: Vec::new(),
        }),
        "gif" => Box::new(GifSink::new(path, cols, rows, fps)?),
        _ => bail!(
            "unknown export format {:?}; use .txt, .html or .gif",
            path.display().to_string()
        ),
    };
    let mut pipeline = Pipeline::new(cols, rows, Kernel::detect());
    let (w, h) = pipeline.frame_size();
    let mut dec = Decoder::spawn(src, s.seek, w, h, fps, s.duration)?;
    let mut n = 0usize;
    while let Ok(f) = dec.rx.recv() {
        sink.frame(pipeline.process(&f.rgb, s))?;
        n += 1;
    }
    if n == 0 {
        bail!("ffmpeg produced no frames: {}", dec.error_text());
    }
    sink.finish()?;
    eprintln!(
        "wrote {n} frames ({cols}x{rows} cells) to {}",
        path.display()
    );
    Ok(())
}

pub trait Sink {
    fn frame(&mut self, g: &CellGrid) -> Result<()>;
    fn finish(self: Box<Self>) -> Result<()>;
}

/// Plain glyphs, frames separated by a form feed line.
pub struct TextSink<W: Write>(pub W);

impl<W: Write> Sink for TextSink<W> {
    fn frame(&mut self, g: &CellGrid) -> Result<()> {
        self.0.write_all(g.to_text().as_bytes())?;
        self.0.write_all(TEXT_FRAME_SEP.as_bytes())?;
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<()> {
        self.0.flush()?;
        Ok(())
    }
}

struct HtmlSink {
    path: std::path::PathBuf,
    fps: f64,
    frames: Vec<String>,
}

impl Sink for HtmlSink {
    fn frame(&mut self, g: &CellGrid) -> Result<()> {
        self.frames.push(frame_html(g));
        Ok(())
    }
    fn finish(self: Box<Self>) -> Result<()> {
        let mut w = BufWriter::new(File::create(&self.path)?);
        w.write_all(HTML_HEAD.as_bytes())?;
        write!(w, "const FPS={};\nconst F=[", self.fps)?;
        for (i, f) in self.frames.iter().enumerate() {
            if i > 0 {
                w.write_all(b",\n")?;
            }
            w.write_all(json_string(f).as_bytes())?;
        }
        w.write_all(b"];\n")?;
        w.write_all(HTML_TAIL.as_bytes())?;
        w.flush()?;
        Ok(())
    }
}

fn css(c: Color) -> Option<String> {
    (c != Color::Default).then(|| {
        let [r, g, b] = to_rgb(c, [0; 3]);
        format!("#{r:02x}{g:02x}{b:02x}")
    })
}

/// One frame as HTML: rows of text with a span per run of equal colors.
pub fn frame_html(g: &CellGrid) -> String {
    let mut s = String::new();
    for y in 0..g.h {
        let row = g.row(y);
        let mut x = 0;
        while x < row.len() {
            let (fg, bg) = (row[x].fg, row[x].bg);
            let mut end = x;
            while end < row.len() && row[end].bg == bg && (row[end].fg == fg || row[end].ch == ' ')
            {
                end += 1;
            }
            let mut text = String::new();
            for c in &row[x..end] {
                match c.ch {
                    '&' => text.push_str("&amp;"),
                    '<' => text.push_str("&lt;"),
                    '>' => text.push_str("&gt;"),
                    ch => text.push(ch),
                }
            }
            let style: Vec<String> = [
                css(fg).map(|c| format!("color:{c}")),
                css(bg).map(|c| format!("background:{c}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            if style.is_empty() {
                s.push_str(&text);
            } else {
                s.push_str(&format!(
                    "<span style=\"{}\">{text}</span>",
                    style.join(";")
                ));
            }
            x = end;
        }
        s.push('\n');
    }
    s
}

/// A JSON string literal that is also safe inside a <script> element.
pub fn json_string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '<' => o.push_str("\\u003c"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

const HTML_HEAD: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>asciivid</title>
<style>
body{margin:0;background:#000;color:#ccc;display:flex;flex-direction:column;align-items:center;font-family:ui-monospace,Menlo,Consolas,monospace}
pre{font:inherit;font-size:10px;line-height:1.2;margin:16px 0 8px}
.bar{display:flex;gap:10px;align-items:center;font-size:12px;color:#888;margin-bottom:16px}
button{background:#1a1a1a;color:#ccc;border:1px solid #444;padding:3px 12px;font:inherit;cursor:pointer}
input{width:360px}
</style></head><body>
<pre id="screen"></pre>
<div class="bar"><button id="play">pause</button><input id="seek" type="range" min="0" value="0"><span id="pos"></span></div>
<script>
"#;

const HTML_TAIL: &str = r#"const screen=document.getElementById('screen'),play=document.getElementById('play'),seek=document.getElementById('seek'),pos=document.getElementById('pos');
seek.max=F.length-1;
let i=0,playing=true,start=performance.now(),from=0;
function show(k){i=k;screen.innerHTML=F[k];seek.value=k;pos.textContent=(k+1)+' / '+F.length;}
function tick(now){if(playing){const k=(from+Math.floor((now-start)*FPS/1000))%F.length;if(k!==i)show(k);}requestAnimationFrame(tick);}
function toggle(){playing=!playing;play.textContent=playing?'pause':'play';start=performance.now();from=i;}
play.onclick=toggle;
seek.oninput=()=>{show(+seek.value);start=performance.now();from=i;};
document.addEventListener('keydown',e=>{if(e.key===' '){e.preventDefault();toggle();}});
show(0);requestAnimationFrame(tick);
</script></body></html>
"#;

/// Rasterize a grid with the built-in font into packed RGB24, `GIF_CELL` pixels per cell.
pub fn rasterize(g: &CellGrid, out: &mut Vec<u8>) {
    let (cw, ch) = GIF_CELL;
    let width = g.w * cw;
    out.clear();
    out.resize(width * g.h * ch * 3, 0);
    for cy in 0..g.h {
        for cx in 0..g.w {
            let c = g.get(cx, cy);
            let fg = to_rgb(c.fg, DEFAULT_FG);
            let bg = to_rgb(c.bg, DEFAULT_BG);
            let bits = glyph(c.ch);
            for py in 0..ch {
                let row = (cy * ch + py) * width + cx * cw;
                for px in 0..cw {
                    let color = if pixel(&bits, px, py * 8 / ch) {
                        fg
                    } else {
                        bg
                    };
                    out[(row + px) * 3..(row + px) * 3 + 3].copy_from_slice(&color);
                }
            }
        }
    }
}

struct GifSink {
    child: Child,
    stdin: Option<BufWriter<ChildStdin>>,
    buf: Vec<u8>,
}

impl GifSink {
    fn new(path: &Path, cols: usize, rows: usize, fps: f64) -> Result<Self> {
        let size = format!("{}x{}", cols * GIF_CELL.0, rows * GIF_CELL.1);
        let mut child = Command::new("ffmpeg")
            .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24"])
            .args(["-s", &size, "-r", &format!("{fps}"), "-i", "-"])
            .args(["-vf", "split[a][b];[a]palettegen=max_colors=256:stats_mode=full[p];[b][p]paletteuse=dither=none"])
            .args(["-loop", "0"])
            .arg(path)
            .stdin(Stdio::piped())
            .spawn()
            .context("starting ffmpeg for GIF encoding")?;
        let stdin = child.stdin.take().map(BufWriter::new);
        Ok(GifSink {
            child,
            stdin,
            buf: Vec::new(),
        })
    }
}

impl Sink for GifSink {
    fn frame(&mut self, g: &CellGrid) -> Result<()> {
        rasterize(g, &mut self.buf);
        self.stdin
            .as_mut()
            .expect("open until finish")
            .write_all(&self.buf)?;
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<()> {
        if let Some(mut w) = self.stdin.take() {
            w.flush()?;
        }
        if !self.child.wait()?.success() {
            bail!("ffmpeg failed to encode the GIF");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Cell;

    #[test]
    fn json_string_is_script_safe() {
        assert_eq!(
            json_string("a\"b\\c\n</script>"),
            "\"a\\\"b\\\\c\\n\\u003c/script>\""
        );
    }

    #[test]
    fn html_merges_runs_and_escapes() {
        let mut g = CellGrid::new(4, 1);
        g.cells[0] = Cell {
            ch: '<',
            fg: Color::Rgb(255, 0, 0),
            bg: Color::Default,
        };
        g.cells[1] = Cell {
            ch: '&',
            fg: Color::Rgb(255, 0, 0),
            bg: Color::Default,
        };
        assert_eq!(
            frame_html(&g),
            "<span style=\"color:#ff0000\">&lt;&amp;  </span>\n"
        );
    }

    #[test]
    fn rasterize_draws_glyph_in_fg_on_bg() {
        let mut g = CellGrid::new(1, 1);
        g.cells[0] = Cell {
            ch: '\u{2588}',
            fg: Color::Rgb(10, 20, 30),
            bg: Color::Default,
        };
        let mut out = Vec::new();
        rasterize(&g, &mut out);
        assert_eq!(out.len(), 8 * 16 * 3);
        assert!(out.chunks(3).all(|p| p == [10, 20, 30]));
        g.cells[0].ch = ' ';
        rasterize(&g, &mut out);
        assert!(out.chunks(3).all(|p| p == DEFAULT_BG));
    }
}
