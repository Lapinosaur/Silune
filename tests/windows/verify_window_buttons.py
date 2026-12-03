"""Measure the window controls on the composed Windows desktop."""

import ctypes
import sqlite3
import sys
import tempfile
import time
from pathlib import Path

import win32gui
from ctypes import wintypes
from PIL import ImageChops, ImageGrab

from verify_browser_controls import application
from verify_fullscreen import foreground
from verify_link_preview import user, wait


def check(exe, dark):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        folder = Path(temp) / "AerisPrototype"
        folder.mkdir()
        with sqlite3.connect(folder / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO visual_preferences VALUES('look.system',0);
            """)
            db.execute("INSERT INTO visual_preferences VALUES('look.manualDark',?)", (int(dark),))
        with application(exe, temp, "--open-full", "aeris://bookmarks") as (_, window):
            foreground(window)
            user.SetWindowPos(window, -1, 90, 150, 820, 500, 0x10)
            scale = user.GetDpiForWindow(window) / 96

            def point(x, y=26):
                return round(x * scale) | (round(y * scale) << 16)

            def snap():
                x, y = win32gui.ClientToScreen(window, (0, 0))
                return ImageGrab.grab((x, y + round(15 * scale), x + round(70 * scale),
                                       y + round(37 * scale)), all_screens=True,
                                      include_layered_windows=True).convert("RGB")

            def moved(x):
                user.SetCursorPos(*win32gui.ClientToScreen(window, (round(x * scale), round(26 * scale))))
                user.SendMessageW(window, 0x200, 0, point(x))
                time.sleep(.12)
                return snap()

            def difference(a, b):
                return ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > 10 else 0).histogram()[255]

            def idle_sample():
                image = moved(72)
                colors = ((255, 96, 88), (254, 188, 46), (40, 200, 64))
                for cx, color in zip((19, 39, 59), colors):
                    region = image.crop((round((cx - 3) * scale), round(8 * scale),
                                         round((cx + 3) * scale), round(14 * scale)))
                    if any(max(abs(a - b) for a, b in zip(pixel, color)) > 3
                           for _, pixel in region.getcolors(1024)):
                        return None
                return image

            resting = wait(idle_sample, "three idle window controls")
            for x in (19, 39, 59):
                def hover_sample():
                    sample = moved(x)
                    if difference(resting, sample) < 20:
                        return None
                    for neighbor in (19, 39, 59):
                        if neighbor != x:
                            bounds = (round((neighbor - 9) * scale), 0,
                                      round((neighbor + 9) * scale), sample.height)
                            if difference(resting.crop(bounds), sample.crop(bounds)) > 2:
                                return None
                    return sample

                hot = wait(hover_sample, f"only {x} changes on hover")
                user.SendMessageW(window, 0x201, 1, point(x))
                time.sleep(.12)
                assert difference(hot, snap()) >= 7, ("press", dark, x)
                # Release outside the control, so the close and minimize actions are cancelled.
                moved(72)
                user.SendMessageW(window, 0x202, 0, point(72))
                moved(72)
                wait(lambda: difference(resting, snap()) <= max(6, difference(resting, hot) // 8),
                     f"resting appearance after leaving {x}")
            maximize = moved(59)
            for click in range(2):
                user.SendMessageW(window, 0x201, 1, point(59))
                user.SendMessageW(window, 0x202, 0, point(59))
                time.sleep(.25)
                if click == 0:
                    assert user.IsZoomed(window) and difference(moved(59), maximize) >= 3, "restore glyph"
            assert not user.IsZoomed(window)


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    original = user.GetForegroundWindow()
    cursor = wintypes.POINT()
    user.GetCursorPos(ctypes.byref(cursor))
    try:
        for dark in (False, True):
            check(str(Path(sys.argv[1]).resolve()), dark)
    finally:
        user.SetCursorPos(cursor.x, cursor.y)
        if original:
            user.SetForegroundWindow(original)
    print("Light and dark window controls: hover, pressed, leave, maximize and restore passed.")
