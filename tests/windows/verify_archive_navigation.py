"""Follow the recover command, History footer, and automatic-close setting in an isolated Space."""
import ctypes
from ctypes import wintypes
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


def window_text(hwnd):
    buf = ctypes.create_unicode_buffer(256)
    user.GetWindowTextW(hwnd, buf, len(buf))
    return buf.value


def history_footer(pid, hwnd):
    scale = user.GetDpiForWindow(hwnd) / 96
    bounds = wintypes.RECT()
    assert user.GetClientRect(hwnd, ctypes.byref(bounds))
    y = bounds.bottom - round(24 * scale)

    def locate():
        for x in range(12, 261, 8):
            point = (y << 16) | round(x * scale)
            user.SendMessageW(hwnd, 0x200, 0, point)
            user.SendMessageW(hwnd, 0x2a1, 0, point)
            for popup in windows(pid, "Static"):
                items = {window_text(b): b for b in windows(pid, "Button", popup)}
                if "Full history" in items:
                    return items
        return None

    return wait(locate, "History footer")


def choose_history_footer(pid, hwnd, label):
    user.SendMessageW(history_footer(pid, hwnd)[label], 0xf5, 0, 0)


def run(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        folder = Path(root) / "AerisPrototype"
        folder.mkdir()
        database = folder / "library.sqlite"
        with sqlite3.connect(database) as db:
            db.executescript("""
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('spaces',1),('tabs.internalPage',1);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                INSERT INTO session VALUES(1,'{"tabs":[{"url":"aeris://scroll"}]}');
            """)
        with application(exe, root):
            pass
        with sqlite3.connect(database) as db:
            db.execute("INSERT INTO spaces(id,profile,name) VALUES(2,1,'Isolated')")
            db.execute("INSERT INTO isolated_spaces VALUES(2)")
            for store, tag in ((1, "Personal"), (-2, "Isolated")):
                db.execute("INSERT INTO archived_tabs(store,url,title,closed) VALUES(?,?,?,unixepoch())",
                           (store, "https://archive.test/" + tag, tag))
            db.execute("UPDATE session SET state=? WHERE id=1", [json.dumps({
                "space": 2, "active": 0, "tabs": [{"url": "aeris://scroll"}]})])
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        flags = f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 --proxy-server=http://127.0.0.1:1"
        with patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=flags), application(exe, root) as (proc, hwnd), sync_playwright() as pw:
            browser = pw.chromium.connect_over_cdp(wait(lambda: endpoint(port), "WebView2"))

            def history(exclude=None):
                for ctx in browser.contexts:
                    ctx.cookies()
                    for page in ctx.pages:
                        if page != exclude and page.title() == "History" and page.evaluate("document.visibilityState") == "visible":
                            return page
                return None

            def command(label, owner=hwnd, pid=proc.pid):
                field = chord(owner, ord("L"), lambda: next(iter(windows(pid, "Edit", owner)), None))
                user.SendMessageW(field, 0x0c, 0, label)
                user.PostMessageW(field, 0x100, 13, 1)

            command("recover tab")
            page = wait(history, "History opened by recover tab")
            panel = page.locator("#history-archive-view")
            panel.get_by_role("button", name="Reopen Isolated").wait_for(timeout=10000)
            assert panel.locator(".archive-row").count() == 1
            choose_history_footer(proc.pid, hwnd, "Full history")
            page.locator("#history-visits-view").wait_for()
            choose_history_footer(proc.pid, hwnd, "Archived tabs")
            panel.wait_for()
            chord(hwnd, ord("Y"), lambda: page.locator("#history-visits-view").is_visible())

            search = user.GetDlgItem(hwnd, 380)
            chord(hwnd, 0xbc, lambda: user.IsWindowVisible(search))
            user.SendMessageW(search, 0x0c, 0, "Archived tabs")
            user.PostMessageW(search, 0x100, 13, 1)
            wait(lambda: user.GetWindowTextLengthW(search) == 0, "Archived tabs setting focused")
            user.PostMessageW(hwnd, 0x100, 13, 1)
            panel.wait_for()
            assert page.evaluate("document.visibilityState") == "visible"
            with sqlite3.connect(database) as db:
                db.execute("UPDATE workspace_settings SET value=0 WHERE key='tabs.internalPage'")
            command(">History")
            dialog = wait(lambda: next((d for d in windows(proc.pid, "#32770")
                                        if window_text(d) == "History is open in this workspace"), None),
                          "existing History choice")
            user.PostMessageW(dialog, 0x111, 2, 0)
            wait(lambda: not user.IsWindow(dialog), "cancel")
            assert panel.is_visible()
            command(">recover tab")
            dialog = wait(lambda: next((d for d in windows(proc.pid, "#32770")
                                        if window_text(d) == "History is open in this workspace"), None),
                          "archive existing-page choice")
            user.PostMessageW(dialog, 0x111, 104, 0)
            second = wait(lambda: history(exclude=page), "new History tab")
            second.locator("#history-archive-view").get_by_role("button", name="Reopen Isolated").wait_for()
            assert not second.get_by_role("button", name="Reopen Personal").count()
            for existing in (page, second):
                existing.evaluate("document.getElementById('history-visits').click()")
            with sqlite3.connect(database) as db:
                db.execute("UPDATE workspace_settings SET value=1 WHERE key='tabs.internalPage'")
                db.execute("INSERT OR REPLACE INTO session(id,state) VALUES(2,?)", [json.dumps({
                    "space": 2, "active": 0, "tabs": [{"url": "aeris://scroll"}]})])
            with application(exe, root) as (peer, other):
                command(">recover tab", other, peer.pid)
                wait(lambda: any(h.locator("#history-archive-view").is_visible() for h in (page, second)),
                     "archive opened in the existing window")
            with sqlite3.connect(database) as db:
                state = json.loads(db.execute("SELECT state FROM session WHERE id=2").fetchone()[0])
                assert all(t["url"] != "aeris://history" for t in state["tabs"])
            with application(exe, root, "--private") as (private, window):
                items = history_footer(private.pid, window)
                assert "Archived tabs" not in items
                for existing in (page, second):
                    existing.evaluate("document.getElementById('history-visits').click()")
                command(">recover tab", window, private.pid)
                wait(lambda: not windows(private.pid, "Edit", window), "private command dismissed")
                assert all(not h.locator("#history-archive-view").is_visible() for h in (page, second))
            with sqlite3.connect(database) as db:
                assert db.execute("SELECT count(*) FROM archived_tabs").fetchone()[0] == 2
    print("Passed archive entry points, isolated Space scope, ordinary History, cancel, new tab, peer window and private footer.")


if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()))
