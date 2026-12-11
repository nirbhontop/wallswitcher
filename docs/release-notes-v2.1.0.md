# wallo 2.1.0

The tray release. The resident daemon now owns a notification-area icon, so the
gallery and the wallpaper folder are one right-click away.

## Download

- **installer.exe** — per-user Inno Setup installer, no admin prompt
- **wallo-v2.1.0-windows-x64.zip** — portable extract-and-run
- Windows 10/11 x64

## Highlights

- **Tray icon.** `wallo` and `wallo --daemon` drop a `w` icon in the notification
  area. Single or double click toggles the gallery.
- **Right-click menu.** Open gallery, Next wallpaper, Open wallpaper folder,
  Quit. "Open wallpaper folder" launches Explorer at the active library, even
  when the default folder handler is broken.
- **Survives Explorer restarts.** The icon re-registers on `TaskbarCreated`.
- **Single instance.** A second launch wakes the running daemon instead of
  stacking a second tray icon; the second process exits immediately.
- **Clean uninstall.** The uninstaller stops running wallo processes first, so
  the exe is never locked mid-removal.
- **App icon.** The exe, shortcuts, installer and tray icon all share the same
  generated icon; file metadata reports 2.1.0.

## Installer

`installer.exe` is a per-user Inno Setup package:

- installs to `%LOCALAPPDATA%\Programs\wallo` (no UAC)
- Start Menu shortcuts, optional desktop icon
- optional "start with Windows" task, which runs
  `wallo.exe --daemon --interval 1800`
- seeds `%LOCALAPPDATA%\wallo\downloads` with two sample wallpapers
- writes `settings.json` pointing at that library
- licence page, version metadata, standard uninstaller

## Existing behaviour

- **Instant switches.** Cached wallpapers apply in ~40–90 ms wall / 16–47 ms
  CPU, with ~7 MB peak working set.
- **Cover-flow gallery.** Centred card at full size, neighbours on an evenly
  spaced rail, infinite looping in both directions.
- **Keyboard and wheel first.** Arrows / pageup / pagedown / home / end,
  momentum scrolling, click to apply, `r` for random, `enter` to confirm, `esc`
  to close.
- **Zero idle cost.** Daemon and settled gallery block on an empty message queue:
  0 ms CPU per second while idle.
- **Multi-monitor aware.** Per-monitor centre-crop fill composed into the virtual
  screen, DPI aware.

## Build

```powershell
cargo build --release --locked
.\target\release\wallo.exe --help
```

Requires Rust stable with the MSVC toolchain. The installer is built with Inno
Setup 6/7 from `installer\wallo.iss`:

```powershell
ISCC.exe installer\wallo.iss
```

The exe icon and version resource come from `assets\wallo.rc` through `rc.exe`
from the Windows SDK; the build still succeeds without it.

CI runs `cargo fmt --check`, `cargo clippy -D warnings`, a locked release build,
and a `--help` smoke test on `windows-latest`.
