"""Verify Ctrl+Z after an entire group is removed through the tab menu."""

import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
from threading import Thread
from http.server import ThreadingHTTPServer
from unittest.mock import patch
from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_link_preview import user, wait
from verify_profile_clearing import menu
from verify_swipe import Fixture
from verify_windows_setup import endpoint


def exercise(executable, origin, *, enable=None, cancel=False):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        path = Path(root) / "AerisPrototype" / "library.sqlite"
        path.parent.mkdir()
        with sqlite3.connect(path) as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
            """)
            state = {
                "active": 0,
                "tabs": [
                    {"url": origin + "/a", "group": "Reading"},
                    {"url": origin + "/b", "group": "Reading"},
                    {"url": origin + "/other"},
                ],
            }
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(state)])
            if enable is not None:
                db.execute(
                    "INSERT INTO workspace_settings VALUES('tabs.undoReopens',?)",
                    [enable],
                )
            db.commit()
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            with (
                patch.dict(
                    os.environ,
                    {
                        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
                    },
                ),
                application(executable, root) as (app, hwnd),
                sync_playwright() as pw,
            ):
                context = pw.chromium.connect_over_cdp(
                    wait(lambda: endpoint(port), "WebView2")
                ).contexts[0]

                def first_page():
                    if context.pages:
                        context.pages[0].wait_for_timeout(60)
                    return next(
                        (p for p in context.pages if p.url == origin + "/a"), None
                    )

                page = wait(first_page, "first group page")
                scale = user.GetDpiForWindow(hwnd) / 96
                user.PostMessageW(
                    hwnd, 0x205, 0, round(72 * scale) | (round(100 * scale) << 16)
                )
                from verify_link_preview import windows
                from verify_menu_tree import submenu
                popup = wait(lambda: next(iter(windows(app.pid,"#32768")),None), "tab menu")
                submenu(app.pid, submenu(app.pid,popup,"Move to"), "Group")
                menu(app.pid, hwnd, "Ungroup all tabs")
                controller = "window[Symbol.for('aeris.lastTabUndo')]"
                if enable is not False:

                    def undo_owner():
                        page.wait_for_timeout(35)
                        return next(
                            (
                                candidate
                                for candidate in context.pages
                                if candidate.url.startswith(origin)
                                and candidate.evaluate(
                                    f"Boolean({controller} && !{controller}.signal.aborted)"
                                )
                            ),
                            None,
                        )

                    page = wait(undo_owner, "active group-undo document")
                    if cancel:
                        page.mouse.click(300, 150)
                    page.keyboard.press("Control+z")
                    page.wait_for_function(f"{controller}.signal.aborted")
                else:
                    page.keyboard.press("Control+z")
                    assert not page.evaluate(
                        f"Boolean({controller} && !{controller}.signal.aborted)"
                    )
            state = json.loads(
                db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]
            )
            assert [tab["url"] for tab in state["tabs"]] == [
                origin + p for p in ("/a", "/b", "/other")
            ]
            expected = (
                ["Reading", "Reading", None]
                if enable is not False and not cancel
                else [None] * 3
            )
            assert [tab.get("group") for tab in state["tabs"]] == expected, state


def run(executable):
    server = ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    Thread(target=server.serve_forever, daemon=True).start()
    try:
        origin = f"http://127.0.0.1:{server.server_port}"
        exercise(executable, origin)
        exercise(executable, origin, cancel=True)
        exercise(executable, origin, enable=False)
    finally:
        server.shutdown()
        server.server_close()
    return {
        "fresh_profile_undo_restores_both_group_members_and_tab_order": True,
        "page_click_releases_undo_to_the_document": True,
        "saved_off_preference_prevents_group_undo": True,
    }


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())), indent=2))
