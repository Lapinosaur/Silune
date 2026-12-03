"""Exercise first-run appearance, skipped setup, motion and persisted choices in a disposable profile."""

import ctypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
from unittest.mock import patch
import winreg

from playwright.sync_api import sync_playwright
from verify_address_line import value
from verify_browser_controls import application, chord
from verify_link_preview import user, wait, windows
from verify_profile_clearing import menu
from verify_windows_setup import endpoint


def windows_dark():
    key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as handle:
            return winreg.QueryValueEx(handle, "AppsUseLightTheme")[0] == 0
    except FileNotFoundError:
        return False


def native_dark(hwnd):
    flag = ctypes.c_int()
    result = ctypes.windll.dwmapi.DwmGetWindowAttribute(
        ctypes.c_void_p(hwnd), 20, ctypes.byref(flag), ctypes.sizeof(flag)
    )
    assert result == 0, hex(result & 0xFFFFFFFF)
    return bool(flag.value)


def appearance(proc, hwnd, choice):
    field = user.GetDlgItem(hwnd, 380)
    chord(hwnd, 0xBC, lambda: user.IsWindowVisible(field))
    user.SendMessageW(field, 0x0C, 0, "Appearance")
    user.PostMessageW(field, 0x100, 13, 1)
    wait(lambda: value(field) == "", "Appearance search result")
    user.PostMessageW(hwnd, 0x100, 13, 1)
    menu(proc.pid, hwnd, choice)
    wait(lambda: not windows(proc.pid,"#32768"), "appearance menu dismissed")
    user.PostMessageW(hwnd,0x100,0x1b,1)
    wait(lambda: not user.IsWindowVisible(field), "settings dismissed")


def run(exe):
    system = windows_dark()
    scheme = "matchMedia('(prefers-color-scheme: dark)').matches"
    behavior = "getComputedStyle(document.documentElement).scrollBehavior"
    with (
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp,
        sync_playwright() as play,
    ):
        dbfile = Path(tmp) / "AerisPrototype/library.sqlite"

        def setting(key):
            with sqlite3.connect(dbfile) as db:
                return db.execute(
                    "SELECT value FROM visual_preferences WHERE key=?", [key]
                ).fetchone()

        def context(port):
            return play.chromium.connect_over_cdp(
                wait(lambda: endpoint(port), "WebView2 debugger"), no_defaults=True
            ).contexts[0]

        def page_with_title(ctx, title):
            for tab in ctx.pages:
                if tab.title() == title:
                    return tab
            return None

        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        args = f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
        with patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=args):
            with application(exe, tmp) as (proc, hwnd):
                assert native_dark(hwnd) == system
                ctx = context(port)
                welcome = wait(
                    lambda: page_with_title(ctx, "Welcome to Silune"),
                    "first-run welcome",
                )
                assert welcome.evaluate(scheme) == system
                welcome.get_by_role("button", name="Skip").press("Enter")
                welcome.wait_for_function("document.title !== 'Welcome to Silune'")
                assert sqlite3.connect(dbfile).execute(
                    "SELECT value FROM desktop_settings WHERE key='welcome_complete'"
                ).fetchone() == (1,)
                assert setting("look.system") == (1,)
                assert native_dark(hwnd) == system
                url = f"http://127.0.0.1:{port}/defaults-test"
                welcome.route(
                    url,
                    lambda route: route.fulfill(
                        content_type="text/html",
                        body="<title>Reading</title><main style='height:400vh'>Reading</main>",
                    ),
                )
                welcome.goto(url)
                welcome.emulate_media(reduced_motion="no-preference")
                welcome.wait_for_function(f"{behavior} === 'smooth'")
                welcome.emulate_media(reduced_motion="reduce")
                welcome.wait_for_function(f"{behavior} === 'auto'")
                welcome.emulate_media(reduced_motion="no-preference")
                welcome.wait_for_function(f"{behavior} === 'smooth'")
                welcome.add_style_tag(content="html { scroll-behavior: auto; }")
                welcome.wait_for_function(f"{behavior} === 'auto'")
                appearance(proc, hwnd, "Light" if system else "Dark")
                wait(
                    lambda: setting("look.system") == (0,),
                    "manual appearance persisted",
                )
                wait(lambda: native_dark(hwnd) != system, "native manual theme")
                assert welcome.evaluate(scheme) != system
                user.SendMessageW(hwnd, 0x1A, 0, "ImmersiveColorSet")
                assert native_dark(hwnd) != system
            with application(exe, tmp) as (proc, hwnd):
                assert native_dark(hwnd) != system
                ctx = context(port)
                wait(
                    lambda: ctx.pages and ctx.pages[0].url != "about:blank",
                    "restored document",
                )
                assert not page_with_title(ctx, "Welcome to Silune")
                assert ctx.pages[0].evaluate(scheme) != system
                appearance(proc, hwnd, "System")
                wait(
                    lambda: setting("look.system") == (1,),
                    "system appearance persisted",
                )
                wait(lambda: native_dark(hwnd) == system, "native system theme")
                assert ctx.pages[0].evaluate(scheme) == system
            with application(exe, tmp) as (_, hwnd):
                assert native_dark(hwnd) == system
        for dark in (False, True):
            with sqlite3.connect(dbfile) as db:
                db.execute(
                    "DELETE FROM visual_preferences WHERE key IN ('look.system','look.manualDark')"
                )
                db.execute(
                    "UPDATE session SET state = json_set(state, '$.dark', json(?)) WHERE id=1",
                    [json.dumps(dark)],
                )
            with application(exe, tmp) as (_, hwnd):
                assert native_dark(hwnd) == dark
                assert setting("look.system") == (0,)
                assert setting("look.manualDark") == (int(dark),)
    return dict(
        legacy_light_and_dark_preserved=True,
        skipped_setup=True,
        system_dark=system,
        native_and_web_first_run=True,
        manual_override_across_restart=True,
        system_restored=True,
        smooth_by_default=True,
        reduced_motion_respected=True,
        site_scroll_override=True,
    )


if __name__ == "__main__":
    print(json.dumps(run(Path(sys.argv[1]).resolve())))
