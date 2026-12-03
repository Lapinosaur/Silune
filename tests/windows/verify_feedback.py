"""Exercise both feedback drafts in a temporary profile whose network is blocked."""

import ctypes
import json
import os
from pathlib import Path
import sqlite3
import socket
import sys
import tempfile
from urllib.parse import parse_qs, urlsplit
from urllib.request import urlopen
from unittest.mock import patch
from playwright.sync_api import sync_playwright

from verify_browser_controls import application
from verify_link_preview import user, wait, windows
from verify_profile_clearing import command


def feedback_shortcut(hwnd, observed):
    thread = user.GetWindowThreadProcessId(hwnd, None)
    caller = ctypes.windll.kernel32.GetCurrentThreadId()
    assert user.AttachThreadInput(caller, thread, True)
    before = (ctypes.c_ubyte * 256)()
    assert user.GetKeyboardState(before)
    try:
        keys = (ctypes.c_ubyte * 256).from_buffer_copy(before)
        for key in (0x11, 0xA2, 0x10, 0xA0):
            keys[key] = 0x80
        assert user.SetKeyboardState(keys)
        user.PostMessageW(hwnd, 0x100, ord("F"), 1)
        wait(observed, "Ctrl+Shift+F opens the project draft")
    finally:
        user.SetKeyboardState(before)
        user.AttachThreadInput(caller, thread, False)


def verify(exe):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root = Path(tmp) / "AerisPrototype"
        root.mkdir()
        with sqlite3.connect(root / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('mail_provider',1);
            """)
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                [json.dumps({"active": 0, "tabs": [{"url": "aeris://scroll"}]})],
            )
            db.commit()
            with socket.socket() as endpoint:
                endpoint.bind(("127.0.0.1", 0))
                port = endpoint.getsockname()[1]

            def debug_url():
                try:
                    with urlopen(
                        f"http://127.0.0.1:{port}/json/version", timeout=0.5
                    ) as response:
                        return json.load(response)["webSocketDebuggerUrl"]
                except OSError:
                    return None

            args = f"--proxy-server=127.0.0.1:1 --remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
            with (
                patch.dict(os.environ, {"WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": args}),
                application(exe, tmp) as (proc, hwnd),
                sync_playwright() as pw,
            ):
                wait(lambda: windows(proc.pid, "AerisPageHost", hwnd), "local document")
                browser = pw.chromium.connect_over_cdp(
                    wait(debug_url, "WebView2 inspector")
                )
                context = browser.contexts[0]
                methods = []

                def intercept(route):
                    methods.append(route.request.method)
                    route.fulfill(
                        status=200,
                        content_type="text/html",
                        body="<title>Draft fixture</title>",
                    )

                context.route("https://**/*", intercept)

                def pages():
                    # Pump CDP events so the new tab receives the intercepted page.
                    context.pages[0].wait_for_timeout(40)
                    return [page.url for page in context.pages]

                command(proc.pid, hwnd, "Send feedback")
                issue = wait(
                    lambda: next((u for u in pages() if "/issues/new?" in u), None),
                    "issue draft in a tab",
                )
                location = urlsplit(issue)
                query = parse_qs(location.query)
                assert (
                    location.scheme == "https"
                    and location.netloc == "github.com"
                    and location.path == "/Lapinosaur/Silune/issues/new"
                )
                assert (
                    query["title"] == ["Silune feedback"]
                    and "Windows x64 (build " in query["body"][0]
                )
                feedback_shortcut(hwnd, lambda: pages().count(issue) == 2)
                command(proc.pid, hwnd, "Draft feedback by email")
                mail = wait(
                    lambda: next(
                        (
                            u
                            for u in pages()
                            if u.startswith("https://mail.google.com/")
                        ),
                        None,
                    ),
                    "webmail draft",
                )
                params = parse_qs(urlsplit(mail).query)
                assert (
                    params["su"] == query["title"] and params["body"] == query["body"]
                )
                assert methods and set(methods) == {"GET"}
    return {
        "project_issue_draft_has_version_and_build": True,
        "mail_draft_uses_configured_provider": True,
        "keyboard_shortcut_opens_a_new_unsubmitted_draft": True,
    }


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve())), indent=2))
