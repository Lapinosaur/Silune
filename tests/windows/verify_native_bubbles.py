"""Read actual Win32 tooltip colors, DWM borders and Find popover pixels across live appearance changes."""

import ctypes
from ctypes import wintypes
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
from urllib.parse import urlsplit
import sqlite3
import shutil
import sys
import tempfile
import threading
import time

from PIL import Image, ImageGrab
import win32gui

from verify_address_line import rows, value
from verify_browser_controls import application, chord
from verify_engine_suggestions import type_text
from verify_first_run_defaults import appearance, windows_dark
from verify_link_preview import user, wait, windows
from verify_fullscreen import foreground


def tooltip(pid, owner):
    handles = []

    def visit(hwnd, _):
        window_pid = wintypes.DWORD()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(window_pid))
        if (
            window_pid.value == pid
            and win32gui.GetClassName(hwnd) == "tooltips_class32"
            and user.GetWindow(hwnd, 4) == owner
            and user.SendMessageW(hwnd, 1037, 0, 0) == 1
        ):
            handles.append(hwnd)
        return True

    win32gui.EnumWindows(visit, None)
    return handles[0] if handles else None


def color(value):
    return "#{:02x}{:02x}{:02x}".format(
        value & 255, value >> 8 & 255, value >> 16 & 255
    )


def luminance(rgb):
    values = [int(rgb[n : n + 2], 16) / 255 for n in (1, 3, 5)]
    values = [
        v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in values
    ]
    return sum(v * weight for v, weight in zip(values, (0.2126, 0.7152, 0.0722)))


def snapshot(hwnd, client_only=True):
    left, top, right, bottom = win32gui.GetWindowRect(hwnd)
    size = right - left, bottom - top
    handle = win32gui.GetWindowDC(hwnd)
    target = win32gui.CreateCompatibleDC(handle)
    bitmap = win32gui.CreateCompatibleBitmap(handle, *size)
    old = win32gui.SelectObject(target, bitmap)
    try:
        assert user.PrintWindow(hwnd, target, int(client_only)), "PrintWindow"
        pixels = ctypes.create_string_buffer(size[0] * size[1] * 4)
        assert ctypes.windll.gdi32.GetBitmapBits(
            ctypes.c_void_p(int(bitmap)), len(pixels), pixels
        ) == len(pixels)
        return Image.frombytes("RGB", size, pixels.raw, "raw", "BGRX", 0, 1)
    finally:
        win32gui.SelectObject(target, old)
        win32gui.DeleteObject(bitmap)
        win32gui.DeleteDC(target)
        win32gui.ReleaseDC(hwnd, handle)


