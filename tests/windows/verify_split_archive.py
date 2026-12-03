"""Drive a real Split View with a controllable inactivity clock in the Rust test executable."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import threading
import time

from verify_browser_controls import application
from verify_parked_tab_archive import command, debug_app, history_view, page_with_title, wait


class Page(BaseHTTPRequestHandler):
    def do_GET(self):
        title = self.path.strip("/")
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(f"<title>{title}</title><textarea aria-label='Draft'></textarea>".encode())

    def log_message(self, *_):
        pass


def verify(exe, base, dirty):
    left, right, marker = [f"{base}/{name}" for name in ("Left", "Right", "Marker")]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        root = Path(root)
        folder = root / "AerisPrototype"
        folder.mkdir()
        clock = root / "split-clock"
        now = int(time.time())

        def advance(hours):
            temporary = clock.with_suffix(".tmp")
            temporary.write_text(str(now + hours * 3600), encoding="ascii")
            temporary.replace(clock)

        advance(0)
        with sqlite3.connect(folder / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('tabs.close.after',1);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
            """)
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({
                "tabs": [{"url": u, "touched": now} for u in (left, right, marker)],
                "active": 0, "split": [0, 1],
            })])
            db.commit()

            def archived():
                return set(db.execute("SELECT store,url FROM archived_tabs"))

            with debug_app(exe, str(root), "--ignored", "--exact", "tab_sleep::tests::split_archive_window") as (proc, hwnd, ctx):
                pages = [wait(lambda: page_with_title(ctx, name), name) for name in ("Left", "Right")]
                for page in pages:
                    page.evaluate("""() => {
                        const query = document.querySelectorAll.bind(document);
                        window.formProbes = 0;
                        document.querySelectorAll = selectors => {
                            if (selectors.includes('[contenteditable]')) window.formProbes++;
                            return query(selectors);
                        };
                    }""")
                if dirty:
                    pages[1].get_by_role("textbox", name="Draft").fill("Unsaved notes")
                advance(13)
                wait(lambda: (1, marker) in archived(), "visible split protected during retirement sweep")
                assert archived() == {(1, marker)}
                command(proc.pid, hwnd, "History")
                view = history_view(ctx)
                view.get_by_role("button", name="Archived tabs", exact=True).click()
                advance(26)
                if dirty:
                    wait(lambda: pages[1].evaluate("window.formProbes") > 0, "second split page checked")
                    assert pages[0].evaluate("window.formProbes") > 0
                    assert pages[1].locator("textarea").input_value() == "Unsaved notes"
                    assert archived() == {(1, marker)}
                else:
                    wait(lambda: archived() == {(1, u) for u in (marker, left, right)}, "both split pages retired")
                    for url in (left, right):
                        row = view.locator("#history-archive-view .archive-row").filter(has_text=url)
                        row.get_by_role("button", name="Reopen", exact=False).wait_for()
                    view.locator("#history-archive-view .archive-row").filter(has_text=right).get_by_role("button", name="Reopen", exact=False).click()
                    restored = wait(lambda: page_with_title(ctx, "Right"), "reopened right page")
                    assert restored.url == right and restored.evaluate("document.visibilityState") == "visible"
                    assert archived() == {(1, marker), (1, left)}
            saved = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
            urls = [t["url"] for t in saved["tabs"]]
            if dirty:
                assert [urls[i] for i in saved["split"]] == [left, right]
            else:
                assert saved["split"] is None and left not in urls and urls[saved["active"]] == right


def verify_failed_write(exe):
    urls = ["https://split-fixture.test/" + name for name in ("left", "right", "marker")]
    old = int(time.time()) - 13 * 3600
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        folder = Path(root) / "AerisPrototype"
        folder.mkdir()
        with sqlite3.connect(folder / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('tabs.close.after',1);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
                CREATE TABLE archived_tabs(id INTEGER PRIMARY KEY AUTOINCREMENT,store INTEGER NOT NULL,
                    url TEXT NOT NULL,title TEXT NOT NULL,closed INTEGER NOT NULL,UNIQUE(store,url));
                CREATE TRIGGER fail_left BEFORE INSERT ON archived_tabs WHEN NEW.url LIKE '%/left'
                    BEGIN SELECT RAISE(ABORT, 'Injected archive failure'); END;
            """)
            deck = {"tabs": [{"url": u, "touched": old} for u in urls] + [{"url": "aeris://history"}],
                    "split": [0, 1], "active": 3}
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(deck)])
            db.commit()

            def entries():
                return {u for u, in db.execute("SELECT url FROM archived_tabs WHERE store=1")}

            def saved():
                return json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])

            with application(exe, root):
                wait(lambda: urls[2] in entries(), "retirement sweep completed after failed split write")
            snapshot = saved()
            assert entries() == {urls[2]}
            assert [snapshot["tabs"][i]["url"] for i in snapshot["split"]] == urls[:2]
            db.execute("DROP TRIGGER fail_left")
            db.commit()
            with application(exe, root):
                wait(lambda: entries() == set(urls), "successful split retry after restart")
                snapshot = saved()
                assert snapshot["split"] is None and [t["url"] for t in snapshot["tabs"]] == ["aeris://history"]
    print("Passed split archive rollback and retry in the release build", flush=True)


if __name__ == "__main__":
    verify_failed_write(str(Path(sys.argv[2]).resolve()))
    with ThreadingHTTPServer(("127.0.0.1", 0), Page) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for dirty in (True, False):
                verify(str(Path(sys.argv[1]).resolve()), f"http://127.0.0.1:{server.server_port}", dirty)
                print("Passed", "unsaved draft protects both tabs" if dirty else "both pages archived and recovery verified", flush=True)
        finally:
            server.shutdown()
