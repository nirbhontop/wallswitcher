"""wallo - a clean wallpaper studio for Windows.

Folder library, crossfade transitions, auto-rotation, an infinite-scroll
wallhaven browser, trackpad gestures, and a win+shift+W AutoHotkey launcher.
"""

from __future__ import annotations

import ctypes
import hashlib
import io
import json
import os
import queue
import random
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import webbrowser
import winreg
from ctypes import wintypes
from pathlib import Path

import tkinter as tk
from tkinter import filedialog, messagebox
from PIL import Image, ImageDraw, ImageGrab, ImageOps, ImageTk

APP_NAME = "wallo"
APP_VERSION = "1.1"
BASE = Path(__file__).resolve().parent
SETTINGS = BASE / "settings.json"
DOWNLOADS = BASE / "downloads"
DOWNLOADS.mkdir(exist_ok=True)
THUMB_DIR = Path(os.environ.get("LOCALAPPDATA", str(BASE))) / APP_NAME / "thumbs"
THUMB_DIR.mkdir(parents=True, exist_ok=True)

IMAGE_EXTS = {".jpg", ".jpeg", ".png", ".bmp", ".gif", ".webp", ".tif", ".tiff", ".avif"}

# palette
BG = "#0b0b10"
SURFACE = "#13131b"
SURFACE2 = "#1b1b26"
SURFACE3 = "#272735"
SURFACE4 = "#353546"
TEXT = "#ececf3"
MUTED = "#9091a5"
DIM = "#616277"
ACCENT = "#a8e6a1"
ACCENT_DIM = "#1c2a20"
ACCENT_SOFT = "#2a3d2e"
RED = "#f28b9c"
PEACH = "#f5b98b"

FONT = "Segoe UI"
FONT_SEMI = "Segoe UI Semibold"
MONO = "Consolas"

PAD = 26
SIDEBAR_W = 248
GAP = 18
CARD_PAD = 8
CARD_RADIUS = 11
ZOOM_LEVELS = [(204, 114), (232, 130), (260, 146), (288, 162)]
DEFAULT_ZOOM = 1
BASE_THUMB_W, BASE_THUMB_H = 600, 338
BASE_RADIUS = 24
THUMB_VERSION = 4

BATCH_WALL = 12
BATCH_LIB = 15

SPI_SETDESKWALLPAPER = 0x0014
SPI_GETDESKWALLPAPER = 0x0073
SPIF_UPDATEINIFILE = 0x01
SPIF_SENDCHANGE = 0x02

SM_XVIRTUALSCREEN = 76
SM_YVIRTUALSCREEN = 77
SM_CXVIRTUALSCREEN = 78
SM_CYVIRTUALSCREEN = 79

WALLHAVEN_API = "https://wallhaven.cc/api/v1/search"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) wallo/1.1"

user32 = ctypes.windll.user32


# ---------------------------------------------------------------- win32 bits

def enable_dpi_awareness() -> None:
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(1)
    except Exception:
        try:
            user32.SetProcessDPIAware()
        except Exception:
            pass


class RECT(ctypes.Structure):
    _fields_ = [
        ("left", wintypes.LONG),
        ("top", wintypes.LONG),
        ("right", wintypes.LONG),
        ("bottom", wintypes.LONG),
    ]


MonitorProc = ctypes.WINFUNCTYPE(
    ctypes.c_int, wintypes.HMONITOR, wintypes.HDC, ctypes.POINTER(RECT), wintypes.LPARAM
)


def monitor_rects() -> list[tuple[int, int, int, int]]:
    rects: list[tuple[int, int, int, int]] = []

    def _cb(hmon, hdc, lprc, data):
        r = lprc.contents
        if r.right > r.left and r.bottom > r.top:
            rects.append((r.left, r.top, r.right, r.bottom))
        return 1

    try:
        user32.EnumDisplayMonitors(None, None, MonitorProc(_cb), 0)
    except Exception:
        pass
    return rects


def virtual_screen() -> tuple[int, int, int, int]:
    x = user32.GetSystemMetrics(SM_XVIRTUALSCREEN)
    y = user32.GetSystemMetrics(SM_YVIRTUALSCREEN)
    w = user32.GetSystemMetrics(SM_CXVIRTUALSCREEN)
    h = user32.GetSystemMetrics(SM_CYVIRTUALSCREEN)
    if w <= 0 or h <= 0:
        w, h = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
        x, y = 0, 0
    return x, y, w, h


