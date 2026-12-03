"""Capture the real settings canvas after toolbar maximize, restore, and F11."""

import argparse
import ctypes
import hashlib
import json
from pathlib import Path
import sqlite3
import tempfile
import time

from PIL import ImageGrab
import win32api
import win32gui
from verify_browser_controls import application, chord
from verify_fullscreen import foreground
from verify_link_preview import user, wait


def run(exe, capture_dir, baseline, display):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    prior = user.GetForegroundWindow()
    results = {}
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            data = Path(tmp) / "AerisPrototype"
            data.mkdir()
            with sqlite3.connect(data / "library.sqlite") as db:
                db.executescript("""
                    CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO visual_preferences VALUES('look.system',0),('look.manualDark',1),('motion.instant',1);
                """)
            with application(str(exe), tmp, "--open-full", "about:blank") as (_, hwnd):
                wait(lambda: foreground(hwnd), "fixture foreground")
                field = user.GetDlgItem(hwnd, 380)
                chord(hwnd, 0xBC, lambda: user.IsWindowVisible(field))
                displays = win32api.EnumDisplayMonitors()
                left, top, right, bottom = win32api.GetMonitorInfo(
                    displays[display][0]
                )["Work"]

                def place():
                    win32gui.SetWindowPos(
                        hwnd,
                        -1,
                        left + 84,
                        top + 72,
                        min(1200, right - left - 96),
                        min(820, bottom - top - 96),
                        0x10,
                    )
                    return win32gui.GetWindowRect(hwnd)[:2] == (left + 84, top + 72)

                wait(place, "target monitor")
                scale = user.GetDpiForWindow(hwnd) / 96

                def geometry():
                    return win32gui.GetClientRect(hwnd)[2:]

                def capture(name):
                    time.sleep(0.35)
                    width, height = geometry()
                    x, y = win32gui.ClientToScreen(hwnd, (0, 0))
                    image = ImageGrab.grab(
                        (x, y, x + width, y + height),
                        include_layered_windows=True,
                        all_screens=True,
                    ).convert("RGB")
                    pixels = [
                        image.getpixel((int(width * fx), int(height * fy)))
                        for fx, fy in (
                            (0.89, 0.17),
                            (0.91, 0.49),
                            (0.89, 0.84),
                            (0.62, 0.91),
                        )
                    ]
                    if capture_dir:
                        capture_dir.mkdir(parents=True, exist_ok=True)
                        image.save(capture_dir / f"{name}.png")
                    marker = image.crop(
                        (
                            width - round(140 * scale),
                            round(17 * scale),
                            width - round(17 * scale),
                            round(47 * scale),
                        )
                    )
                    ink = sum(
                        n
                        for n, rgb in marker.getcolors(marker.width * marker.height)
                        if min(rgb) > 110
                    )
                    results[name] = {
                        "client_pixels": [width, height],
                        "client_screen_origin": [x, y],
                        "settings_canvas_samples": pixels,
                        "settings_toolbar_ink": ink,
                    }

                    return pixels

                def green():
                    point = round(60 * scale) | (round(23 * scale) << 16)
                    user.SendMessageW(hwnd, 0x201, 1, point)
                    user.SendMessageW(hwnd, 0x202, 0, point)

                normal = geometry()
                restored_rect = win32gui.GetWindowRect(hwnd)
                monitor = win32api.GetMonitorInfo(win32api.MonitorFromWindow(hwnd, 2))

                def bounds():
                    x, y = win32gui.ClientToScreen(hwnd, (0, 0))
                    width, height = geometry()
                    return (x, y, x + width, y + height)

                capture("restored_initial")
                assert results["restored_initial"]["settings_toolbar_ink"] > 8, results
                green()
                wait(
                    lambda: user.IsZoomed(hwnd) and geometry()[0] > normal[0],
                    "toolbar maximize",
                )
                maximized = geometry()
                assert bounds() == tuple(monitor["Work"]), (bounds(), monitor)
                expanded = capture("maximized")
                if baseline:
                    assert results["maximized"]["settings_toolbar_ink"] < 8, results
                    return results

                def painted(samples):
                    return (
                        all(6 < min(p) < 110 for p in samples)
                        and list(results.values())[-1]["settings_toolbar_ink"] > 8
                    )

                assert painted(expanded), expanded
                user.PostMessageW(hwnd, 0x100, 0x7A, 1)
                wait(
                    lambda: bounds() == tuple(monitor["Monitor"]),
                    "maximized to borderless monitor",
                )
                assert painted(capture("maximized_to_fullscreen"))
                user.PostMessageW(hwnd, 0x100, 0x7A, 1)
                wait(
                    lambda: user.IsZoomed(hwnd) and bounds() == tuple(monitor["Work"]),
                    "fullscreen returns to maximized work area",
                )
                assert painted(capture("fullscreen_to_maximized"))
                green()
                wait(
                    lambda: not user.IsZoomed(hwnd) and geometry() == normal,
                    "toolbar restore",
                )
                assert painted(capture("restored_again"))
                user.PostMessageW(hwnd, 0x100, 0x7A, 1)
                wait(lambda: geometry() != normal, "F11 enters fullscreen")
                assert painted(capture("fullscreen"))
                user.PostMessageW(hwnd, 0x100, 0x7A, 1)
                wait(lambda: geometry() == normal, "F11 restores the window")
                assert win32gui.GetWindowRect(hwnd) == restored_rect
                assert painted(capture("fullscreen_restored"))
                user.ShowWindow(hwnd, 3)
                wait(lambda: geometry() == maximized, "system maximize")
                assert painted(capture("system_maximized"))
                user.ShowWindow(hwnd, 9)
                wait(lambda: geometry() == normal, "system restore")
        return results
    finally:
        if user.IsWindow(prior):
            user.SetForegroundWindow(prior)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("--captures", type=Path)
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--display", type=int, default=0)
    args = parser.parse_args()
    exe = args.exe.resolve()
    result = run(exe, args.captures, args.baseline, args.display)
    print(
        json.dumps(
            {
                "executable_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
                "observed": result,
            },
            indent=2,
        )
    )
