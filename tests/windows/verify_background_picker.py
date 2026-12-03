"""Read the actual Settings menu bitmap and exercise saved wallpaper reuse across restarts."""

import ctypes
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import hashlib
import io
import json

import sqlite3
import sys
import tempfile
import threading
from pathlib import Path
from PIL import Image, ImageDraw
import win32gui
from ctypes import wintypes
from verify_native_bubbles import snapshot

from verify_address_line import value
from verify_browser_controls import application
from verify_link_preview import user, wait, windows
from verify_profile_clearing import menu
from verify_shortcut_badges import focused


@contextmanager
def restored_tab():
    ready = threading.Event()

    class Page(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            if self.path == "/ready":
                ready.set()
            elif self.path == "/":
                self.wfile.write(b"<title>Picker fixture</title><script>"
                                 b"onload=()=>fetch('/ready')</script>")

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Page) as server:
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}/", ready
        finally:
            server.shutdown()
            worker.join()


def activate(hwnd, label):
    field = wait(lambda: user.GetDlgItem(hwnd, 380), "Settings search control")
    if not user.IsWindowVisible(field):
        bounds = wintypes.RECT()
        assert user.GetClientRect(hwnd, ctypes.byref(bounds))
        scale = user.GetDpiForWindow(hwnd) / 96
        point = ((bounds.bottom - round(22 * scale)) << 16) | round(22 * scale)
        user.SendMessageW(hwnd, 0x201, 1, point)
        user.SendMessageW(hwnd, 0x202, 0, point)
        wait(lambda: user.IsWindowVisible(field), "opened Settings from sidebar")
    assert user.SendMessageW(field, 0x0C, 0, label)
    assert value(field) == label
    assert user.PostMessageW(field, 0x100, 13, 1)
    # The result is ready when the search text has cleared and focus has moved
    # to the Settings row. WM_GETTEXT reads the remote Edit control itself.
    wait(lambda: value(field) == "" and focused(hwnd, hwnd), "focused setting: " + label)
    assert user.PostMessageW(hwnd, 0x100, 13, 1)


