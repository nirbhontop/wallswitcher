# wallo

**A fast Windows wallpaper switcher with an animated cover-flow gallery.**

Native Rust. No Python, no Tk, no runtime. wallo sets the actual Windows desktop
wallpaper through `SystemParametersInfoW` and gets out of the way.

![wallo demo](docs/demo.gif)

*24-second demo: open the gallery with `ctrl+alt+g`, browse, apply. The GIF plays
inline on GitHub; the full-quality clip is
[docs/demo.mp4](docs/demo.mp4).*

![wallo gallery](docs/preview.png)

## Why

- **Circle switch animation.** A small circle of the new wallpaper opens in
  the centre of each monitor and grows until it covers the old one. Only the
  wallpaper animates: icons, taskbar and windows stay on top. DWM does the
  clipping, so a switch costs well under 1% CPU and ~18 MB (cached frame).
  The circle is the only animation: Windows' own wallpaper crossfade is kept
  out of sight, so there is no second fade after it.
- **A gallery made for keyboards.** Cover-flow strip, momentum wheel scrolling,
  click any card, `enter` to apply. It floats centred over the desktop with
  per-pixel transparency and a baked drop shadow.
- **Zero idle cost.** The daemon and the settled gallery block on an empty
  message queue: 0 ms CPU per second when idle.
- **Multi-monitor aware.** The composed frame already matches the virtual screen,
  with per-monitor centre-crop fill, DPI aware.
- **No AutoHotkey.** The daemon registers global hotkeys itself.

## Requirements

