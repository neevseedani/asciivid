use anyhow::{bail, Result};
use asciivid::config::{Cli, Settings};
use asciivid::{export, ffmpeg, player};
use clap::Parser;
use std::io::IsTerminal;
use std::process::ExitCode;

fn main() -> ExitCode {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        player::restore_terminal();
        default_hook(info);
    }));
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("asciivid: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let settings = Settings::resolve(&cli)?;
    ffmpeg::require("ffmpeg")?;
    ffmpeg::require("ffprobe")?;
    let src = ffmpeg::resolve(ffmpeg::parse_source(&cli.input))?;
    let meta = ffmpeg::probe(&src)?;
    match &cli.export {
        Some(path) => export::run(&src, &meta, &settings, path),
        None => {
            if !std::io::stdout().is_terminal() {
                bail!("stdout is not a terminal; use --export to write to a file");
            }
            player::run(src, meta, settings)
        }
    }
}
