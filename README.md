# wallo

**A fast Windows wallpaper switcher with an animated cover-flow gallery, image and 4K video wallpapers.**

Native Rust. No Python, no Tk, no runtime. wallo sets the actual Windows desktop
wallpaper through `SystemParametersInfoW` and gets out of the way.

## Demo

![wallo demo — animated GIF](assets/detail/demo.gif)

*25-second demo: 4K video wallpapers, the cover-flow gallery and the circle
switch. The GIF plays inline on GitHub; the full-quality clip with audio is
[assets/detail/demo.mp4](assets/detail/demo.mp4).*

![wallo gallery](docs/preview.png)

## Why

- **Video wallpapers on the GPU.** 4K videos decode through Media Foundation
  DXVA and draw through D3D11's video processor straight into per-monitor
  DirectComposition swap chains. Frames never touch system memory, so a 4K
  video wallpaper runs at **about 2% CPU** and **usually 100–200 MB working
  set (~380 MB private commit)** — down from ~40% CPU and ~700 MB with the
  software path. Hardware setup and
  the first frame happen behind the circle reveal, so switching to a video
  feels as immediate as an image — typically under a second.
- **Circle switch animation.** A small circle of the new wallpaper opens in
  the centre of each monitor and grows until it covers the old one. Only the
  wallpaper animates: icons, taskbar and windows stay on top. DWM does the
  clipping, so an image switch costs well under 1% CPU and ~18 MB (cached
  frame). The circle is the only animation: Windows' own wallpaper crossfade
  is kept out of sight, so there is no second fade after it.
- **Pause when it should.** Video wallpapers pause when a fullscreen app,
  maximized window or battery rule matches, and always pause while the session
  is locked or the display is off. They resume from the same frame.
- **A gallery made for keyboards.** Cover-flow strip, momentum wheel scrolling,
  click any card, `enter` to apply. Video cards show a play badge and their
  first frame is decoded on demand. It floats centred over the desktop with
  per-pixel transparency and a baked drop shadow.
- **Settings window.** Fit mode, playback speed, pause rules, circle length,
  rotation interval, shuffle and recursion — every change saves immediately
  and hot-reloads the daemon.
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

**Portable** — grab `wallo-v2.3.1-windows-x64.zip` from Releases, extract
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
| `s` | Open settings |
| `esc` | Close |

The strip loops infinitely in both directions. While it moves, cards are sampled
nearest-texel; the settle frame snaps to whole pixels and samples bilinear so the
centred card lands crisp.

## Video wallpapers

Supported containers: `mp4`, `m4v`, `mov`, `webm`, `mkv`, `avi`, `wmv`, `mpg`,
`mpeg`. Anything Media Foundation can play works alongside images in the same
library.

- **GPU path first, CPU fallback.** The default path decodes with Media
  Foundation DXVA into NV12 GPU textures, scales/crops and converts to BGRA
  with a D3D11 video processor, and presents each monitor through a
  DirectComposition swap chain (`WS_EX_NOREDIRECTIONBITMAP`). If hardware
  video is unavailable the player falls back to the software decoder
  automatically.
- **Instant switch.** The reveal frame is the cached first frame, and while
  the circle is animating the hidden video player opens, decodes and presents
  its first frame. The panes are revealed the moment the circle covers the
  desktop, so there is no wait on GPU setup or the shell's wallpaper swap.
- **No shell flash.** Switching to a video does not write a new static
  wallpaper underneath it, so Explorer never slots a fresh WorkerW above the
  playing pane. The first frame is written as the static poster when the video
  stops or the daemon quits.
- **Fit and speed.** `video_fit` is `cover` (centre-crop fill), `contain`
  (letterbox on black) or `stretch`. `video_speed` scales playback without
  re-decoding.
- **Pause rules.** Pause on fullscreen, maximized window (optional in
  settings), battery power (optional), session lock and display off. Paused
  time is excluded from the frame clock, so playback resumes where it stopped.

## CLI

