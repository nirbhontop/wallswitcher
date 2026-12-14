# wallo 2.2.2

The circle is the only animation, with no second fade after it.

## Download

- **installer.exe** — per-user Inno Setup installer, no admin prompt
- **wallo-v2.2.2-windows-x64.zip** — portable extract-and-run
- Windows 10/11 x64

## Changes

- **Fix: no second fade after the circle on Windows 11 24H2+.** The shell
  applies a new wallpaper by crossfading in a fresh desktop layer, whatever
  the animation setting says. wallo now keeps the circle on top of it for the
  whole swap, so the fade plays out of sight (capped at 4 s).
- **The circle is the only switch animation.** The `transition` setting and
  the `--transition` flag are gone. `transition_ms` is now clamped to
  100–3000 ms (default 700). An old `"transition"` key in `settings.json` is
  ignored.

## Build

```powershell
cargo build --release --locked
ISCC.exe installer\wallo.iss
```
