"""Apply and undo the Arc preset in disposable WebView2 profiles."""

import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright
from verify_browser_privacy import close_window
from verify_link_preview import user, windows
from verify_swipe import run as verify_swipe
from verify_windows_setup import endpoint, wait


def check_welcome(exe, lifetime, video):
    before = {
        "spaces": 0,
        "pins.list": 0,
        "pins.keep": 0,
        "newtab.floating": 0,
        "tabs.close.after": lifetime,
        "tabs.swipeBackCloses": 0,
    }
    unrelated = [
        "spaces.commandNumbers",
        "newtab.arc",
        "tabs.switcherLeavesOutPins",
        "pins.commandNewTab",
        "pins.folderPeek",
        "spaces.buttons",
        "tabs.frontBeside",
        "pins.numberBack",
    ]
    before.update(dict.fromkeys(unrelated, 0))
    with (
        TemporaryDirectory(ignore_cleanup_errors=True) as root,
        sync_playwright() as pw,
    ):
        directory = Path(root) / "AerisPrototype"
        directory.mkdir()
        with sqlite3.connect(directory / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
                CREATE TABLE browser_options(name TEXT PRIMARY KEY, value INTEGER NOT NULL);
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
                INSERT INTO visual_preferences VALUES('tabs.layout',1);
            """)
            db.executemany("INSERT INTO workspace_settings VALUES(?,?)", before.items())
            db.execute("INSERT INTO browser_options VALUES('auto_float',?)", [video])
            db.commit()
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            env = dict(
                os.environ,
                LOCALAPPDATA=root,
                WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1",
            )
            app = subprocess.Popen([exe], env=env)
            try:
                browser = pw.chromium.connect_over_cdp(
                    wait(lambda: endpoint(port), "WebView2")
                )
                ctx = browser.contexts[0]
                page = wait(
                    lambda: next(
                        (p for p in ctx.pages if p.title() == "Welcome to Silune"), None
                    ),
                    "Welcome",
                )
                for heading in ("Bring your bookmarks", "Where should tabs go?"):
                    page.get_by_role("button", name="Continue").press("Enter")
                    page.get_by_role("heading", name=heading).wait_for()
                db.execute(
                    "INSERT INTO entries VALUES('aeris://bookmarks','https://fixture.example/','Fixture')"
                )
                db.commit()
                hwnd = next(iter(windows(app.pid, "AerisPrototypeWindow")))
                user.SendMessageW(hwnd, 0x113, 5, 0)
                page.get_by_role("button", name="Across the top").press("Enter")
                arc = page.locator("#arc")
                arc.click()
                page.wait_for_function(
                    "document.querySelector('#arc').textContent === 'Undo Arc setup'"
                )

                def state():
                    return json.loads(
                        db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]
                    )

                def value(key):
                    return db.execute(
                        "SELECT value FROM workspace_settings WHERE key=?", [key]
                    ).fetchone()[0]

                assert all(value(key) == 0 for key in unrelated)
                assert all(
                    value(key) == ((lifetime or 1) if key == "tabs.close.after" else 1)
                    for key in before
                    if key not in unrelated
                )
                assert db.execute(
                    "SELECT value FROM browser_options WHERE name='auto_float'"
                ).fetchone() == (video or 2,)
                assert not state()["horizontal"] and state()["peek_link"]
                assert "swipe back" in page.locator("#arc-status").inner_text()
                arc.click()
                page.wait_for_function(
                    "document.querySelector('#arc-status').textContent === 'Previous settings restored.'"
                )
                assert all(value(key) == expected for key, expected in before.items())
                assert db.execute(
                    "SELECT value FROM browser_options WHERE name='auto_float'"
                ).fetchone() == (video,)
                assert db.execute(
                    "SELECT value FROM visual_preferences WHERE key='tabs.layout'"
                ).fetchone() == (1,)
                assert state()["horizontal"]
                assert db.execute("SELECT COUNT(*) FROM arc_preset").fetchone() == (0,)
            finally:
                close_window(app)


def verify(exe):
    check_welcome(exe, lifetime=0, video=0)
    check_welcome(exe, lifetime=3, video=1)
    return {
        "welcome_applies_and_undoes_the_preset": True,
        "library_refresh_preserves_welcome_step": True,
        "restores_top_layout_and_underlying_sidebar_mode": True,
        "preserves_longer_tab_lifetime_and_video_preference": True,
        "unrelated_workspace_preferences_untouched": True,
        **verify_swipe(Path(exe), apply_arc=True),
    }


if __name__ == "__main__":
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve())), indent=2))
