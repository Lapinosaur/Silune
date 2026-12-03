"""Exercise shortcut presentation on a shipping WebView2 page and the native Settings rail."""

import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
from unittest.mock import patch
from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_link_preview import user, wait
from verify_first_run_defaults import appearance
from verify_windows_setup import endpoint


class ThreadInfo(ctypes.Structure):
    _fields_ = [
        ("size", wintypes.DWORD),
        ("flags", wintypes.DWORD),
        *(
            (name, wintypes.HWND)
            for name in ("active", "focus", "capture", "menu", "move", "caret")
        ),
        ("rect", wintypes.RECT),
    ]


def focused(hwnd, control):
    value = ThreadInfo()
    value.size = ctypes.sizeof(value)
    return (
        user.GetGUIThreadInfo(
            user.GetWindowThreadProcessId(hwnd, None), ctypes.byref(value)
        )
        and value.focus == control
    )


def verify(exe, screenshot=None):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    checks = {}
    with (
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp,
        socket.socket() as sock,
    ):
        data = Path(temp, "AerisPrototype")
        data.mkdir()
        with sqlite3.connect(data / "library.sqlite") as db:
            db.executescript(
                "CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL); CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.automatic',0);"
            )
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                [json.dumps({"tabs": [{"url": "aeris://bookmarks"}], "active": 0})],
            )
        db.close()
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
        sock.close()
        with (
            patch.dict(
                os.environ,
                WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1",
            ),
            application(exe, temp) as (proc, hwnd),
            sync_playwright() as play,
        ):
            ctx = play.chromium.connect_over_cdp(
                wait(lambda: endpoint(port), "WebView2"), no_defaults=True
            ).contexts[0]

            def current():
                for candidate in ctx.pages:
                    if candidate.title() == "Bookmarks":
                        return candidate

            page = wait(current, "empty Bookmarks page")
            # Profile restoration can replace the initial library document once.
            page.wait_for_load_state("networkidle")
            keys = page.get_by_role("button", name="Ctrl+Shift+B", exact=False)
            keys.wait_for()
            assert keys.locator("kbd").all_text_contents() == ["Ctrl", "Shift", "B"]
            assert keys.locator(".plus").all_text_contents() == ["+", "+"]
            checks["bookmark_chord_has_three_distinct_keys"] = True
            page.keyboard.down("Control")
            page.keyboard.down("Shift")
            assert keys.locator("kbd[data-held]").all_text_contents() == [
                "Ctrl",
                "Shift",
            ]
            page.keyboard.down("b")
            assert keys.locator("kbd[data-held]").all_text_contents() == ["Ctrl", "Shift", "B"]
            page.keyboard.up("b")
            assert keys.locator("kbd[data-held]").all_text_contents() == ["Ctrl", "Shift"]
            page.keyboard.up("Shift")
            page.keyboard.up("Control")
            assert not keys.locator("kbd[data-held]").count()
            checks["keyboard_press_and_release"] = True
            keys.evaluate(
                "node=>{window.activations=0;node.addEventListener('click',()=>window.activations++);}"
            )
            row = page.locator("p").first
            row_before = row.bounding_box()
            pos = keys.bounding_box()
            page.mouse.move(pos["x"] + pos["width"] / 2, pos["y"] + pos["height"] / 2)
            page.mouse.down()
            assert keys.evaluate("node=>node.matches(':active')")
            page.mouse.up()
            assert page.evaluate("window.activations") == 1
            tip = page.get_by_role("tooltip")
            assert tip.is_visible() and "page you want to bookmark" in tip.inner_text()
            assert keys.get_attribute("title") is None
            assert row.bounding_box() == row_before
            assert tip.bounding_box()["y"] >= pos["y"] + pos["height"]
            checks["one_floating_hint_without_text_reflow"] = True
            keys.focus()
            page.keyboard.press("Space")
            assert page.evaluate("window.activations") == 2
            checks["pointer_and_space_activate_once_each"] = True
            page.get_by_role("searchbox").focus()
            assert not tip.is_visible()
            keys.focus()
            chord(
                hwnd,
                ord("K"),
                lambda: page.get_by_role("searchbox").evaluate(
                    "el=>el===document.activeElement"
                ),
            )
            checks["ctrl_k_focuses_bookmarks_search"] = True
            search = page.get_by_role("searchbox")
            assert search.get_attribute("aria-keyshortcuts") == "Control+K"
            assert page.locator(".field-shortcut").is_hidden()
            search.evaluate("el=>el.blur()")
            assert page.locator(".field-shortcut").is_visible()
            for scheme in ("light", "dark"):
                appearance(proc, hwnd, scheme.title())
                keys.wait_for()
                fg, bg = keys.locator("kbd").first.evaluate(
                    "n=>[getComputedStyle(n).color,getComputedStyle(n).backgroundColor]"
                )
                assert fg != bg
                checks[scheme + "_key_colors"] = {"text": fg, "background": bg}
            assert checks["light_key_colors"] != checks["dark_key_colors"], checks
            if screenshot:
                screenshot.parent.mkdir(parents=True, exist_ok=True)
                head = page.locator("h1").bounding_box()
                row = page.locator("p").first.bounding_box()
                x = max(0, min(head["x"], row["x"]) - 20)
                y = max(0, head["y"] - 16)
                view = page.evaluate("({w:innerWidth,h:innerHeight})")
                search = page.get_by_role("searchbox").bounding_box()
                page.mouse.move(0, 0)
                keys.click()
                tip.wait_for()
                page.screenshot(
                    path=str(screenshot),
                    clip={
                        "x": x,
                        "y": y,
                        "width": min(
                            search["x"] + search["width"] - x + 20, view["w"] - x
                        ),
                        "height": min(row["y"] + row["height"] - y + 72, view["h"] - y),
                    },
                )
            page.emulate_media(forced_colors="active")
            assert keys.locator("kbd").first.evaluate(
                "e=>getComputedStyle(e).color!==getComputedStyle(e).backgroundColor"
            )
            checks["forced_colors_contrast"] = True
            field = user.GetDlgItem(hwnd, 380)
            chord(hwnd, 0xBC, lambda: user.IsWindowVisible(field))
            chord(hwnd, ord("K"), lambda: focused(hwnd, field))
            checks["ctrl_k_focuses_settings_search"] = True

            def margin(edit):
                return (user.SendMessageW(edit, 0xD4, 0, 0) >> 16) & 0xFFFF

            assert margin(field) == 0
            # The first Escape dismisses the suggestions opened by Ctrl+K.
            user.PostMessageW(field, 0x100, 0x1B, 1)
            user.PostMessageW(field, 0x100, 0x1B, 1)
            wait(
                lambda: not focused(hwnd, field) and margin(field) >= 30,
                "idle shortcut restored",
            )
            user.SendMessageW(field, 0x201, 1, 5 | (6 << 16))
            user.SendMessageW(field, 0x202, 0, 5 | (6 << 16))
            wait(
                lambda: focused(hwnd, field) and margin(field) == 0,
                "click hides focus shortcut",
            )
            user.SendMessageW(field, 0x0C, 0, "grain")
            assert margin(field) == 0
            user.SendMessageW(field, 0x0C, 0, "")
            checks["settings_shortcut_reclaims_space_on_focus_and_restores_on_blur"] = (
                True
            )
            user.PostMessageW(hwnd, 0x100, 0x1B, 1)
            wait(lambda: not user.IsWindowVisible(field), "Settings dismissed")
            for shortcut, title in (("Y", "History"), ("J", "Downloads")):

                def library_page():
                    page.wait_for_timeout(40)
                    return next((p for p in ctx.pages if p.title() == title), None)

                surface = chord(hwnd, ord(shortcut), library_page)
                box = surface.get_by_role("searchbox")
                box.wait_for()
                chord(
                    hwnd,
                    ord("K"),
                    lambda: box.evaluate("el => el === document.activeElement"),
                )
                hint = surface.locator(".field-shortcut")
                assert box.get_attribute("aria-keyshortcuts") == "Control+K"
                assert hint.is_hidden()
                box.fill("abc")
                assert hint.is_hidden()
                box.evaluate("el=>el.blur()")
                assert hint.is_visible()
                assert hint.locator("kbd").all_text_contents() == ["Ctrl", "K"]
                box.click()
                assert hint.is_hidden()
                checks[f"ctrl_k_focuses_{title.lower()}_search"] = True

            def address():
                info = ThreadInfo()
                info.size = ctypes.sizeof(info)
                user.GetGUIThreadInfo(
                    user.GetWindowThreadProcessId(hwnd, None), ctypes.byref(info)
                )
                return (
                    info.focus
                    if info.focus
                    and info.focus != field
                    and user.GetParent(info.focus) == hwnd
                    else None
                )

            edit = chord(hwnd, ord("L"), address)
            user.SendMessageW(edit, 0x0C, 0, "")
            assert margin(edit) == 0
            user.SendMessageW(edit, 0x0C, 0, "   ")
            assert margin(edit) == 0
            user.SendMessageW(edit, 0x0C, 0, "example.org")
            wait(lambda: margin(edit) > 10, "Enter badge for an actionable address")
            user.SendMessageW(edit, 0x0C, 0, "")
            assert margin(edit) == 0
            checks["enter_only_with_address_input"] = True
    return {
        "executable_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
        "checks": checks,
    }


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
