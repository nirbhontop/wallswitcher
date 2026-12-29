#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod daemon;
mod library;
mod picker;
mod resize;
mod settings_ui;
mod thumb;
mod transition;
mod tray;
mod video;
mod video_gpu;
mod wallpaper;
mod win32;

use anyhow::{bail, Result};
use clap::Parser;
use std::path::{Path, PathBuf};

#[derive(Parser, Debug)]
#[command(name = "wallo", version, about = "Fast wallpaper switcher for Windows")]
struct Cli {
    /// Wallpaper folder (default from settings.json)
    #[arg(long)]
    folder: Option<PathBuf>,
    /// Set one specific image or video and exit
    #[arg(long, value_name = "FILE")]
    set: Option<PathBuf>,
    /// Apply a random wallpaper and exit
    #[arg(long)]
    random: bool,
    /// Apply the next wallpaper after the last one and exit
    #[arg(long)]
    next: bool,
    /// Stay resident: ctrl+alt+g toggles the gallery
    #[arg(long)]
    daemon: bool,
    /// Open the gallery once and exit
    #[arg(long)]
    gallery: bool,
    /// Open the settings window and exit
    #[arg(long)]
    settings: bool,
    /// Auto-rotate interval in seconds (daemon only, 0 = off)
    #[arg(long)]
    interval: Option<u64>,
    /// Shuffle when rotating
    #[arg(long)]
    shuffle: bool,
    /// Scan subfolders
    #[arg(long)]
    recursive: bool,
    /// Print the library and exit
    #[arg(long)]
    list: bool,
    /// Circle animation length in milliseconds
    #[arg(long, value_name = "MS")]
    transition_ms: Option<u32>,
    /// Internal: start the daemon and apply this file immediately
    #[arg(long, value_name = "FILE", hide = true)]
    apply: Option<PathBuf>,
}

fn main() {
    let cli = Cli::parse();
    // Cap the worker pool: these buffers are memory-bound, and letting 20
    // workers pile onto a short transition inflates scheduler pressure for
    // little wall-clock gain.
    let threads = std::env::var("WALLO_THREADS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get().min(8))
                .unwrap_or(4)
        });
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global();
    win32::set_dpi_aware();
    install_panic_log();
    let result = run(cli);
    if let Err(e) = result {
        let text = format!("{e:#}");
        if cfg!(debug_assertions) {
            eprintln!("wallo: {text}");
        } else {
            win32::message_box(&text);
        }
        std::process::exit(1);
    }
}

fn install_panic_log() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join("wallo");
        if std::fs::create_dir_all(&dir).is_ok() {
            let backtrace = std::backtrace::Backtrace::force_capture();
            let text = format!("{info}\n\n{backtrace}\n");
            let _ = std::fs::write(dir.join("crash.log"), text);
        }
    }));
}

fn run(cli: Cli) -> Result<()> {
    let mut ctx = config::Ctx::load();

    if let Some(folder) = &cli.folder {
        let abs = if folder.is_absolute() {
            folder.clone()
        } else {
            std::env::current_dir()?.join(folder)
        };
        ctx.settings.folder = abs.to_string_lossy().into_owned();
    }
    if let Some(interval) = cli.interval {
        ctx.settings.interval = interval;
    }
    if cli.shuffle {
        ctx.settings.shuffle = true;
    }
    if cli.recursive {
        ctx.settings.recursive = true;
    }
    if let Some(ms) = cli.transition_ms {
        ctx.settings.transition_ms = ms;
    }

    if cli.settings {
        return settings_ui::run(ctx);
    }

    if let Some(file) = &cli.apply {
        return daemon::run(ctx, false, Some(file.clone()));
    }

    if cli.list {
        let files = library::scan(&ctx.folder(), ctx.settings.recursive);
        for file in files {
            println!("{}", file.display());
        }
        return Ok(());
    }

    if let Some(file) = &cli.set {
        return apply_path(&mut ctx, file);
    }

    if cli.daemon {
        return daemon::run(ctx, false, None);
    }

    if cli.gallery {
        return picker::run(ctx);
    }

    let files = library::scan(&ctx.folder(), ctx.settings.recursive);
    if files.is_empty() {
        bail!("no wallpapers found in {}", ctx.folder().display());
    }

    if cli.random {
        let path = library::random_any(&files).ok_or_else(|| anyhow::anyhow!("no images"))?;
        return apply_path(&mut ctx, &path);
    }

    if cli.next {
        let path = library::next_after(&files, &ctx.settings.last, ctx.settings.shuffle)
            .ok_or_else(|| anyhow::anyhow!("no images"))?;
        return apply_path(&mut ctx, &path);
    }

    daemon::run(ctx, true, None)
}

/// Apply a wallpaper from the CLI or gallery. When the resident daemon is up
/// it owns every switch (and every video); without it static wallpapers are
/// set in-process and videos launch a detached daemon that plays them.
pub(crate) fn apply_path(ctx: &mut config::Ctx, path: &Path) -> Result<()> {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if daemon::is_running() {
        return daemon::send_apply(&abs);
    }
    if library::is_video(&abs) {
        return daemon::spawn_apply(&abs);
    }
    wallpaper::apply(&abs, ctx.transition_ms())?;
    ctx.settings.last = abs.to_string_lossy().into_owned();
    ctx.save();
    Ok(())
}
