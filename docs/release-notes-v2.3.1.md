# wallo 2.3.1

Fixes Alt+Tab while a video wallpaper is playing, plus a fresh README demo.

## Download

- **installer.exe** — per-user Inno Setup installer, no admin prompt
- **wallo-v2.3.1-windows-x64.zip** — portable extract-and-run
- Windows 10/11 x64

## Changes

- **Alt+Tab fixed.** Video panes are children of the shell's `Progman` window,
  which attaches the video thread to Explorer's input queue. The player pump
  was draining that shared queue with an unfiltered `PeekMessage`, so it could
  swallow Explorer's task-switcher input. The player and transition pumps now
  retrieve messages only for their own windows, and the transition explicitly
  detaches the input queue after its panes are destroyed.
- **New README demo.** `assets/detail/demo.gif` and `assets/detail/demo.mp4`
  now show 4K video wallpapers, the cover-flow gallery and the circle switch.

## Build

```powershell
cargo build --release --locked
ISCC.exe installer\wallo.iss
```
