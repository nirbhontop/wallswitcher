# wallo 2.0.0

The Rust rewrite. Same idea, none of the Python: one native binary that sets the
Windows desktop wallpaper through `SystemParametersInfoW`, plus a cover-flow
gallery built on a layered window with per-pixel alpha.

## Download

- **installer.exe** — per-user Inno Setup installer, no admin prompt
- **wallo-v2.0.0-windows-x64.zip** — portable extract-and-run
- Windows 10/11 x64

## Highlights

- **Instant switches.** Cached wallpapers apply in ~40–90 ms wall / 16–47 ms
  CPU, with ~7 MB peak working set. Composition happens once per image + screen
  and is cached as a ready-to-set 32-bpp BMP.
- **Cover-flow gallery.** Centred card at full size, neighbours on an evenly
  spaced rail, infinite looping in both directions. Baked card sprites with drop
  shadows, premultiplied alpha, row-parallel rayon compositing.
- **Keyboard and wheel first.** Arrows / pageup / pagedown / home / end, momentum
  scrolling, click to apply, `r` for random, `enter` to confirm, `esc` to close.
- **Zero idle cost.** Daemon and settled gallery block on an empty message queue:
  0 ms CPU per second while idle. The 1 ms timer period is only held while the
  gallery is moving.
- **Global hotkeys without AutoHotkey.** `ctrl+alt+g` and `win+shift+w` toggle the
  gallery. The daemon launches the picker without a console and passes it
  foreground rights.
- **Multi-monitor.** Composes against the virtual screen with per-monitor
  centre-crop fill, DPI aware.
- **Disk caches.** Card sprites and composed frames live under
  `%LOCALAPPDATA%\wallo\`; stale generations are pruned on startup. Deleting the
  folder is always safe.
- **Small binary.** Rust release build with LTO, stripped symbols, one exe.

## CLI

```text
wallo                          gallery + resident daemon
wallo --gallery                open once and exit
wallo --daemon --interval 600  rotate every 10 minutes
wallo --set <file>             apply one file and exit
wallo --random                 apply a random file and exit
wallo --next                   apply the file after the last one and exit
wallo --list                   print the library
```

Options: `--folder`, `--shuffle`, `--recursive`, `--interval`.

## Upgrading from 1.x

The Python app (`legacy/`) is archived. `settings.json` keys carry over
(`folder`, `shuffle`, `recursive`, `interval`, `last`); the old AutoHotkey
launcher is no longer needed because the daemon registers hotkeys itself.
Existing `%LOCALAPPDATA%\wallo` caches are disposable and rebuild on demand.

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

CI runs `cargo fmt --check`, `cargo clippy -D warnings`, a locked release build,
and a `--help` smoke test on `windows-latest`.

## Known notes

- Windows-only by design; the win32 layer is hand-rolled bindings.
- Hotkeys are exclusive: if another app owns the combo, registration fails and
  the daemon reports it.
- The gallery is intentionally tray-less; close it with `esc` or the same
  hotkey.

**Full changelog:** Rust core, layered-window gallery, sprite/frame caches,
virtual-screen composition, global hotkey daemon, rotation timer, panic log, CLI
flags, CI.

**License:** MIT.