def transparency_menu(proc, hwnd, theme):
    activate(hwnd, "Appearance")
    menu(proc.pid, hwnd, theme)
    wait(lambda: not windows(proc.pid, "#32768"), "apply " + theme)
    activate(hwnd, "Transparency")
    popup = wait(lambda: next(iter(windows(proc.pid, "#32768")), None), "Transparency menu")
    handle = user.SendMessageW(popup, 0x1E1, 0, 0)
    region = ctypes.windll.gdi32.CreateRectRgn(0, 0, 0, 0)
    assert region
    try:
        assert user.GetWindowRgn(popup, region) > 0, "themed menu window has no clip"
        assert not win32gui.PtInRegion(region, 0, 0), "square menu corner"
        assert win32gui.PtInRegion(region, 16, 8)
    finally:
        win32gui.DeleteObject(region)
    rows = []
    for i in range(user.GetMenuItemCount(handle)):
        label = ctypes.create_unicode_buffer(100)
        user.GetMenuStringW(handle, i, label, len(label), 0x400)
        bounds = wintypes.RECT()
        assert user.GetMenuItemRect(0, handle, i, ctypes.byref(bounds))
        rows.append((label.value, bounds, user.GetMenuState(handle, i, 0x400)))
    assert [label for label, _, _ in rows] == ["0%", "25%", "50%", "75%", "100%"]
    assert [label for label, _, state in rows if state & 8] == ["50%"]
    # Highlight a different value through Windows' menu navigation. Sampling away
    # from text and the checkmark distinguishes its highlight from the normal fill.
    user.SendMessageW(popup, 0x1E5, 1, 0)
    px, py, _, _ = win32gui.GetWindowRect(popup)
    image = snapshot(popup, client_only=False)

    def fill(index):
        rect = rows[index][1]
        return image.getpixel((rect.right - px - 16, (rect.top + rect.bottom) // 2 - py))

    normal, highlight = fill(0), fill(1)
    assert normal != highlight, (theme, normal, highlight)
    contrast = (wintypes.DWORD * 4)()
    contrast[0] = ctypes.sizeof(contrast)
    assert user.SystemParametersInfoW(0x42, contrast[0], ctypes.byref(contrast), 0)
    if contrast[1] & 1:
        def system_rgb(index):
            colour = user.GetSysColor(index)
            return (colour & 255, colour >> 8 & 255, colour >> 16 & 255)
        assert normal == system_rgb(5) and highlight == system_rgb(13)
    else:
        expected = (39, 39, 39) if theme == "Dark" else (250, 250, 250)
        assert normal == expected, (theme, normal)
    user.PostMessageW(popup, 0x100, 27, 1)
    wait(lambda: not windows(proc.pid, "#32768"), "Escape cancels the menu")
    user.PostMessageW(hwnd, 0x100, 27, 1)
    wait(lambda: not user.IsWindowVisible(user.GetDlgItem(hwnd, 380)), "close Settings")
    return {"background": normal, "highlight": highlight}


def verify(exe, capture=None):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root, restored_tab() as (url, ready):
        @contextmanager
        def restored_application():
            ready.clear()
            with application(exe, root) as session:
                wait(ready.is_set, "restored tab finished loading before Settings interaction")
                yield session

        store = Path(root) / "AerisPrototype"
        store.mkdir()
        file = store / "library.sqlite"
        photo = Image.new("RGB", (200, 80), (208, 34, 39))
        ImageDraw.Draw(photo).rectangle((100, 0, 199, 79), fill=(18, 68, 219))
        raw = io.BytesIO()
        photo.save(raw, format="JPEG", quality=97)
        with sqlite3.connect(file) as db:
            db.executescript("""CREATE TABLE wallpaper(id INTEGER PRIMARY KEY,jpeg BLOB NOT NULL);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);""")
            db.execute("INSERT INTO wallpaper VALUES(1,?)", (raw.getvalue(),))
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                (
                    json.dumps(
                        dict(
                            active=0,
                            material=0,
                            glass_clear=2,
                            home_background="Sea",
                            tabs=[dict(url=url)],
                        )
                    ),
                ),
            )

        def pick(proc, hwnd, destination):
            activate(hwnd, "Home background")
            popup = wait(
                lambda: next(iter(windows(proc.pid, "#32768")), None),
                "background picker",
            )
            handle = user.SendMessageW(popup, 0x1E1, 0, 0)
            image = snapshot(popup, client_only=False)

            colours = {}
            checked = None
            positions = {}
            for i in range(user.GetMenuItemCount(handle)):
                text = ctypes.create_unicode_buffer(100)
                user.GetMenuStringW(handle, i, text, len(text), 0x400)
                if not text.value:
                    continue
                positions[text.value] = i
                if user.GetMenuState(handle, i, 0x400) & 8:
                    checked = text.value
                bounds = wintypes.RECT()
                assert user.GetMenuItemRect(0, handle, i, ctypes.byref(bounds))
                px, py, _, _ = win32gui.GetWindowRect(popup)
                assert bounds.right - bounds.left > 65, (
                    "Background labels were clipped to the bitmap width"
                )
                if text.value == "Image":
                    # The owner-drawn menu paints the vector itself, leaving MIIM_BITMAP empty.
                    scale = user.GetDpiForWindow(hwnd) / 96
                    cy = (bounds.top + bounds.bottom) // 2 - py
                    art = image.crop((round(37 * scale), cy - round(9 * scale),
                                      round(56 * scale), cy + round(9 * scale)))
                    ground = art.getpixel((0, 0))
                    pixels = [(x, y) for y in range(art.height) for x in range(art.width)
                              if max(abs(a - b) for a, b in zip(ground, art.getpixel((x, y)))) > 60]
                    assert len(pixels) > 12 * scale * scale, "Missing upload icon"
                    colours[text.value] = True
                else:
                    colours[text.value] = True
            position = positions[destination]
            user.SendMessageW(popup, 0x1E5, position, 0)
            user.PostMessageW(popup, 0x100, 13, 1)
            wait(lambda: not windows(proc.pid, "#32768"), "menu closed")
            if capture and destination == "Image":
                capture.parent.mkdir(parents=True, exist_ok=True)
                image.save(capture)
            return checked, colours

        with restored_application() as (proc, hwnd):
            menu_palettes = {mode: transparency_menu(proc, hwnd, mode) for mode in ("Dark", "Light")}
            selected, choices = pick(proc, hwnd, "Image")
            assert selected == "Sea", selected
            assert set(choices) == {
                "Off",
                "Solid colour",
                "Dusk",
                "Sea",
                "Peach",
                "Mint",
                "Mono",
                "Custom gradient",
                "Image",
            }
            assert all(choices.values())
            assert not windows(proc.pid, "#32770")
        with restored_application() as (proc, hwnd):
            selected, choices = pick(proc, hwnd, "Dusk")
            assert selected == "Image", selected
            activate(hwnd, "Home image")
            menu(proc.pid, hwnd, "Replace image…")
            picker = wait(
                lambda: next(iter(windows(proc.pid, "#32770")), None), "replace picture"
            )
            user.PostMessageW(picker, 0x111, 2, 0)
            wait(lambda: not windows(proc.pid, "#32770"), "cancel replace")
            selected, after = pick(proc, hwnd, "Off")
            assert selected == "Dusk" and after["Image"] == choices["Image"]
        with sqlite3.connect(file) as db:
            db.executemany(
                "INSERT OR REPLACE INTO visual_preferences VALUES(?,?)",
                [("look.system", 0), ("look.manualDark", 1), ("home.intensity", 50)],
            )
        with restored_application() as (proc, hwnd):
            _, dimmed = pick(proc, hwnd, "Off")
            assert dimmed["Image"] == choices["Image"]
        return {
            "executable_sha256": hashlib.sha256(Path(exe).read_bytes()).hexdigest(),
            "menu_samples": choices,
            "transparency_palettes": menu_palettes,
            "inactive_photo_restored_on_startup": True,
            "image_reselected_without_file_dialog": True,
            "chosen_image_survives_restart": True,
            "cancel_replace_keeps_photo_and_selection": True,
        }


if __name__ == "__main__":
    capture = Path(sys.argv[2]) if len(sys.argv) > 2 else None
    print(json.dumps(verify(sys.argv[1], capture), indent=2))
