"""Exercise all three native colour settings without changing the user's profile."""

import argparse
import ctypes
import json
from pathlib import Path
import sqlite3
import tempfile
import time
import win32gui
from PIL import Image
from threading import Event

from verify_address_line import value
from verify_browser_controls import application
from verify_internal_tabs import text
from verify_link_preview import user, wait, windows


def picture(hwnd, accept):
    if native_print:
        from verify_native_bubbles import snapshot

        def capture_controls():
            image = snapshot(hwnd)
            if accept(image):
                return image
            left, top, _, _ = win32gui.GetWindowRect(hwnd)
            children = []
            child = win32gui.GetWindow(hwnd, 5)
            while child:
                if user.IsWindowVisible(child):
                    children.append(child)
                child = win32gui.GetWindow(child, 2)
            for child in reversed(children):
                x, y, r, b = win32gui.GetWindowRect(child)
                if r > x and b > y:
                    try:
                        part = snapshot(child)
                    except AssertionError:
                        continue
                    image.paste(part, (x - left, y - top))
            return image if accept(image) else None

        return wait(capture_controls, "native paint of colour editor")
    from windows_capture import WindowsCapture

    capture = WindowsCapture(window_hwnd=hwnd, cursor_capture=False, draw_border=False)
    ready = Event()
    frames = []

    @capture.event
    def on_frame_arrived(frame, _control):
        image = Image.fromarray(frame.frame_buffer[:, :, :3][:, :, ::-1].copy())
        if not ready.is_set() and accept(image):
            frames.append(image)
            ready.set()

    @capture.event
    def on_closed():
        pass

    control = capture.start_free_threaded()
    try:
        for _ in range(16):
            if ready.wait(0.25):
                return frames[0]
            user.InvalidateRect(hwnd, None, False)
        raise AssertionError("The expected colours were not painted")
    finally:
        control.stop()
        control.wait()


def verify_gauges(dlg, dark, output):
    controls = lambda id: user.GetDlgItem(dlg, id)
    left, top, _, _ = win32gui.GetWindowRect(dlg)
    coordinates = []
    inks = [(232, 103, 101), (75, 169, 121), (98, 155, 215)]
    for id in (560, 561, 562):
        x, y, r, b = win32gui.GetWindowRect(controls(id))
        coordinates.append((x - left + 4, r - left - 4, b - top - 3))

    def expected(image, values):
        for (x, r, y), ink, value in zip(coordinates, inks, values):
            if y >= image.height or r > image.width:
                return False
            count = sum(image.getpixel((i, y)) == ink for i in range(x, r))
            if abs(count - (r - x) * value / 255) > 2:
                return False
        return True

    for channel in (0, 128, 255, 188):
        user.SendMessageW(controls(517), 0x0C, 0, str(channel))
        image = picture(dlg, lambda im: expected(im, (channel, 188, 188)))
    image.save(output / ("neutral-dark.png" if dark else "neutral-light.png"))