- Windows 10 or 11 (x64)
- For building: Rust stable with the MSVC toolchain
  ([rustup](https://rustup.rs), "Desktop development with C++" workload)

## Install

**Installer** — download `installer.exe` from the repository or Releases and run
it. Per-user install (no UAC), Start Menu entry, optional desktop icon, optional
startup daemon, and two sample wallpapers so the first launch has something to
show.

**Portable** — grab `wallo-v2.2.1-windows-x64.zip` from Releases, extract
anywhere, and run `wallo.exe`. Keep `settings.json` next to the exe if you want
portable state.

### Build from source

```powershell
cargo build --release
.\target\release\wallo.exe
```

A bare launch opens the gallery once, drops a tray icon in the notification area,
and stays resident in the background, so `ctrl+alt+g` keeps toggling the gallery
afterwards.

### Build the installer

Install [Inno Setup](https://jrsoftware.org/isinfo.php) 6 or 7, build the Rust
binary, then compile the script:

```powershell
ISCC.exe installer\wallo.iss
```

Output: `installer.exe` in the repository root. The installer is per-user (no
admin prompt), installs to `%LOCALAPPDATA%\Programs\wallo`, seeds two sample
wallpapers in `%LOCALAPPDATA%\wallo\downloads`, and offers optional desktop and
startup-daemon tasks.

## Gallery

| Input | Action |
| --- | --- |
| `left` / `right` | Move selection |
| `up` / `down` | Same as left / right |
| `pageup` / `pagedown` | Jump 5 cards |
| `home` / `end` | Jump to first / last |
| Wheel | Momentum scroll |
| Click | Apply that card |
| `enter` | Apply the centred card |
| `r` | Apply a random wallpaper |
| `esc` | Close |

The strip loops infinitely in both directions. While it moves, cards are sampled
nearest-texel; the settle frame snaps to whole pixels and samples bilinear so the
centred card lands crisp.

## CLI

```text
wallo                          gallery + resident daemon (hotkey toggle)
wallo --gallery                open the gallery once and exit
wallo --daemon                 resident daemon only, no gallery at start
wallo --daemon --interval 600  rotate every 10 minutes
wallo --set "C:\path\a.jpg"    apply one file and exit
wallo --random                 apply a random file and exit
wallo --next                   apply the file after the last one and exit
wallo --list                   print the library
```

Options: `--folder PATH`, `--shuffle`, `--recursive`, `--interval SECONDS`,
`--transition-ms MS`.

```powershell
wallo --set downloads\wallhaven-21j38m.jpg
wallo --daemon --interval 900
wallo --next
```

## Hotkey, tray, and autostart

`wallo` (bare) and `wallo --daemon` both register:

- `ctrl+alt+g`

It toggles the gallery from anywhere. The daemon launches the gallery with no
console window and passes its foreground right along, so the picker takes
keyboard focus even when another app owned it.

The same daemon owns the tray icon:

| Input | Action |
| --- | --- |
| Double-click or single click | Toggle the gallery |
| Right-click | Menu: Open gallery, Next wallpaper, Open wallpaper folder, Quit |

Hidden icons live in the Windows overflow flyout, so pin the `w` icon to the
taskbar if you want it always visible. Quitting from the menu unregisters the
hotkey and exits cleanly.

To start with Windows, drop a shortcut to the following into `shell:startup`:

```text
wallo.exe --daemon --interval 1800
```

Add `--folder` if your library is not the default.

## Library and settings

The default library is `downloads/` next to the app. Supported formats:
jpg, jpeg, png, bmp, webp, gif. `recursive` includes subfolders.

`settings.json` is looked up from the working directory upward, then from the
exe directory upward. Relative folders resolve against the settings file.
See [`settings.example.json`](settings.example.json).

```json
{
  "folder": "downloads",
  "shuffle": true,
  "recursive": true,
  "interval": 0,
  "last": "",
  "transition_ms": 700
}
```

| Key | Meaning |
| --- | --- |
| `folder` | Image library, absolute or relative |
| `shuffle` | Random instead of sorted order for `--next` and rotation |
| `recursive` | Include subfolders |
| `interval` | Daemon auto-rotate interval in seconds, 0 = off |
| `last` | Maintained automatically for `--next` |
| `transition_ms` | Circle animation length in ms (100 to 3000, default 700) |

## How it works

```text
wallo
  main       clap entry, mode dispatch, panic log
  config     settings load/save (atomic write)
  library    recursive scan + ordering
  wallpaper  per-monitor cover compose, BMP frame cache, SystemParametersInfoW
  transition circle reveal under the desktop icons
  resize     low-memory triangle resampler (no f32 full-image intermediate)
  picker     layered-window cover-flow compositor
  thumb      thumbnail decode, card sprite bake, disk cache
  daemon     global hotkey + tray icon + rotation loop
  tray       Shell_NotifyIcon wrapper, context menu, icon loading
  win32      hand-rolled user32/gdi32/advapi32/winmm bindings
```

### Switch path

1. Hash source path, mtime, size, and virtual-screen rect into a frame name.
2. If a ready 32-bpp BMP of the exact expected size exists, skip decoding.
3. Otherwise decode, cover-fill each monitor into the virtual-screen canvas,
   write the BMP atomically.
4. Read each monitor's slice of the BMP into a layered child window placed in
   the shell's desktop window directly under the icon view, and grow an
   elliptic clip region on it, paced by `DwmFlush`.
5. Once covered, set `WallpaperStyle=10` (`TileWallpaper=0`) and hand the BMP
   to `SystemParametersInfoW` underneath. On Windows 11 24H2+ the shell
   applies it by slotting a new WorkerW above the panes and crossfading it in
   (whatever the animation setting says), so the panes are put back on top
   of it for the whole swap and stay up until the old WorkerW is retired
   (capped at 4 s). Then remove them and trim the working set.

### Gallery path

- Card sprites are baked once with the drop shadow and premultiplied alpha, then
  cached on disk keyed by path, mtime, size, and card dimensions.
- Each frame composites row-parallel with rayon against those sprites.
- The centred card's full-screen frame is prewarmed by one below-normal-priority
  worker, debounced to the last settled card, so `enter` never waits on a decode.
- Input is drained before every frame; keys and wheel events bypass the 60 fps
  pacing gate. The 1 ms timer period is requested only while the gallery moves.

### Performance

Measured on Windows 11, 1888×844 gallery:

| Case | Result |
| --- | --- |
| Cached wallpaper switch | ~40–90 ms wall, 16–47 ms CPU, ~7 MB peak working set |
| Idle daemon | ~9 MB working set, ~2.8 MB private, 0 ms CPU/s |
| Open, settled gallery | ~40 MB working set, ~24 MB private, 0 ms CPU/s |
| Wheel-scroll frame | ~1–3 ms CPU per frame |

The rayon pool is capped at `min(cores, 8)`; set `WALLO_THREADS` to override.

### Cache

Both caches live under `%LOCALAPPDATA%\wallo\` and fill on demand. Deleting the
folder is always safe.

```text
cards\    baked card sprites (path + mtime + size + card dims keyed)
frames\   ready-to-set BMPs (path + mtime + size + screen rect keyed)
```

Stale generations are pruned on startup. A crash log lands in
`%LOCALAPPDATA%\wallo\crash.log`.

## Project layout

```text
src/          current Rust implementation
assets/       app icon and Windows resource script
installer/    Inno Setup script and sample wallpapers
docs/         screenshots and release notes
downloads/    default portable library (contents not versioned)
```

## Troubleshooting

- **"no images found"** — point `--folder` at a folder with supported images, or
  add some to `downloads/`.
- **Hotkey does nothing** — another app owns the combo. The daemon falls back to
  opening the gallery once; `ctrl+alt+g` is global and exclusive.
- **Gallery opens without focus** — start it through the daemon (bare `wallo` or
  `--daemon`), which passes foreground rights to the child.
- **Startup errors** — run the debug build or a console build so `eprintln!`
  output is visible; release builds show a message box and write `crash.log`.

## License

MIT. See [`LICENSE`](LICENSE).
