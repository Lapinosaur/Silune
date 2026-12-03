"""Verify hover menus, default click, assistant switching, and scoped closing."""
import ctypes
import json
import os
import socket
from pathlib import Path
import sqlite3
import sys
import tempfile
import win32gui
from unittest.mock import patch
from playwright.sync_api import sync_playwright
from verify_pip_controls import endpoint
from verify_browser_controls import application, user
from verify_link_preview import wait, windows

def verify(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        profile = Path(temp) / "AerisPrototype"
        profile.mkdir()
        with sqlite3.connect(profile / "library.sqlite") as db:
            db.executescript("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO desktop_settings VALUES('welcome_complete',1),('panel.assistant',0); CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);")
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"tabs":[{"url":"aeris://history"}]})])
        db.close()
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        flags = f'--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 --host-resolver-rules="MAP chatgpt.com ~NOTFOUND, MAP claude.ai ~NOTFOUND"'
        with patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=flags, SILUNE_DEV_WATCH="1"), application(str(exe), temp) as (proc, main), sync_playwright() as pw:
            ctx = pw.chromium.connect_over_cdp(wait(lambda: endpoint(port), "fixture debugger")).contexts[0]
            fixture = '<textarea></textarea><button aria-label="Send">Send</button>'
            for site in ("chatgpt.com", "claude.ai"):
                ctx.route(f"https://{site}/**", lambda route: route.fulfill(content_type="text/html", body=fixture))
            def assistant(host):
                ctx.pages[0].wait_for_timeout(40)
                return next((p for p in ctx.pages if p.url.startswith("https://" + host + "/")), None)
            scale = user.GetDpiForWindow(main) / 96
            y = win32gui.GetClientRect(main)[3] - round(24 * scale)
            def menu(x):
                point = (y << 16) | round(x * scale)
                user.SendMessageW(main, 0x200, 0, point)
                user.SendMessageW(main, 0x2a1, 0, point)
                for popup in windows(proc.pid, "Static"):
                    items = {win32gui.GetWindowText(b): b for b in windows(proc.pid, "Button", popup)}
                    if any(key.startswith("Change default") for key in items):
                        return popup, items, point
                return None
            def locate():
                ctx.pages[0].wait_for_timeout(30)
                for x in range(15, 241, 8):
                    row = menu(x)
                    if row:
                        return row
                return None
            def choose(row, name):
                popup, items, _ = row
                user.SendMessageW(items[name], 0xf5, 0, 0)
                wait(lambda: not user.IsWindow(popup), "menu action dispatched")
            def settings_width():
                for x in range(12, 45, 4):
                    menu(x)
                    for popup in windows(proc.pid, "Static"):
                        labels = {win32gui.GetWindowText(b) for b in windows(proc.pid, "Button", popup)}
                        if {"Privacy", "Tabs", "Appearance", "Browser defaults"} <= labels:
                            left, _, right, _ = win32gui.GetWindowRect(popup)
                            return (right - left) / scale
                return None
            narrow = wait(settings_width, "Settings quick actions")
            assert 50 < narrow < 180, narrow
            row = wait(locate, "assistant menu")
            left, _, right, _ = win32gui.GetWindowRect(row[0])
            assert narrow < (right - left) / scale <= 361
            assert any("ChatGPT" in key and "Default" in key for key in row[1])
            for msg in (0x201, 0x202):
                user.SendMessageW(main, msg, int(msg == 0x201), row[2])
            row = wait(lambda: (r if (r := locate()) and "Close ChatGPT" in r[1] else None), "default assistant opened")
            gpt = wait(lambda: assistant("chatgpt.com"), "default assistant page")
            gpt.locator("textarea").fill("draft kept across panel switches")
            choose(wait(locate, "reopen assistant menu"), "Claude")
            row = wait(lambda: (r if (r := locate()) and "Close Claude" in r[1] and "Close ChatGPT" in r[1] else None), "two open assistants")
            claude = wait(lambda: assistant("claude.ai"), "second assistant page")
            claude.locator("button").wait_for()
            # The local launcher must defer a restart while a hidden assistant has unsent work.
            assert user.SendMessageW(main, 0x8496, 0, 0) == 0
            assert gpt.locator("textarea").input_value() == "draft kept across panel switches"
            popup, items, _ = wait(locate, "assistant actions")
            assert win32gui.GetParent(items["Close Claude"]) == items["Claude"]
            assert win32gui.GetParent(items["Claude"]) == popup
            assert not windows(proc.pid, "Static", popup), "provider artwork is drawn inside each row"
            choose((popup, items, None), "Close Claude")
            wait(lambda: (r if (r := locate()) and "Close Claude" not in r[1] and "Close ChatGPT" in r[1] else None), "only ChatGPT stays open")
            gpt.locator("textarea").fill("")
            wait(lambda: user.SendMessageW(main, 0x8496, 0, 0), "quiescent assistants permit a reload")
        print("Verified hover, primary click, two open assistants and individual close.")
if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve())
