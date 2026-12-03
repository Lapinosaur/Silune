"""Retire tabs in a parked Space and recover them through the owning History UI."""
from contextlib import contextmanager
import json
import os
import socket
import sqlite3
import sys
import tempfile
import time
from pathlib import Path
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_link_preview import wait
from verify_profile_clearing import command
from verify_windows_setup import endpoint


@contextmanager
def debug_app(exe, root, *args, no_defaults=False, browser_flags=''):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    browser_args = f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 --proxy-server=http://127.0.0.1:1 {browser_flags}"
    with patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=browser_args), application(exe, root, *args) as (proc, hwnd), sync_playwright() as pw:
        ctx = pw.chromium.connect_over_cdp(wait(lambda: endpoint(port), "WebView2"), no_defaults=no_defaults).contexts[0]
        yield proc, hwnd, ctx


def page_with_title(ctx, title):
    ctx.cookies()
    return next((p for p in ctx.pages if p.title() == title), None)


def history_view(ctx):
    return wait(lambda: page_with_title(ctx, "History"), "History")


def verify(exe, isolated):
    url = "https://archive-fixture.test/parked"
    old = int(time.time()) - 13 * 3600
    history = {"url": "aeris://history"}
    keep = [
        {"url": "https://split.test/left", "touched": old if isolated else int(time.time())},
        {"url": "https://split.test/right", "touched": old},
        {"url": "https://named.test/", "named": True, "title": "Keep", "touched": old},
        {"url": "https://exception.test/", "touched": old},
        history,
    ]
    work = {"tabs": [{"url": url, "touched": old}, *keep], "split": [1, 2], "active": 5}
    expected_tabs = keep[2:] if isolated else keep
    pair_urls = {tab["url"] for tab in keep[:2]} if isolated else set()
    personal = {"tabs": [history], "active": 0}
    store = -2 if isolated else 2
    expected_archive = {(store, u) for u in {url, *pair_urls}}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        folder = Path(tmp) / "AerisPrototype"
        folder.mkdir()
        database = folder / "library.sqlite"
        with sqlite3.connect(database) as db:
            db.executescript("""
                CREATE TABLE profiles(id INTEGER PRIMARY KEY,name TEXT NOT NULL);
                INSERT INTO profiles VALUES(1,'Personal'),(2,'Work');
                CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
                CREATE TABLE isolated_spaces(space INTEGER PRIMARY KEY);
                CREATE TABLE recent_space(profile INTEGER PRIMARY KEY,space INTEGER NOT NULL);
                CREATE TABLE observed_switch(space INTEGER);
                CREATE TRIGGER observe_switch AFTER INSERT ON recent_space BEGIN
                    INSERT INTO observed_switch VALUES(NEW.space);
                END;
                CREATE TABLE awake_sites(profile INTEGER NOT NULL,host TEXT NOT NULL,PRIMARY KEY(profile,host));
                INSERT INTO awake_sites VALUES(2,'exception.test');
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('spaces',1),('profiles.oneWindow',1),('tabs.close.after',0);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
            """)
            if isolated:
                db.execute("INSERT INTO isolated_spaces VALUES(2)")
            for n, name, deck in [(1, "Home", personal), (2, "Office", work)]:
                db.execute("INSERT INTO spaces VALUES(?,?,?,?)", (n, n, name, json.dumps(deck)))
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(dict(work, space=2))])
            db.commit()

            def switched_to(space):
                return db.execute("SELECT space FROM observed_switch ORDER BY rowid DESC LIMIT 1").fetchone() == (space,)

            def entries():
                return db.execute("SELECT store,url FROM archived_tabs").fetchall()

            def work_snapshot():
                return json.loads(db.execute("SELECT deck FROM spaces WHERE id=2").fetchone()[0])

            with debug_app(exe, tmp) as (proc, hwnd, ctx):
                history_view(ctx)
                command(proc.pid, hwnd, "Profile 1")
                wait(lambda: switched_to(1), "Personal in foreground")
                assert not entries()
                db.execute("UPDATE workspace_settings SET value=1 WHERE key='tabs.close.after'")
                db.commit()
                wait(lambda: set(entries()) == expected_archive, "parked tab archived")
                snapshot = work_snapshot()
                assert [t["url"] for t in snapshot["tabs"]] == [t["url"] for t in expected_tabs]
                assert snapshot["split"] == (None if isolated else [0, 1])
                assert snapshot["active"] == len(expected_tabs) - 1
                assert set(entries()) == expected_archive
            assert url not in [t["url"] for t in work_snapshot()["tabs"]]
            assert json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])["space"] == 1
            with debug_app(exe, tmp) as (proc, hwnd, ctx):
                view = history_view(ctx)
                view.get_by_role("button", name="Archived tabs", exact=True).click()
                view.locator("#history-archive-view").get_by_text("No archived tabs.", exact=True).wait_for()
                assert set(entries()) == expected_archive
                command(proc.pid, hwnd, "Profile 2")
                wait(lambda: switched_to(2), "Work in foreground")
            # Reconnect to the owning WebView2 environment after a normal session restore.
            with debug_app(exe, tmp) as (_, _, ctx):
                view = history_view(ctx)
                view.get_by_role("button", name="Archived tabs", exact=True).click()
                ctx.route(url, lambda route: route.fulfill(content_type="text/html", body="<title>Restored parked tab</title>"))
                view.locator("#history-archive-view .archive-row").filter(has_text=url).get_by_role("button", name="Reopen", exact=False).click()
                page = wait(lambda: page_with_title(ctx, "Restored parked tab"), "reopened tab")
                assert page.url == url and page.evaluate("document.visibilityState") == "visible"
                assert set(entries()) == {(store, u) for u in pair_urls}
            final = work_snapshot()
            assert final["tabs"][final["active"]]["url"] == url


if __name__ == "__main__":
    for isolated in (False, True):
        verify(str(Path(sys.argv[1]).resolve()), isolated)
        print("Passed parked retirement and recovery for", "an isolated Space" if isolated else "a shared profile store", flush=True)
