"""Exercise orphan blank windows and reusable Start tabs in the Windows app."""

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
from verify_link_preview import user, wait, windows
from verify_windows_setup import endpoint


def verify(executable):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root, sync_playwright() as pw:
        store = Path(root) / "AerisPrototype"
        store.mkdir()
        database = store / "library.sqlite"
        with sqlite3.connect(database) as db:
            db.executescript("""
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('newtab.floating',0);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);
                CREATE TABLE session(id INTEGER PRIMARY KEY, state TEXT NOT NULL);
            """)
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({
                "tabs": [{"url":"about:blank"}], "active":0, "shield":False,
            })])
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        flags = f"--remote-debugging-port={port} --proxy-server=http://127.0.0.1:1"
        with (
            patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=flags),
            application(executable, root) as (process, hwnd),
        ):
            ctx = pw.chromium.connect_over_cdp(wait(lambda: endpoint(port), "debugger")).contexts[0]
            url = "https://article.test/story"
            ctx.route(url, lambda route: route.fulfill(content_type="text/html", body="""
                <title>Article</title><input aria-label="Draft">
                <button onclick="window.open('about:blank','_blank')">Open blank window</button>
            """))
            article = wait(lambda: next(iter(ctx.pages), None) or (ctx.cookies() and None), "web tab")
            article.goto(url)
            article.get_by_role("textbox").fill("unsubmitted draft")
            article.get_by_role("button").click()
            article.wait_for_timeout(400)
            assert len(ctx.pages) == 1

            def edit():
                return next(iter(windows(process.pid, "Edit", hwnd)), None)
            chord(hwnd, ord("T"), edit)
            article.wait_for_timeout(200)
            assert len(ctx.pages) == 1
            field = edit()
            user.SendMessageW(field, 0x0C, 0, "unfinished search")
            def checked_input():
                article.wait_for_timeout(100)
                return edit()
            chord(hwnd, ord("T"), checked_input)
            article.wait_for_timeout(200)
            assert user.SendMessageW(field, 0x0E, 0, 0) == len("unfinished search")
            assert article.get_by_role("textbox").input_value() == "unsubmitted draft"
            user.SendMessageW(field, 0x100, 0x1B, 0)
            wait(lambda: not user.IsWindowVisible(field), "draft cancelled")
            assert len(ctx.pages) == 1
            chord(hwnd, ord("T"), edit)
            destination = "https://article.test/next"
            ctx.route(destination, lambda route: route.fulfill(content_type="text/html", body="<title>Next</title>"))
            field = edit()
            user.SendMessageW(field, 0x0C, 0, destination)
            user.SendMessageW(field, 0x100, 0x0D, 0)
            def committed():
                article.wait_for_timeout(50)
                return len(ctx.pages) == 2 and any(p.url == destination for p in ctx.pages)
            wait(committed, "committed destination")
            assert article.get_by_role("textbox").input_value() == "unsubmitted draft"
        with sqlite3.connect(database) as db:
            saved = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
        assert [t["url"] for t in saved["tabs"]] == [url, destination], saved["tabs"]

        # Older sessions could contain both anonymous Start tabs and blank popup targets.
        start, history, bookmarks = "aeris://start", "aeris://history", "aeris://bookmarks"
        saved.update(tabs=[{"url":start}, {"url":"about:blank"}, {"url":history},
                           {"url":start}, {"url":bookmarks}, {"url":start, "named":True, "title":"Notes"},
                           {"url":start, "group":"Planning"}], active=4, split=[3, 4])
        with sqlite3.connect(database) as db:
            db.execute("UPDATE session SET state=? WHERE id=1", [json.dumps(saved)])
        with (
            patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=flags),
            application(executable, root),
        ):
            ctx = pw.chromium.connect_over_cdp(wait(lambda: endpoint(port), "restored debugger")).contexts[0]
            def split_loaded():
                if len(ctx.pages) < 2:
                    ctx.cookies()
                    return False
                return any(p.title() == "Bookmarks" for p in ctx.pages)
            wait(split_loaded, "restored split")
        with sqlite3.connect(database) as db:
            restored = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
        assert [t["url"] for t in restored["tabs"]] == [history, start, bookmarks, start, start]
        assert restored["active"] == 2 and restored["split"] == [1, 2]
        assert restored["tabs"][3]["title"] == "Notes" and restored["tabs"][4]["group"] == "Planning"


if __name__ == "__main__":
    verify(str(Path(sys.argv[1]).resolve()))
    print("Blank site target discarded; new tab deferred until submit; drafts, saved tab metadata and split preserved.")
