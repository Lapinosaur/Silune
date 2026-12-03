# /// script
# dependencies = ["comtypes", "pillow", "playwright", "pywin32"]
# ///
"""Measure pointer, keyboard and disabled states on a real Windows app window and native dialog."""

import ctypes
from ctypes import wintypes
import hashlib
import json
from pathlib import Path
import sqlite3
import os
from comtypes.client import CreateObject, GetModule
import sys
import tempfile
from PIL import ImageChops, ImageGrab
import win32gui
from verify_browser_controls import application, chord
from verify_first_run_defaults import appearance
from verify_fullscreen import foreground
from verify_link_preview import user, wait, windows
from verify_internal_tabs import text


def settings_switch(hwnd, db_path, mode):
    field = user.GetDlgItem(hwnd, 380)
    chord(hwnd, 0xBC, lambda: user.IsWindowVisible(field))
    user.SendMessageW(field, 0x0C, 0, "Show Back button")
    user.PostMessageW(field, 0x100, 13, 1)
    wait(lambda: user.GetWindowTextLengthW(field) == 0, "Settings toggle search result")
    accent = (160, 215, 182) if mode == "Dark" else (40, 99, 71)

    def color_count():
        image = ImageGrab.grab(win32gui.GetWindowRect(hwnd), all_screens=True)
        return dict(
            (rgb, n) for n, rgb in image.getcolors(image.width * image.height)
        ).get(accent, 0)

    def stored():
        with sqlite3.connect(db_path) as db:
            row = db.execute(
                "SELECT value FROM visual_preferences WHERE key='show.back'"
            ).fetchone()
            return int(row[0]) if row else 1

    assert stored() == 1
    before = wait(
        lambda: (n if (n := color_count()) > 30 else None),
        "native Settings switch on pixels",
    )
    user.PostMessageW(hwnd, 0x100, 13, 1)
    wait(lambda: stored() == 0, "keyboard disables Show Back button")
    after = wait(
        lambda: ({"count": n} if (n := color_count()) < before - 20 else None),
        "switch track changes off",
    )
    user.PostMessageW(hwnd, 0x100, 13, 1)
    wait(lambda: stored() == 1, "keyboard restores Show Back button")
    user.PostMessageW(hwnd, 0x100, 0x1B, 1)
    wait(lambda: not user.IsWindowVisible(field), "Settings closed")
    return {
        "keyboard_toggles_and_restores": True,
        "on_accent_pixels": before,
        "off_accent_pixels": after["count"],
    }


