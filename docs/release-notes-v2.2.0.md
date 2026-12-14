# wallo 2.2.0

Circle switch animation, and much lower memory on first-time switches.

## Download

- **installer.exe** — per-user Inno Setup installer, no admin prompt
- **wallo-v2.2.0-windows-x64.zip** — portable extract-and-run
- Windows 10/11 x64

## Changes

- **Circle transition.** A small circle of the new wallpaper opens in the
  centre of each monitor and grows until it covers the old one. Only the
  wallpaper animates: desktop icons, taskbar, widgets and windows stay on top.
  DWM does the clipping, so a cached switch costs well under 1% CPU and ~18 MB.
- New settings: `"transition": "circle" | "none"` and `"transition_ms"`
  (default 700, 0 = instant). CLI: `--transition`, `--transition-ms`.
- **Lower memory.** A new resampler replaces `imageops::resize` and its
  full-size f32 buffer: a first-time 4K switch peaks at ~64 MB (was ~116 MB).
  Cold gallery cards decode two at a time.
- Embedded Windows 8+ compatibility manifest (required for the transition).

## Build

```powershell
cargo build --release --locked
ISCC.exe installer\wallo.iss
```