def set_wallpaper(path: Path) -> bool:
    try:
        with winreg.OpenKey(
            winreg.HKEY_CURRENT_USER,
            r"Control Panel\Desktop",
            0,
            winreg.KEY_SET_VALUE,
        ) as key:
            winreg.SetValueEx(key, "WallpaperStyle", 0, winreg.REG_SZ, "10")
            winreg.SetValueEx(key, "TileWallpaper", 0, winreg.REG_SZ, "0")
    except OSError:
        pass
    ok = user32.SystemParametersInfoW(
        SPI_SETDESKWALLPAPER, 0, str(path), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE
    )
    return bool(ok)


def current_wallpaper() -> str:
    buf = ctypes.create_unicode_buffer(1024)
    try:
        user32.SystemParametersInfoW(SPI_GETDESKWALLPAPER, 1024, buf, 0)
    except Exception:
        return ""
    return buf.value or ""


def grab_desktop() -> Image.Image | None:
    try:
        return ImageGrab.grab(all_screens=True).convert("RGB")
    except Exception:
        return None


def compose_for_monitors(src: Image.Image) -> tuple[Image.Image, tuple[int, int, int, int]]:
    vx, vy, vw, vh = virtual_screen()
    canvas = Image.new("RGB", (vw, vh), (12, 12, 18))
    rects = monitor_rects() or [(vx, vy, vx + vw, vy + vh)]
    src = src.convert("RGB")
    for left, top, right, bottom in rects:
        w, h = right - left, bottom - top
        if w < 2 or h < 2:
            continue
        tile = ImageOps.fit(src, (w, h), Image.LANCZOS, centering=(0.5, 0.5))
        canvas.paste(tile, (left - vx, top - vy))
    return canvas, (vx, vy, vw, vh)


# ---------------------------------------------------------------- library

def scan_images(folder: Path, recursive: bool) -> list[Path]:
    if not folder.is_dir():
        return []
    found: list[Path] = []
    if recursive:
        for root, _dirs, files in os.walk(folder):
            for name in files:
                p = Path(root) / name
                if p.suffix.lower() in IMAGE_EXTS:
                    found.append(p)
    else:
        for p in folder.iterdir():
            if p.is_file() and p.suffix.lower() in IMAGE_EXTS:
                found.append(p)
    return found


def thumbnail_for(path: Path) -> Path:
    try:
        stamp = f"{path.resolve()}:{path.stat().st_mtime_ns}:{path.stat().st_size}"
    except OSError:
        stamp = str(path)
    token = f"v{THUMB_VERSION}:{BASE_THUMB_W}x{BASE_THUMB_H}:{stamp}"
    key = hashlib.md5(token.encode("utf-8", "replace")).hexdigest()
    return THUMB_DIR / f"{key}.png"


def round_corners(img: Image.Image, radius: int) -> Image.Image:
    img = img.convert("RGBA")
    w, h = img.size
    radius = max(0, min(radius, w // 2, h // 2))
    if radius <= 0:
        return img
    mask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, w - 1, h - 1), radius=radius, fill=255)
    img.putalpha(mask)
    return img


def make_thumbnail(src: Path, dest: Path) -> None:
    with Image.open(src) as img:
        img = ImageOps.exif_transpose(img)
        img = ImageOps.fit(img.convert("RGB"), (BASE_THUMB_W, BASE_THUMB_H), Image.LANCZOS)
        img = round_corners(img, BASE_RADIUS)
    tmp = dest.with_name(f"{dest.name}.{threading.get_ident()}.tmp")
    img.save(tmp, "PNG", optimize=True)
    os.replace(tmp, dest)


def human_name(path: Path) -> str:
    name = path.stem.replace("_", " ").replace("-", " ").strip()
    return name[:1].upper() + name[1:] if name else path.name


def mb(size: int) -> str:
    return f"{size / 1_048_576:.1f} MB" if size else ""


def short_folder(path: Path) -> str:
    try:
        if path.resolve() == DOWNLOADS.resolve():
            return "downloads"
    except OSError:
        pass
    if path.name:
        parent = path.parent.name
        return f"{parent}/{path.name}" if parent else path.name
    return str(path)


# ---------------------------------------------------------------- http

def http_get_json(url: str, params: dict | None = None) -> dict:
    if params:
        url = url + "?" + urllib.parse.urlencode(params)
    req = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": "application/json"})
    with urllib.request.urlopen(req, timeout=25) as resp:
        return json.loads(resp.read().decode("utf-8"))


def http_get_bytes(url: str) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=45) as resp:
        return resp.read()


# ---------------------------------------------------------------- settings