```text
wallo                          gallery + resident daemon (hotkey toggle)
wallo --gallery                open the gallery once and exit
wallo --settings               open the settings window and exit
wallo --daemon                 resident daemon only, no gallery at start
wallo --daemon --interval 600  rotate every 10 minutes
wallo --set "C:\path\a.jpg"    apply one image or video and exit
wallo --random                 apply a random file and exit
wallo --next                   apply the file after the last one and exit
wallo --list                   print the library
```

Options: `--folder PATH`, `--shuffle`, `--recursive`, `--interval SECONDS`,
`--transition-ms MS`.

```powershell
wallo --set downloads\wallhaven-21j38m.jpg
wallo --set "docs\Black Dragon 4K Live Wallpaper.mp4"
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
| Right-click | Menu: Open gallery, Next wallpaper, Settings, Open wallpaper folder, Quit |

Hidden icons live in the Windows overflow flyout, so pin the `w` icon to the
taskbar if you want it always visible. Quitting from the menu unregisters the
hotkey, writes the current video's first frame as the desktop wallpaper and
exits cleanly.

To start with Windows, drop a shortcut to the following into `shell:startup`:

```text
wallo.exe --daemon --interval 1800
```

Add `--folder` if your library is not the default.

## Library and settings

The default library is `downloads/` next to the app. Supported image formats:
jpg, jpeg, png, bmp, webp, gif. Supported video formats: mp4, m4v, mov, webm,
mkv, avi, wmv, mpg, mpeg. `recursive` includes subfolders.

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
  "transition_ms": 700,
  "pause_on_fullscreen": true,
  "pause_on_maximized": true,
  "pause_on_battery": false,
  "video_fit": "cover",
  "video_speed": 1.0
}
```

| Key | Meaning |
| --- | --- |
| `folder` | Wallpaper library (images and videos), absolute or relative |
| `shuffle` | Random instead of sorted order for `--next` and rotation |
| `recursive` | Include subfolders |
| `interval` | Daemon auto-rotate interval in seconds, 0 = off |
| `last` | Maintained automatically for `--next` |
| `transition_ms` | Circle animation length in ms (100 to 3000, default 700) |
| `pause_on_fullscreen` | Pause video while a fullscreen app owns the foreground (default `true`) |
| `pause_on_maximized` | Pause video while a maximized window owns the foreground (default `true`) |
| `pause_on_battery` | Pause video on battery power (default `false`) |
| `video_fit` | `cover` (default), `contain`, or `stretch` |
| `video_speed` | Playback speed multiplier (default `1.0`) |

Open **Settings** from the tray menu (or `wallo --settings`, or `s` in the
gallery) to change these in a window; edits are saved to `settings.json`
immediately and the running daemon reloads them, including switching video fit
live.

## How it works

```text
wallo
  main        clap entry, mode dispatch, panic log
  config      settings load/save (atomic write), video options
  library     recursive scan + ordering (images and videos)
  wallpaper   per-monitor cover compose, BMP frame cache, SystemParametersInfoW
  transition  circle reveal under the desktop icons
  video       video engine: pacing, pause rules, software decoder fallback
  video_gpu   DXVA decode + D3D11 video processor + DirectComposition panes
  settings_ui custom-drawn settings window with instant save/reload
  resize      low-memory triangle resampler (no f32 full-image intermediate)
  picker      layered-window cover-flow compositor
  thumb       thumbnail decode, video play badge, card sprite bake, disk cache
  daemon      global hotkey + tray icon + rotation loop + video lifecycle
  tray        Shell_NotifyIcon wrapper, context menu, icon loading
  win32       hand-rolled user32/gdi32/advapi32/winmm/dwm bindings
```

### Switch path (images)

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

### Switch path (videos)

1. The cached first frame (decoded on a background warmer when the card is
   centred in the gallery, or on demand) drives the reveal and is the poster
   written when the video stops.