def probe_checkbox(dialog, check, mode, folder):
    """Exercise the real auto-checkbox, including its accessibility Toggle provider."""
    assert win32gui.GetClassName(check).lower() == "button"

    def value():
        return user.SendMessageW(check, 0xF0, 0, 0)

    def image():
        return ImageGrab.grab(win32gui.GetWindowRect(check), all_screens=True)

    def changed(previous, name):
        return wait(
            lambda: (
                frame
                if ImageChops.difference(previous, frame := image()).getbbox()
                else None
            ),
            name,
        )

    assert value() == 0
    idle = image()
    left, top, right, bottom = win32gui.GetWindowRect(check)
    assert user.SetCursorPos(left + min(55, right - left - 1), (top + bottom) // 2)
    hover = changed(idle, "checkbox label has pointer feedback")
    user.mouse_event(2, 0, 0, 0, 0)
    try:
        pressed = changed(hover, "checkbox pointer press")
    finally:
        user.mouse_event(4, 0, 0, 0, 0)
    wait(lambda: value() == 1, "single click on checkbox label checks it")
    assert user.SetCursorPos(left - 5, top - 5)
    user.SendMessageW(dialog, 0x28, user.GetDlgItem(dialog, 1), 1)
    palette = {"Dark": ("#a0d7b6", "#173625"), "Light": ("#286347", "#ffffff")}
    expected = {c.lower() for c in palette[mode]}

    def selected():
        frame = image()
        colors = {
            "#%02x%02x%02x" % rgb
            for _, rgb in frame.getcolors(frame.width * frame.height)
        }
        return frame if expected <= colors else None

    checked = wait(selected, "checkbox accent and centered checkmark pixels")
    user.SendMessageW(dialog, 0x28, check, 1)
    focus = changed(checked, "checkbox keyboard focus ring")
    user.SendMessageW(check, 0x100, 32, 1)
    user.SendMessageW(check, 0x101, 32, 0xC0000001)
    wait(lambda: value() == 0, "Space unchecks the focused native checkbox")
    user.EnableWindow(check, False)
    disabled = changed(idle, "disabled checkbox colors")
    assert not user.IsWindowEnabled(check)
    user.EnableWindow(check, True)
    api = GetModule(
        os.path.join(os.environ["SystemRoot"], "System32", "UIAutomationCore.dll")
    )
    automation = CreateObject(api.CUIAutomation, interface=api.IUIAutomation)
    element = automation.ElementFromHandle(check)
    data = {"name": element.CurrentName, "control_type": element.CurrentControlType}
    assert data == {
        "name": "Remember my choice",
        "control_type": api.UIA_CheckBoxControlTypeId,
    }, data
    pattern = element.GetCurrentPattern(api.UIA_TogglePatternId).QueryInterface(
        api.IUIAutomationTogglePattern
    )
    assert pattern.CurrentToggleState == api.ToggleState_Off
    pattern.Toggle()
    wait(
        lambda: pattern.CurrentToggleState == api.ToggleState_On,
        "UI Automation turns checkbox on",
    )
    data["toggle_pattern"] = "Off to On"
    assert value() == 1
    if folder:
        from PIL import Image

        frames = [idle, hover, pressed, checked, focus, disabled]
        width = min(idle.width, round(153 * user.GetDpiForWindow(check) / 96))
        strip = Image.new("RGB", (width, idle.height * len(frames)))
        for index, frame in enumerate(frames):
            strip.paste(
                frame.crop((0, 0, width, frame.height)), (0, index * frame.height)
            )
        folder.mkdir(exist_ok=True, parents=True)
        strip.save(folder / f"native-checkbox-{mode.lower()}.png")
    return {
        "checked_fill": palette[mode][0],
        "checkmark": palette[mode][1],
        "label_click_toggles": True,
        "native_space_toggles": True,
        "keyboard_focus_pixels": True,
        "disabled_pixels": True,
        "accessibility": data,
    }


def verify(exe, folder=None):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    cursor = wintypes.POINT()
    user.GetCursorPos(ctypes.byref(cursor))
    original = user.GetForegroundWindow()
    report = {
        "executable_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
        "modes": {},
    }

    def move(hwnd, x, y):
        pt = wintypes.POINT(x, y)
        assert user.ClientToScreen(hwnd, ctypes.byref(pt))
        assert user.SetCursorPos(pt.x, pt.y)

    def button_image(hwnd):
        return ImageGrab.grab(win32gui.GetWindowRect(hwnd), all_screens=True)

    def dominant(hwnd):
        im = button_image(hwnd)
        return "#%02x%02x%02x" % max(im.getcolors(im.width * im.height))[1]

    def digest(im):
        return hashlib.sha256(im.tobytes()).hexdigest()

    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
            data = Path(temp) / "AerisPrototype"
            data.mkdir()
            with sqlite3.connect(data / "library.sqlite") as db:
                db.executescript(
                    "CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL); CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.automatic',0);"
                )
                db.execute(
                    "INSERT INTO session VALUES(1,?)",
                    [
                        json.dumps(
                            {
                                "tabs": [
                                    {"url": "aeris://history"},
                                    {"url": "aeris://bookmarks"},
                                ],
                                "active": 1,
                            }
                        )
                    ],
                )
            db.close()
            with application(exe, temp) as (proc, hwnd):
                for mode in ("Dark", "Light"):
                    appearance(proc, hwnd, mode)
                    wait(lambda: foreground(hwnd), "fixture foreground")
                    scale = user.GetDpiForWindow(hwnd) / 96

                    def xy(x):
                        return round(x * scale)

                    move(hwnd, xy(350), xy(280))
                    origin = wintypes.POINT(0, 0)
                    assert user.ClientToScreen(hwnd, ctypes.byref(origin))
                    rect = (
                        origin.x + xy(56),
                        origin.y + xy(53),
                        origin.x + xy(190),
                        origin.y + xy(77),
                    )
                    normal_image = ImageGrab.grab(rect, all_screens=True)
                    move(hwnd, xy(76), xy(66))

                    def diff():
                        image = ImageGrab.grab(rect, all_screens=True)
                        return (
                            image
                            if ImageChops.difference(normal_image, image).getbbox()
                            else None
                        )

                    hot_image = wait(diff, "real sidebar row hover pixels")

                    def dialog():
                        return next(
                            (
                                h
                                for h in windows(proc.pid, "#32770")
                                if text(h) == "History is open in this workspace"
                            ),
                            None,
                        )

                    dlg = chord(hwnd, ord("Y"), dialog)
                    secondary = user.GetDlgItem(dlg, 104)
                    primary = user.GetDlgItem(dlg, 1)
                    assert (
                        text(primary) == "Switch to tab"
                        and text(secondary) == "New tab"
                    )
                    wait(lambda: foreground(dlg), "dialog foreground")
                    move(dlg, 3, 3)
                    normal = "#272727" if mode == "Dark" else "#fafafa"
                    primary_default = "#a0d7b6" if mode == "Dark" else "#286347"
                    wait(
                        lambda: dominant(secondary) == normal
                        and dominant(primary) == primary_default,
                        "dialog fade finishes with resolved button colors",
                    )
                    idle_image = button_image(secondary)
                    assert normal != primary_default, (mode, normal, primary_default)
                    user.SendMessageW(dlg, 0x28, secondary, 1)  # WM_NEXTDLGCTL
                    wait(
                        lambda: ImageChops.difference(
                            idle_image, button_image(secondary)
                        ).getbbox(),
                        "visible keyboard focus",
                    )
                    user.SendMessageW(dlg, 0x28, primary, 1)
                    wait(
                        lambda: dominant(secondary) == normal,
                        "secondary idle after focus moves",
                    )
                    b = win32gui.GetClientRect(secondary)
                    move(secondary, b[2] // 2, b[3] // 2)
                    hot = wait(
                        lambda: (v if (v := dominant(secondary)) != normal else None),
                        "secondary pointer hover",
                    )
                    user.SendMessageW(secondary, 0xF3, 1, 0)  # BM_SETSTATE
                    down = wait(
                        lambda: (
                            v
                            if (v := dominant(secondary)) not in (normal, hot)
                            else None
                        ),
                        "pressed button pixels",
                    )
                    assert down not in (normal, hot), (mode, normal, hot, down)
                    user.SendMessageW(secondary, 0xF3, 0, 0)
                    wait(lambda: dominant(secondary) == hot, "button release")
                    user.EnableWindow(secondary, False)
                    disabled = wait(
                        lambda: (v if (v := dominant(secondary)) == normal else None),
                        "disabled face",
                    )
                    assert disabled == normal and not user.IsWindowEnabled(secondary)
                    wait(
                        lambda: ImageChops.difference(
                            idle_image, button_image(secondary)
                        ).getbbox(),
                        "disabled text and border",
                    )
                    user.EnableWindow(secondary, True)
                    move(dlg, 3, 3)
                    checkbox = probe_checkbox(
                        dlg, user.GetDlgItem(dlg, 102), mode, folder
                    )
                    assert (
                        text(secondary) == "Always open a new tab"
                        and text(primary) == "Always switch"
                    )
                    if folder:
                        folder.mkdir(exist_ok=True, parents=True)
                        ImageGrab.grab(
                            win32gui.GetWindowRect(dlg), all_screens=True
                        ).save(folder / f"native-actions-{mode.lower()}.png")
                    user.PostMessageW(dlg, 0x111, 2, 0)
                    wait(
                        lambda: not user.IsWindow(dlg), "Cancel closes only the dialog"
                    )
                    settings = settings_switch(hwnd, data / "library.sqlite", mode)
                    report["modes"][mode] = {
                        "sidebar_region_before": digest(normal_image),
                        "sidebar_region_hover": digest(hot_image),
                        "secondary_idle": normal,
                        "checkbox": checkbox,
                        "settings_switch": settings,
                        "secondary_hover": hot,
                        "secondary_pressed": down,
                        "secondary_disabled": disabled,
                        "primary_idle": primary_default,
                        "real_pointer": True,
                        "keyboard_focus_changes_pixels": True,
                        "disabled_ink_changes_pixels": True,
                        "stable_button_ids_and_updated_names": True,
                    }
    finally:
        user.SetCursorPos(cursor.x, cursor.y)
        if user.IsWindow(original):
            user.SetForegroundWindow(original)
    return report


if __name__ == "__main__":
    print(
        json.dumps(
            verify(
                Path(sys.argv[1]).resolve(),
                Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else None,
            ),
            indent=2,
        )
    )