def load_settings() -> dict:
    try:
        return json.loads(SETTINGS.read_text(encoding="utf-8"))
    except Exception:
        return {}


def save_settings(data: dict) -> None:
    try:
        SETTINGS.write_text(json.dumps(data, indent=2), encoding="utf-8")
    except OSError:
        pass


# ---------------------------------------------------------------- UI helpers

SORT_LABELS = ["top", "hot", "views", "favorites", "new"]
SORT_VALUES = {
    "top": "toplist",
    "hot": "hot",
    "views": "views",
    "favorites": "favorites",
    "new": "date_added",
}
RANGES = ["1d", "3d", "1w", "1M", "3M", "6M", "1y"]


def button(parent, text, command, *, accent=False, small=False, ghost=False, width=None):
    base = ACCENT if accent else (parent.cget("bg") if ghost else SURFACE2)
    if accent:
        hover = "#b9f0b2"
        fg = BG
    elif ghost:
        hover = SURFACE2
        fg = MUTED
    else:
        hover = SURFACE3
        fg = TEXT
    b = tk.Button(
        parent,
        text=text,
        command=command,
        bg=base,
        fg=fg,
        activebackground=hover,
        activeforeground=fg,
        relief="flat",
        bd=0,
        highlightthickness=0,
        cursor="hand2",
        font=(FONT_SEMI, 9 if small else 10),
        padx=11 if small else 14,
        pady=5 if small else 8,
        width=width or 0,
    )

    def on_enter(_e):
        b.configure(bg=hover, fg=ACCENT if ghost else fg)

    def on_leave(_e):
        b.configure(bg=base, fg=fg)

    b.bind("<Enter>", on_enter)
    b.bind("<Leave>", on_leave)
    return b


def toggle(parent, text, var, command=None, bg=SURFACE):
    row = tk.Frame(parent, bg=bg)
    switch = tk.Canvas(
        row, width=34, height=18, bg=bg, highlightthickness=0, bd=0, cursor="hand2"
    )
    switch.pack(side="right", pady=1)
    label = tk.Label(
        row, text=text, bg=bg, fg=TEXT, font=(FONT, 9), anchor="w", cursor="hand2"
    )
    label.pack(side="left", fill="x", expand=True)

    def draw():
        switch.delete("all")
        on = bool(var.get())
        track = ACCENT if on else SURFACE3
        switch.create_oval(0, 2, 14, 16, fill=track, outline="")
        switch.create_oval(20, 2, 34, 16, fill=track, outline="")
        switch.create_rectangle(7, 2, 27, 16, fill=track, outline="")
        knob_x = 19 if on else 3
        switch.create_oval(knob_x, 4, knob_x + 10, 14, fill=BG if on else MUTED, outline="")

    def flip(_event=None):
        var.set(not bool(var.get()))
        if command:
            command()

    switch.bind("<Button-1>", flip)
    label.bind("<Button-1>", flip)
    var.trace_add("write", lambda *_a: draw())
    draw()
    return row


def section_label(parent, text, bg=SURFACE):
    return tk.Label(
        parent, text=text, bg=bg, fg=DIM, font=(FONT_SEMI, 8), anchor="w"
    )


def divider(parent, bg=SURFACE):
    line = tk.Frame(parent, bg=SURFACE2, height=1)
    line.pack(fill="x", pady=(12, 13))
    return line


def dropdown(parent, var, values, command, bg=BG):
    holder = tk.Frame(parent, bg=bg)
    label = tk.Label(
        holder, text=f"{var.get()} ▾", bg=SURFACE2, fg=TEXT, font=(FONT, 9),
        padx=11, pady=6, cursor="hand2",
    )
    label.pack()
    menu = tk.Menu(
        holder, tearoff=0, bg=SURFACE2, fg=TEXT,
        activebackground=ACCENT, activeforeground=BG,
        relief="flat", bd=0, font=(FONT, 9),
    )

    def pick(value):
        var.set(value)
        label.configure(text=f"{value} ▾")
        command(value)

    for value in values:
        menu.add_command(label=value, command=lambda v=value: pick(v))

    def open_menu(_event=None):
        label.configure(bg=SURFACE3)
        try:
            menu.tk_popup(label.winfo_rootx(), label.winfo_rooty() + label.winfo_height())
        finally:
            menu.grab_release()
            label.configure(bg=SURFACE2)

    label.bind("<Button-1>", open_menu)
    label.bind("<Enter>", lambda _e: label.configure(bg=SURFACE3))
    label.bind("<Leave>", lambda _e: label.configure(bg=SURFACE2))
    return holder


# __APPEND__
