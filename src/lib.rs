//! asciivid: real-time video to text in the terminal.
//!
//! Pipeline: ffmpeg decodes and scales to 4x8 pixels per cell ([`ffmpeg`]), the
//! [`pipeline`] turns each RGB24 frame into a [`grid::CellGrid`] using [`simd`] kernels,
//! [`map`] and [`dither`], and the [`render`] module diffs grids into terminal bytes.

pub mod adjust;
pub mod color;
pub mod config;
pub mod dither;
pub mod export;
pub mod ffmpeg;
pub mod font;
pub mod grid;
pub mod layout;
pub mod map;
pub mod pipeline;
pub mod player;
pub mod presets;
pub mod render;
pub mod simd;
