# wallo 2.2.1

Only the circle plays when the wallpaper switches.

## Download

- **installer.exe** — per-user Inno Setup installer, no admin prompt
- **wallo-v2.2.1-windows-x64.zip** — portable extract-and-run
- Windows 10/11 x64

## Changes

- **Fix: the Windows crossfade no longer overlaps the circle.** Explorer
  played its own ~1 s wallpaper fade on top of the circle transition. wallo
  now switches that fade off for the moment of the swap. The change applies
  to the current session only, is never saved, and your setting is restored
  right after.

## Build

```powershell
cargo build --release --locked
ISCC.exe installer\wallo.iss
```
