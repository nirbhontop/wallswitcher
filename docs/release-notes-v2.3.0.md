# wallo 2.3.0

Video wallpapers with GPU decoding — 4K live wallpapers at about 2% CPU.

## Download

- **installer.exe** — per-user Inno Setup installer, no admin prompt
- **wallo-v2.3.0-windows-x64.zip** — portable extract-and-run
- Windows 10/11 x64

## Changes

- **Video wallpapers.** MP4, M4V, MOV, WebM, MKV, AVI, WMV, MPG and MPEG files
  can live in the same library as images. Video cards get a play badge and
  their first frame is decoded on demand.
- **Hardware GPU pipeline.** Media Foundation DXVA decodes into NV12 GPU
  textures; a D3D11 video processor handles fit (cover / contain / stretch)
  and NV12→BGRA conversion straight into per-monitor DirectComposition swap
  chains. No CPU pixel copies, no GDI blit. A working 4K video wallpaper now
  uses about **2% CPU** and **usually 100–200 MB working set (~380 MB private
  commit)**, down from roughly 40% CPU and 700 MB on the old software path.
  The software path stays as an automatic fallback when hardware video is
  unavailable.
- **Instant switching.** The video player opens hidden while the circle
  reveal is animating and presents its first frame before the reveal covers
  the desktop, so switching to a video lands in under a second. The first
  frame is cached and used as the reveal frame and as the desktop poster when
  the video stops or wallo quits.
- **Smooth transitions.** Video panes slot beneath the reveal panes and keep
  clear of the shell's wallpaper WorkerW windows, with no static wallpaper
  write during a video switch, so old and new wallpapers never flicker
  against each other during the circle animation.
- **Pause rules.** Videos pause on fullscreen apps, maximized windows
  (optional), battery power (optional), session lock and display off, and
  resume from the same timestamp. `video_fit` and `video_speed` are applied
  live.
- **Settings window.** New custom-drawn settings panel (tray → Settings…,
  `wallo --settings`, or `s` in the gallery) for video fit, speed, pause
  rules, circle length, rotation interval, shuffle and recursion. Every
  change saves immediately and reloads the daemon.
- **Colour accuracy.** First-frame conversion now uses BT.709 limited-range
  coefficients matching the GPU video processor; the frame cache generation
  was bumped so old posters regenerate.

## Build

```powershell
cargo build --release --locked
ISCC.exe installer\wallo.iss
```
