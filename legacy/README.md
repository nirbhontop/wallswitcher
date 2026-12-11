# wallo (legacy)

> **Archived.** The current app is the native Rust build in the repository root.
> This folder is the previous Python 3 + Tkinter implementation, kept for
> reference.

A small Windows wallpaper switcher built for desktop-ricing setups: folder library,
crossfade transitions, auto-rotate, a built-in wallhaven.cc browser, and a
win+shift+W AutoHotkey shortcut that opens the app from anywhere.

![preview](preview.png)

## run it

```
python main.py
```

or double-click `run.bat` (starts without a console window).

Requires Python 3.10+ with Pillow and tkinter. Nothing else.

## library

- `downloads/` is the default library; every wallhaven pick you click lands here
- point it at any folder of images instead if you want (jpg, png, webp, gif, bmp, tiff), recursive optional
- downloads always stay in the library even when you point it somewhere else
- click a tile to set it instantly
- fade transition: borderless overlay crossfades from a desktop grab to the new wallpaper
- auto-rotate on an interval with shuffle, live countdown in the status bar
- per-monitor center-crop fill, same as Windows "Fill" mode
- remembers folder, interval, toggles, window size in `settings.json`

## wallhaven

Hit the **wallhaven** pill up top. It pulls top-rated wallpapers from wallhaven.cc:

- SFW only, general + anime categories (no people tab, no gooner bait)
- 16:9, at least 1920x1080, sorted by top / hot / views / favorites / newest
- click **go** to search, **more** to paginate
- the tab refreshes itself every 10 minutes while it's open, keeping the picks fresh (set `wall_refresh` in `settings.json`, seconds, to change it)
- click any tile to download it into `downloads/`, apply it instantly, and keep it in the library
- no API key needed; normal search still works without one

## win + shift + W (AutoHotkey)

AutoHotkey owns the combo as a launcher, so it always works — even when wallo is closed:

| keys              | action                                       |
| ----------------- | -------------------------------------------- |
| `win + shift + W` | launch wallo if closed · focus if open · minimize if focused |

Setup, once:

1. double-click `wallo.ahk` (needs AutoHotkey; v1.1 is already installed on this box)
2. it sits in the tray, wallo starts on the first press

`run-hotkey.bat` does the same thing if `.ahk` files aren't associated yet.
Want it armed at login? Drop a shortcut to `wallo.ahk` into `shell:startup`.

How it fits together:

- `wallo.ahk` — the hotkey, toggles the wallo window
- `start-wallo.vbs` — hidden launcher (pythonw first, python fallback)
- `run-hotkey.bat` — starts the ahk script
- `run-console.bat` — starts wallo with a console so startup errors are visible

The app no longer listens for win+shift+W itself, so there is no double-trigger.

## app keys

| key            | action                  |
| -------------- | ----------------------- |
| `click`        | set that wallpaper      |
| `left/right`   | move selection          |
| `enter`        | set selected            |
| `r`            | random wallpaper        |
| `f`            | toggle fade             |
| `space`        | toggle auto-rotate      |

Keys are ignored while typing in the search box.

## cli

```
python main.py --set "C:\path\to\wallpaper.jpg"
```

Sets it instantly, no window. Handy for scripts / shortcuts / Task Scheduler.

## notes

- wallhaven downloads land in `downloads/` next to the app and join the library automatically
- thumbnails cached in `%LOCALAPPDATA%\wallo\thumbs`
- wallpapers applied with `SystemParametersInfoW`, style Fill
- tested on Windows 11, Python 3.15, Pillow 13