2. As the circle starts growing, the hidden player thread opens Media
   Foundation with a D3D11 device manager, configures NV12 hardware output,
   builds one swap chain + video processor per monitor and presents its first
   frame.
3. At full cover the old video is stopped, the new panes are revealed directly
   beneath the transition panes, and the reveal panes are removed. No static
   wallpaper write happens here, so the shell doesn't churn WorkerW above the
   video.
4. Each frame is decoded to an NV12 texture, blitted by the GPU video
   processor into the swap chain back buffer in the chosen fit mode, and
   presented with zero CPU pixel copies. A lightweight z-order guard only lifts
   the panes above foreign shell `WorkerW` windows.
5. Frame pacing follows the video timestamps and `video_speed`; pause rules
   stop presenting while the window clock is frozen. On a GPU runtime error
   the player restarts once in the software decode path.

### Gallery path

- Card sprites are baked once with the drop shadow and premultiplied alpha, then
  cached on disk keyed by path, mtime, size, and card dimensions. Video cards
  use the decoded first frame and get a play badge.
- Each frame composites row-parallel with rayon against those sprites.
- The centred card's full-screen frame (or video first-frame canvas) is
  prewarmed by one below-normal-priority worker, debounced to the last settled
  card, so `enter` never waits on a decode.
- Input is drained before every frame; keys and wheel events bypass the 60 fps
  pacing gate. The 1 ms timer period is requested only while the gallery moves.

### Performance

Measured on Windows 11, 1888×844 gallery, 1920×1200 display:

| Case | Result |
| --- | --- |
| 4K video wallpaper (GPU decode, 3840×2160 → 1920×1200) | **~2% CPU**, usually 100–200 MB working set, ~380 MB private commit |
| 4K video wallpaper, legacy software path | ~40% CPU, ~700 MB RAM (before GPU path) |
| Cached image switch | ~40–90 ms wall, 16–47 ms CPU, ~7 MB peak working set |
| Idle daemon | ~9 MB working set, ~2.8 MB private, 0 ms CPU/s |
| Open, settled gallery | ~40 MB working set, ~24 MB private, 0 ms CPU/s |
| Wheel-scroll frame | ~1–3 ms CPU per frame |

The GPU video path keeps every frame on the GPU: decode (DXVA), scale/crop,
NV12→BGRA conversion and present all happen in device memory. The rayon pool
is capped at `min(cores, 8)`; set `WALLO_THREADS` to override.

### Cache

Both caches live under `%LOCALAPPDATA%\wallo\` and fill on demand. Deleting the
folder is always safe.

```text
cards\    baked card sprites (path + mtime + size + card dims keyed)
frames\   ready-to-set BMPs and video first-frame canvases
```

Stale generations are pruned on startup. A crash log lands in
`%LOCALAPPDATA%\wallo\crash.log`.

## Project layout

```text
src/          current Rust implementation
assets/       app icon, manifest, Windows resource script and demo media
installer/    Inno Setup script and sample wallpapers
docs/         screenshots and release notes
downloads/    default portable library (contents not versioned)
```

## Troubleshooting

- **"no images found"** — point `--folder` at a folder with supported images
  or videos, or add some to `downloads/`.
- **Video falls back to software / stutters** — check that the GPU driver
  exposes a D3D11 video processor and hardware decoder for the codec. Setting
  `WALLO_DEBUG_VIDEO=1` logs the GPU setup failure and fallback reason.
- **Video pauses unexpectedly** — check the pause rules in Settings: a
  fullscreen app, maximized window or battery power can pause playback by
  default (maximized/fullscreen are on by default).
- **Hotkey does nothing** — another app owns the combo. The daemon falls back to
  opening the gallery once; `ctrl+alt+g` is global and exclusive.
- **Gallery opens without focus** — start it through the daemon (bare `wallo` or
  `--daemon`), which passes foreground rights to the child.
- **Startup errors** — run the debug build or a console build so `eprintln!`
  output is visible; release builds show a message box and write `crash.log`.

## License

MIT. See [`LICENSE`](LICENSE).