def verify_layout(dlg, dark, output):
    ctrl = lambda id: user.GetDlgItem(dlg, id)
    theme = "dark" if dark else "light"
    initial = user.GetDpiForWindow(dlg)
    _, _, base_width, base_height = win32gui.GetClientRect(dlg)
    for dpi in (96, 120, 144, 192, initial):
        from ctypes import wintypes

        suggested = wintypes.RECT(*win32gui.GetWindowRect(dlg))
        user.SendMessageW(dlg, 0x02E0, (dpi << 16) | dpi, ctypes.byref(suggested))
        _, _, width, height = win32gui.GetClientRect(dlg)
        assert round(250 * dpi / 96) <= width <= round(304 * dpi / 96), (
            dpi,
            width,
            height,
        )
        assert height <= round(base_height * dpi / initial) + 1, (dpi, height)
        rect = lambda id: win32gui.GetWindowRect(ctrl(id))
        for edit, frame in (
            (513, 514),
            (517, 560),
            (518, 561),
            (519, 562),
            (601, 631),
            (602, 632),
            (603, 633),
            (611, 641),
            (612, 642),
            (613, 643),
        ):
            _, t, _, b = rect(edit)
            _, top, _, bottom = rect(frame)
            reserve = 0 if edit == 513 else round((4 if edit < 520 else 8) * dpi / 96)
            assert abs((t - top) - (bottom - reserve - b)) <= 1, (
                "text center",
                dpi,
                edit,
                t,
                b,
                top,
                bottom,
            )
        for ids in [
            (565, 510),
            (560, 561, 562),
            (631, 632, 633),
            (641, 642, 643),
            (580, 581, 582, 583),
        ]:
            assert len({rect(id)[1:4:2] for id in ids}) == 1, (dpi, ids)
        # Check the controls' real Windows fonts against the available bounds.
        title, button, close = rect(501), rect(590), rect(2)
        assert title[2] <= button[0] and button[2] <= close[0]
        assert (
            button[2] - button[0] == close[2] - close[0]
            and button[1:4:2] == close[1:4:2]
        )
        assert text(ctrl(590)) == "Palette"
        tip = user.GetPropW(dlg, "Silune.ButtonTooltips")
        assert tip and user.SendMessageW(tip, 0x40D, 0, 0) >= 2, (
            "Palette and Close tooltips"
        )
        for id in (501, 504, 505):
            hwnd = ctrl(id)
            dc = win32gui.GetDC(hwnd)
            font = user.SendMessageW(hwnd, 0x31, 0, 0)
            previous = win32gui.SelectObject(dc, font)
            try:
                size = wintypes.SIZE()
                copy = text(hwnd)
                assert ctypes.windll.gdi32.GetTextExtentPoint32W(
                    ctypes.c_void_p(dc), copy, len(copy), ctypes.byref(size)
                )
                x, y, r, b = rect(id)
                assert size.cx <= r - x and size.cy <= b - y, (
                    "label clipped",
                    dpi,
                    id,
                    copy,
                    size.cx,
                    size.cy,
                    (r - x, b - y),
                )
            finally:
                win32gui.SelectObject(dc, previous)
                win32gui.ReleaseDC(hwnd, dc)
        before, after = rect(565), rect(510)
        assert abs((before[2] - before[0]) - (after[2] - after[0])) <= 1
        assert (
            before[2] == after[0]
            and before[0] == rect(511)[0]
            and after[2] == rect(512)[2]
        )
        assert 18 * dpi / 96 - 1 <= before[3] - before[1] <= 24 * dpi / 96 + 1
        for caption, swatch in ((504, 565), (505, 510)):
            assert (
                rect(caption)[0::2] == rect(swatch)[0::2]
                and rect(caption)[3] <= rect(swatch)[1]
            )
        plane = rect(511)
        assert abs((plane[2] - plane[0]) - (plane[3] - plane[1])) <= 1, ("square", dpi)
        assert rect(516)[1:4:2] == rect(1)[1:4:2]
        assert not user.IsWindowVisible(ctrl(515)), "valid colour after resize"
        assert not user.IsWindowVisible(ctrl(520))
        assert (
            rect(511)[0] == rect(587)[0] == rect(580)[0] == rect(560)[0] == rect(514)[0]
        )
        assert (
            rect(512)[2] == rect(586)[2] == rect(583)[2] == rect(562)[2] == rect(514)[2]
        )
        assert abs((plane[2] - plane[0]) * 96 / dpi - 248) <= 30, (dpi, plane)
        left, top, right, bottom = win32gui.GetWindowRect(dlg)
        import win32api

        work = win32api.GetMonitorInfo(win32api.MonitorFromWindow(dlg))["Work"]
        assert (
            left >= work[0]
            and top >= work[1]
            and right <= work[2]
            and bottom <= work[3]
        ), ("work area", dpi, (left, top, right, bottom), work)
        if output:

            def midpoint(id):
                x, y, r, b = rect(id)
                return ((x + r) // 2 - left, (y + b) // 2 - top)

            old_pixel, new_pixel = midpoint(565), midpoint(510)
            frame = picture(
                dlg,
                lambda im: im.size == (right - left, bottom - top)
                and im.getpixel((im.width // 2, 6))
                == ((39, 39, 39) if dark else (250, 250, 250))
                and im.getpixel(old_pixel) != im.getpixel(new_pixel),
            )
            join = rect(510)[0] - left
            mid = (rect(510)[1] + rect(510)[3]) // 2 - top
            for direction in (-1, 1):
                sample = frame.getpixel((join + direction * round(3 * dpi / 96), mid))
                interior = frame.getpixel((join + direction * round(9 * dpi / 96), mid))
                assert max(abs(a - b) for a, b in zip(sample, interior)) < 12, (
                    "joined samples",
                    dpi,
                    sample,
                    interior,
                )
            for edit in (517, 518, 519):
                x, y, r, b = rect(edit)
                ink = (
                    frame.crop((x - left, y - top, r - left, b - top))
                    .convert("L")
                    .point(
                        lambda pixel: 255
                        if (pixel > 150 if dark else pixel < 110)
                        else 0
                    )
                    .getbbox()
                )
                assert ink is not None
                dx = abs(ink[0] + ink[2] - (r - x))
                dy = abs(ink[1] + ink[3] - (b - y))
                assert dx <= 4 * dpi / 96 and dy <= 5 * dpi / 96, (
                    "painted text center",
                    dpi,
                    edit,
                    dx,
                    dy,
                )
            destination = output / f"colour-{theme}-{round(dpi * 100 / 96)}.png"
            frame.save(destination)
            if dpi == 96:
                frame.save(output / f"colour-{theme}.png")


def run(exe, output):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    rows = []
    for dark in (True, False):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
            profile = Path(root, "AerisPrototype")
            profile.mkdir()
            path = profile / "library.sqlite"
            with sqlite3.connect(path) as db:
                db.executescript("""
                    CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);
                    CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO visual_preferences VALUES('look.system',0);
                    CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                """)
                db.execute(
                    "INSERT INTO visual_preferences VALUES('look.manualDark',?)",
                    (int(dark),),
                )
                db.execute(
                    "INSERT INTO session VALUES(1,?)",
                    (
                        json.dumps(
                            {
                                "active": 0,
                                "dark": dark,
                                "tabs": [{"url": "aeris://history"}],
                            }
                        ),
                    ),
                )

            def stored(key):
                with sqlite3.connect(path) as db:
                    row = db.execute(
                        "SELECT value FROM visual_preferences WHERE key=?", (key,)
                    ).fetchone()
                    return row[0] if row else None

            with application(exe, root) as (proc, hwnd):

                def open_picker(label):
                    search = wait(lambda: user.GetDlgItem(hwnd, 380), "Settings search")
                    if not user.IsWindowVisible(search):
                        _, _, _, height = win32gui.GetClientRect(hwnd)
                        scale = user.GetDpiForWindow(hwnd) / 96
                        point = ((height - round(22 * scale)) << 16) | round(22 * scale)
                        for msg in (0x201, 0x202):
                            user.SendMessageW(hwnd, msg, int(msg == 0x201), point)
                        wait(lambda: user.IsWindowVisible(search), "Settings opened")
                    wait(lambda: user.IsWindowEnabled(hwnd), "Settings is ready")
                    for msg in (0x201, 0x202):
                        user.SendMessageW(search, msg, int(msg == 0x201), (7 << 16) | 9)
                    user.SendMessageW(search, 0x0C, 0, label)
                    last_key = 0.0

                    def select_setting():
                        nonlocal last_key
                        if value(search) == "":
                            return True
                        now = time.monotonic()
                        if now - last_key > 0.5:
                            last_key = now
                            user.PostMessageW(search, 0x100, 13, 1)
                        return False

                    wait(select_setting, "setting found: " + label)
                    user.PostMessageW(hwnd, 0x100, 13, 1)
                    return wait(
                        lambda: next(
                            (
                                h
                                for h in windows(proc.pid, "#32770")
                                if text(h) == label and user.GetDlgItem(h, 513)
                            ),
                            None,
                        ),
                        label,
                    )

                for label, key in [
                    ("Use one background colour", "home.solid"),
                    ("First colour in the blend", "home.gradient.from"),
                    ("Second colour in the blend", "home.gradient.to"),
                ]:
                    before = stored(key)
                    previous_recent = stored("home.recent.0")
                    dlg = open_picker(label)
                    ctrl = lambda id: user.GetDlgItem(dlg, id)
                    initial = value(ctrl(513))
                    assert initial.startswith("#") and len(initial) == 7
                    user.SendMessageW(ctrl(513), 0x0C, 0, "#g00")
                    assert not user.IsWindowEnabled(ctrl(1)) and user.IsWindowVisible(
                        ctrl(515)
                    )
                    user.SendMessageW(ctrl(513), 0x0C, 0, "#abc")
                    assert user.IsWindowEnabled(ctrl(1)) and not user.IsWindowVisible(
                        ctrl(515)
                    )
                    assert [value(ctrl(i)) for i in (517, 518, 519)] == [
                        "170",
                        "187",
                        "204",
                    ]
                    user.SendMessageW(ctrl(517), 0x0C, 0, "256")
                    assert not user.IsWindowEnabled(ctrl(1)) and user.IsWindowVisible(
                        ctrl(515)
                    )
                    user.SendMessageW(ctrl(517), 0x0C, 0, "33")
                    assert (
                        user.IsWindowEnabled(ctrl(1)) and value(ctrl(513)) == "#21BBCC"
                    )
                    user.SendMessageW(ctrl(513), 0x0C, 0, "#8E86B8")

                    def toggle(index):
                        user.SendMessageW(ctrl(580 + index), 0xF5, 0, 0)

                    def visible(id):
                        return user.IsWindowVisible(ctrl(id)) != 0

                    assert (
                        visible(513)
                        and visible(517)
                        and not visible(601)
                        and not visible(611)
                    )
                    toggle(2)
                    toggle(3)
                    assert (
                        all(visible(i) for i in (513, 517, 601, 611))
                        and value(ctrl(513)) == "#8E86B8"
                    )
                    if label == "Use one background colour":
                        from verify_channel_sliders import verify_channel_sliders

                        verify_channel_sliders(dlg)
                    for index in (0, 1, 2, 3):
                        toggle(index)
                    assert visible(611) and not any(visible(i) for i in (513, 517, 601))
                    for index in (0, 1, 2):
                        toggle(index)
                    for id, channel in [(601, "361"), (602, "101"), (603, "101")]:
                        original = value(ctrl(id))
                        user.SendMessageW(ctrl(id), 0x0C, 0, channel)
                        assert not user.IsWindowEnabled(ctrl(1))
                        user.SendMessageW(ctrl(id), 0x0C, 0, original)
                        assert user.IsWindowEnabled(ctrl(1))
                    for id, channel in [(601, "120"), (602, "100"), (603, "50")]:
                        user.SendMessageW(ctrl(id), 0x0C, 0, channel)
                    assert value(ctrl(513)) == "#00FF00"
                    user.SendMessageW(ctrl(513), 0x0C, 0, "#BCBCBC")
                    assert [value(ctrl(i)) for i in (517, 518, 519)] == ["188"] * 3
                    assert value(ctrl(602)) == value(ctrl(612)) == "0"
                    assert value(ctrl(603)) == value(ctrl(613)) == "73.7"
                    if output and label == "First colour in the blend":
                        verify_gauges(dlg, dark, output)
                    user.SendMessageW(ctrl(603), 0x0C, 0, "73.")
                    assert user.IsWindowEnabled(ctrl(1)) and value(ctrl(603)) == "73."
                    user.SendMessageW(ctrl(603), 0x0C, 0, "73.7")
                    assert value(ctrl(513)) == "#BCBCBC"
                    red_frame = ctrl(560)
                    _, _, fw, fh = win32gui.GetClientRect(red_frame)
                    for x, expected in [(4, 0), (fw // 2, 128), (fw - 5, 255)]:
                        point = ((fh - 3) << 16) | x
                        for msg in (0x201, 0x202):
                            user.SendMessageW(red_frame, msg, int(msg == 0x201), point)
                        assert abs(int(value(ctrl(517))) - expected) <= 2
                    user.SendMessageW(ctrl(517), 0x100, 0x28, 0)
                    assert value(ctrl(517)) == "254"
                    if previous_recent is not None:
                        user.SendMessageW(ctrl(590), 0xF5, 0, 0)
                        assert (
                            visible(550)
                            and not visible(511)
                            and user.SendMessageW(ctrl(590), 0xF0, 0, 0) == 1
                        )
                        if output and label == "First colour in the blend":
                            origin_x, origin_y, _, _ = win32gui.GetWindowRect(dlg)
                            x, y, r, b = win32gui.GetWindowRect(ctrl(523))
                            center = ((x + r) // 2 - origin_x, (y + b) // 2 - origin_y)
                            frame = picture(
                                dlg,
                                lambda image: image.getpixel(center) == (161, 163, 168),
                            )
                            frame.save(
                                output
                                / ("palette-dark.png" if dark else "palette-light.png")
                            )
                        user.SendMessageW(ctrl(550), 0xF5, 0, 0)
                        assert (
                            not visible(550)
                            and visible(511)
                            and user.SendMessageW(ctrl(590), 0xF0, 0, 0) == 0
                        )
                        assert value(ctrl(513)) == "#21A365"
                    spectrum = ctrl(511)
                    _, _, width, height = win32gui.GetClientRect(spectrum)
                    for msg in (0x201, 0x202):
                        user.SendMessageW(
                            spectrum, msg, 0, (height - 1) << 16 | width // 2
                        )
                    channels = [value(ctrl(i)) for i in (517, 518, 519)]
                    assert len(set(channels)) == 1, "bottom of spectrum is neutral"
                    field = ctrl(512)
                    _, _, width, height = win32gui.GetClientRect(field)
                    user.SendMessageW(field, 0x201, 1, (height // 2 << 16) | width // 2)
                    user.SendMessageW(
                        field, 0x200, 1, ((height - 1) << 16) | (width - 1)
                    )
                    user.SendMessageW(
                        field, 0x202, 0, ((height - 1) << 16) | (width - 1)
                    )
                    assert value(ctrl(513)) == "#000000", (
                        "drag reaches black at the edge"
                    )
                    user.SendMessageW(ctrl(590), 0xF5, 0, 0)
                    assert visible(527)
                    user.SendMessageW(ctrl(527), 0xF5, 0, 0)
                    assert visible(511) and not visible(527)
                    assert value(ctrl(513)) == "#E9B8A0", value(ctrl(513))
                    user.SendMessageW(ctrl(512), 0x100, 0x27, 1)
                    assert value(ctrl(513)) != "#E9B8A0"
                    for id, channel in [(517, "33"), (518, "163"), (519, "101")]:
                        user.SendMessageW(ctrl(id), 0x0C, 0, channel)
                    assert value(ctrl(513)) == "#21A365" and stored(key) == before
                    if label == "First colour in the blend":
                        verify_layout(dlg, dark, output)
                    if output and label == "Use one background colour":
                        l, t, _, _ = win32gui.GetWindowRect(dlg)
                        x, y, r, b = win32gui.GetWindowRect(ctrl(510))
                        center = ((x + r) // 2 - l, (y + b) // 2 - t)
                        x, y, r, b = win32gui.GetWindowRect(ctrl(565))
                        old_center = ((x + r) // 2 - l, (y + b) // 2 - t)
                        original_rgb = tuple(bytes.fromhex(initial[1:]))
                        picture(
                            dlg,
                            lambda im: im.getpixel(center) == (33, 163, 101)
                            and im.getpixel(old_center) == original_rgb,
                        )
                    if label == "Second colour in the blend":
                        user.PostMessageW(ctrl(516), 0xF5, 0, 0)
                    else:
                        user.PostMessageW(ctrl(513), 0x100, 0x1B, 1)
                    wait(lambda: not user.IsWindow(dlg), "Discard colour changes")
                    assert (
                        stored(key) == before
                        and stored("home.recent.0") == previous_recent
                    )
                    dlg = open_picker(label)
                    assert value(ctrl(513)) == initial
                    user.SendMessageW(ctrl(513), 0x0C, 0, "#21A365")
                    user.PostMessageW(ctrl(513), 0x100, 0x0D, 1)
                    wait(lambda: not user.IsWindow(dlg), "Enter applies")
                    wait(lambda: stored(key) == 0x21A365, "saved colour")
                    assert (
                        stored("home.recent.0") == 0x21A365
                        and stored("home.recent.1") is None
                    )
                    rows.append((label, "dark" if dark else "light"))
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--native-print", action="store_true")
    args = parser.parse_args()
    native_print = args.native_print
    if args.output:
        args.output.mkdir(exist_ok=True, parents=True)
    previous = user.GetForegroundWindow()
    try:
        print(json.dumps(run(args.exe.resolve(), args.output)))
    finally:
        if previous and user.IsWindow(previous):
            from verify_fullscreen import foreground

            foreground(previous)
