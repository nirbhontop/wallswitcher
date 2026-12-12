# wallo 2.1.1

Sample library refresh. The installer now seeds two real wallpapers instead of
generated placeholders.

## Download

- **installer.exe** — per-user Inno Setup installer, no admin prompt
- **wallo-v2.1.1-windows-x64.zip** — portable extract-and-run
- Windows 10/11 x64

## Changes

- `installer/samples/` now ships `temple.jpg` (snow-lit mountain shrine) and
  `garage.jpg` (night garage, teal coupe), both 3840×2160.
- Samples are still copied to `%LOCALAPPDATA%\wallo\downloads` only when the
  folder does not already have files with those names, so existing libraries are
  untouched.
- No code changes from 2.1.0: tray icon, right-click menu, `ctrl+alt+g`, and the
  gallery behave exactly the same.

## Installer

Per-user Inno Setup package:

- installs to `%LOCALAPPDATA%\Programs\wallo` (no UAC)
- Start Menu shortcuts, optional desktop icon
- optional "start with Windows" task (`wallo.exe --daemon --interval 1800`)
- seeds `%LOCALAPPDATA%\wallo\downloads` with the two sample wallpapers
- writes `settings.json` pointing at that library
- stops running wallo processes before upgrading or uninstalling

## Build

```powershell
cargo build --release --locked
ISCC.exe installer\wallo.iss
```