def run(exe, output=None, pointer=False):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    original_pointer = wintypes.POINT()
    user.GetCursorPos(ctypes.byref(original_pointer))
    active = user.GetForegroundWindow()
    loaded = threading.Event()
    visits = []

    class Page(BaseHTTPRequestHandler):
        def do_GET(self):
            visits.append(self.path)
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(
                b"<!doctype html><title>Reading</title><p>Silune reading sample</p>"
            )
            loaded.set()

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Page)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    light = ("#fafafa", "#181818", "#808080")
    dark = ("#272727", "#f4f4f4", "#888888")

    class Contrast(ctypes.Structure):
        _fields_ = [
            ("size", wintypes.UINT),
            ("flags", wintypes.DWORD),
            ("scheme", wintypes.LPWSTR),
        ]

    contrast = Contrast()
    contrast.size = ctypes.sizeof(contrast)
    assert user.SystemParametersInfoW(0x42, contrast.size, ctypes.byref(contrast), 0)
    system_contrast = bool(contrast.flags & 1)
    if system_contrast:
        text = color(user.GetSysColor(8))
        light = dark = (color(user.GetSysColor(5)), text, text)
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            tested = exe
            if pointer:
                tested = Path(tmp, "Silune.exe")
                shutil.copyfile(exe, tested)
                cache = Path(tmp, ".silune-update")
                cache.mkdir()
                shutil.copyfile(exe, cache / "pending.exe")
            data = Path(tmp, "AerisPrototype")
            data.mkdir()
            with sqlite3.connect(data / "library.sqlite") as db:
                db.execute(
                    "CREATE TABLE entries(kind TEXT,url TEXT,title TEXT,PRIMARY KEY(kind,url))"
                )
                for name in ("one", "two", "three"):
                    db.execute(
                        "INSERT INTO entries VALUES('aeris://bookmarks',?,?)",
                        (
                            f"http://127.0.0.1:{server.server_port}/coast-{name}",
                            "Coast " + name,
                        ),
                    )
                if pointer:
                    db.execute(
                        "CREATE TABLE portable_update_stage(installation TEXT PRIMARY KEY COLLATE NOCASE, tag TEXT NOT NULL, sha256 TEXT NOT NULL)"
                    )
                    db.execute(
                        "INSERT INTO portable_update_stage VALUES(?,?,?)",
                        (
                            str(tested),
                            "v9.0.0",
                            hashlib.sha256(tested.read_bytes()).hexdigest(),
                        ),
                    )
                db.execute(
                    "CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)"
                )
                db.execute("INSERT INTO browser_options VALUES('top_suggestion',1)")
                db.execute(
                    "CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)"
                )
                db.executemany(
                    "INSERT INTO desktop_settings VALUES(?,?)",
                    [("welcome_complete", 1), ("updates.automatic", 0)],
                )
            db.close()
            states = {}
            with application(
                tested, tmp, "--open-full", f"http://127.0.0.1:{server.server_port}/"
            ) as (proc, hwnd):
                assert loaded.wait(15)
                tip = wait(lambda: tooltip(proc.pid, hwnd), "update tooltip HWND")
                for mode, expected in [
                    ("Dark", dark),
                    ("Light", light),
                    ("System", dark if windows_dark() else light),
                ]:
                    appearance(proc, hwnd, mode)
                    assert tip == tooltip(proc.pid, hwnd)

                    def colors():
                        return (
                            color(user.SendMessageW(tip, 1046, 0, 0)),
                            color(user.SendMessageW(tip, 1047, 0, 0)),
                        )

                    wait(
                        lambda: colors() == expected[:2],
                        f"{mode} tooltip colors {colors()}",
                    )
                    border = ctypes.c_uint32()
                    result = ctypes.windll.dwmapi.DwmGetWindowAttribute(
                        wintypes.HWND(tip), 34, ctypes.byref(border), 4
                    )
                    if result == 0:
                        assert color(border.value) == expected[2]
                    bg, fg = colors()
                    ratio = (max(luminance(bg), luminance(fg)) + 0.05) / (
                        min(luminance(bg), luminance(fg)) + 0.05
                    )
                    if not system_contrast:
                        assert ratio >= 4.5
                    tip_capture = None
                    if pointer:
                        wait(
                            lambda: foreground(hwnd),
                            "update button window in foreground",
                        )
                        button = user.GetDlgItem(hwnd, 0x75B)
                        wait(
                            lambda: user.IsWindowVisible(button),
                            "staged local update button",
                        )
                        bx, by, br, bb = win32gui.GetWindowRect(button)
                        assert user.SetCursorPos(bx - 8, by - 8)
                        time.sleep(
                            0.15
                        )  # Deliver mouse leave before re-entering the tool.
                        center = ((bx + br) // 2, (by + bb) // 2)
                        wait(
                            lambda: win32gui.WindowFromPoint(center) == button,
                            "visible, unobstructed update button",
                        )
                        assert user.SetCursorPos(*center)
                        wait(
                            lambda: user.IsWindowVisible(tip),
                            f"{mode} update tooltip under pointer",
                        )

                        def tooltip_pixels():
                            frame = ImageGrab.grab(
                                win32gui.GetWindowRect(tip), all_screens=True
                            ).convert("RGB")
                            colors = {
                                "#%02x%02x%02x" % rgb
                                for _, rgb in frame.getcolors(
                                    frame.width * frame.height
                                )
                            }
                            return frame if bg in colors and fg in colors else None

                        tip_capture = wait(
                            tooltip_pixels,
                            f"{mode} rendered tooltip text and background",
                        )
                        user.SetCursorPos(bx - 8, by - 8)
                    panel = chord(
                        hwnd,
                        ord("F"),
                        lambda: next(
                            iter(windows(proc.pid, "AerisFindPanel", hwnd)), None
                        ),
                    )
                    text = user.GetDlgItem(panel, 1)
                    user.SendMessageW(text, 0x0C, 0, "Silune")

                    def rendered():
                        picture = snapshot(panel)
                        primary = sorted(
                            picture.getcolors(picture.width * picture.height),
                            reverse=True,
                        )[0][1]
                        return picture if "#%02x%02x%02x" % primary == bg else None

                    image = wait(rendered, f"{mode} Find panel pixel")
                    states[mode] = dict(
                        tooltip_background=bg,
                        tooltip_text=fg,
                        dwm_reported_tooltip_border=color(border.value)
                        if result == 0
                        else None,
                        tooltip_contrast=round(ratio, 2),
                        find_panel_majority_color=bg,
                    )
                    if tip_capture:
                        tip_colors = {
                            ("#%02x%02x%02x" % c): n
                            for n, c in tip_capture.getcolors(
                                tip_capture.width * tip_capture.height
                            )
                        }
                        assert bg in tip_colors and fg in tip_colors, tip_colors
                        states[mode]["painted_tooltip_background"] = bg
                        states[mode]["painted_tooltip_text"] = fg
                        if expected[2] in tip_colors:
                            states[mode]["painted_tooltip_border"] = expected[2]
                        if output and mode != "System":
                            filename = f"native-tooltip-{mode.lower()}.png"
                            tip_capture.save(output / filename)
                            states[mode]["tooltip_capture"] = filename
                    if output and mode != "System":
                        filename = f"native-find-{mode.lower()}.png"
                        image.save(output / filename)
                        states[mode]["capture"] = filename
                    close = user.GetDlgItem(panel, 6)
                    assert close, "Close Find button"
                    user.SendMessageW(close, 0xF5, 0, 0)
                    wait(lambda: not user.IsWindow(panel), "Find closed")
                    edit = chord(
                        hwnd,
                        ord("L"),
                        lambda: next(iter(windows(proc.pid, "Edit", hwnd)), None),
                    )
                    box = user.GetDlgItem(hwnd, 445)
                    type_text(edit, "goog")
                    wait(
                        lambda: user.IsWindowVisible(box)
                        and any("Search Google" in label for label in rows(box)),
                        "single Google offer",
                    )
                    one = user.SendMessageW(box, 0x1A1, 0, 0)
                    left, top, right, bottom = win32gui.GetWindowRect(box)
                    assert bottom - top == one
                    states[mode]["site_offer"] = dict(
                        text=rows(box)[0], height=one, empty_rows=0
                    )
                    if output and mode != "System":
                        filename = f"native-site-search-{mode.lower()}.png"
                        snapshot(box).save(output / filename)
                        states[mode]["site_offer"]["capture"] = filename
                    type_text(edit, "coast")

                    try:
                        wait(
                            lambda: user.IsWindowVisible(box) and len(rows(box)) == 3,
                            "three local address matches",
                        )
                    except AssertionError:
                        raise AssertionError(
                            (value(edit), rows(box), user.IsWindowVisible(box))
                        )
                    labels = rows(box)
                    assert all("coast-" in label for label in labels), labels
                    row_height = user.SendMessageW(box, 0x1A1, 0, 0)
                    left, top, right, bottom = win32gui.GetWindowRect(box)
                    assert bottom - top == 3 * row_height
                    desktop, edit_pos = (
                        win32gui.GetWindowRect(hwnd),
                        win32gui.GetWindowRect(edit),
                    )
                    assert left <= edit_pos[0] < edit_pos[2] <= right
                    assert desktop[1] <= top < bottom <= desktop[3]
                    before = user.SendMessageW(box, 0x188, 0, 0)
                    assert before == 0, before
                    # Real keystrokes are queued after any in-flight paint or list refresh.
                    assert user.PostMessageW(edit, 0x100, 0x28, 1)
                    wait(
                        lambda: user.SendMessageW(box, 0x188, 0, 0) == 1,
                        "keyboard moved to middle result",
                    )
                    if pointer:
                        foreground(hwnd)
                        assert user.SetCursorPos(
                            left + 28, top + row_height * 2 + row_height // 2
                        )

                    def painted_list():
                        picture = snapshot(box)
                        normal = picture.getpixel((picture.width - 28, row_height // 2))
                        selected = picture.getpixel(
                            (picture.width - 28, row_height + row_height // 2)
                        )
                        over = picture.getpixel(
                            (picture.width - 28, row_height * 2 + row_height // 2)
                        )
                        if (
                            "#%02x%02x%02x" % normal == bg
                            and normal != selected
                            and (not pointer or (over != normal and over != selected))
                        ):
                            return picture, selected

                    listing, highlight = wait(painted_list, f"{mode} list row colors")
                    assert user.SendMessageW(box, 0x188, 0, 0) == 1
                    edges = [
                        "#%02x%02x%02x" % listing.getpixel(point)
                        for point in [
                            (listing.width // 2, 0),
                            (0, row_height // 2),
                            (listing.width // 2, listing.height - 1),
                        ]
                    ]
                    assert expected[2] in edges, edges
                    states[mode]["address_list"] = dict(
                        border=expected[2],
                        rows=len(labels),
                        row_pixels=row_height,
                        height=bottom - top,
                        background=bg,
                        highlighted="#%02x%02x%02x" % highlight,
                        keyboard_selection=True,
                        pointer_hover_checked=pointer,
                    )
                    if output and mode != "System":
                        filename = f"native-suggestions-{mode.lower()}.png"
                        listing.save(output / filename)
                        states[mode]["address_list"]["capture"] = filename
                    if mode == "Dark":
                        visits.clear()
                        user.PostMessageW(edit, 0x100, 13, 1)
                        wait(
                            lambda: urlsplit(labels[1]).path in visits,
                            "Enter opens selected local URL",
                        )
                        states[mode]["address_list"]["enter_opens_selection"] = True
                    elif mode == "Light":
                        visits.clear()
                        point = (row_height * 2 + row_height // 2) << 16 | 28
                        user.SendMessageW(box, 0x201, 1, point)
                        user.SendMessageW(box, 0x202, 0, point)
                        wait(
                            lambda: urlsplit(labels[2]).path in visits,
                            "click opens third local URL",
                        )
                        states[mode]["address_list"]["click_opens_row"] = True
                    else:
                        user.PostMessageW(edit, 0x100, 27, 1)
                    if pointer:
                        user.SetCursorPos(desktop[0] + 30, desktop[1] + 40)
                    wait(lambda: not user.IsWindowVisible(box), "close suggestions")
            return {
                "executable_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
                "same_tooltip_across_live_changes": True,
                "windows_high_contrast": system_contrast,
                "observed": states,
            }
    finally:
        if pointer:
            user.SetCursorPos(original_pointer.x, original_pointer.y)
            if user.IsWindow(active):
                user.SetForegroundWindow(active)
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    print(
        json.dumps(
            run(
                Path(sys.argv[1]).resolve(),
                Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else None,
                "--pointer" in sys.argv,
            ),
            indent=2,
        )
    )
