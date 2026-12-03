"""Verify native file selection, archive recovery and download-scoped tab protection."""
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sqlite3
import sys
import tempfile
import threading
import time

from verify_browser_controls import chord
from verify_download_cancel import choose_destination
from verify_download_dialog import dialog
from verify_link_preview import user, wait, windows
from verify_parked_tab_archive import command, debug_app, history_view, page_with_title


def seed(root, tabs, **preferences):
    folder = root / "AerisPrototype"
    folder.mkdir()
    db = sqlite3.connect(folder / "library.sqlite")
    db.executescript("""
        CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
        CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
        INSERT INTO workspace_settings VALUES('tabs.close.after',1);
        CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
        INSERT INTO desktop_settings VALUES('welcome_complete',1);
    """)
    db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(dict(tabs=tabs, active=0, **preferences))])
    db.commit()
    return db


def entries(db):
    return dict(db.execute("SELECT url,store FROM archived_tabs"))


def verify_file(exe):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        file = root / "Notes été #100%.html"
        file.write_text("<title>Local archive fixture</title><p>Local contents</p>", encoding="utf8")
        with seed(root, [{"url": "aeris://history"}]) as db:
            with debug_app(exe, tmp) as (proc, hwnd, ctx):
                history_view(ctx)
                picker = chord(hwnd, ord("O"), lambda: dialog(proc.pid))
                field = wait(lambda: next(iter(windows(proc.pid, "Edit", picker)), None), "file name")
                user.SendMessageW(field, 0xB1, 0, -1)
                user.SendMessageW(field, 0xC2, 1, str(file))
                user.PostMessageW(field, 0x100, 13, 1)
                page = wait(lambda: page_with_title(ctx, "Local archive fixture"), "opened local file")
                assert page.locator("p").inner_text() == "Local contents"
                url = page.url
            snapshot = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
            tab, = [t for t in snapshot["tabs"] if t["url"] == url]
            assert tab["local_file"] is True
            tab["touched"] = int(time.time()) - 13 * 3600
            snapshot["active"] = next(i for i,t in enumerate(snapshot["tabs"]) if t["url"] == "aeris://history")
            db.execute("UPDATE session SET state=? WHERE id=1", [json.dumps(snapshot)])
            db.commit()
            with debug_app(exe, tmp) as (_, _, ctx):
                view = history_view(ctx)
                wait(lambda: entries(db) == {url: 1}, "file retired into owning archive")
                view.get_by_role("button", name="Archived tabs", exact=True).click()
                button = view.locator("#history-archive-view .archive-row").filter(has_text=url).get_by_role("button", name="Reopen", exact=False)
                moved = file.with_suffix(".moved")
                file.rename(moved)
                button.click()
                view.get_by_text("File unavailable.", exact=False).wait_for()
                assert entries(db) == {url: 1}
                moved.rename(file)
                button.click()
                page = wait(lambda: page_with_title(ctx, "Local archive fixture"), "file recovered")
                assert page.url == url and page.evaluate("document.visibilityState") == "visible"
                assert page.locator("p").inner_text() == "Local contents" and not entries(db)
    print("Passed Ctrl+O, file session restore, archive, missing-file retry and foreground recovery.", flush=True)


def verify_download(exe):
    gates = {name: threading.Event() for name in ("first.bin", "second.bin")}
    content = b"Silune transfer fixture" * 8192

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            name = self.path.lstrip("/")
            self.send_response(200)
            if name not in gates:
                self.send_header("Content-Type", "text/html")
                self.end_headers()
                self.wfile.write(b'<title>Transfer owner</title><a download href="/first.bin">First</a> <a download href="/second.bin">Second</a>')
                return
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Content-Disposition", f'attachment; filename="{name}"')
            self.send_header("Content-Length", str(len(content)))
            self.end_headers()
            self.wfile.write(content[:65536])
            self.wfile.flush()
            if gates[name].wait(80):
                self.wfile.write(content[65536:])

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server, tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        root = Path(tmp)
        base = f"http://127.0.0.1:{server.server_port}"
        owner, marker = base + "/owner", base + "/idle"
        now = int(time.time())
        clock = root / "split-clock"
        clock.write_text(str(now))
        try:
            with seed(root, [{"url": u, "touched": now} for u in (owner, marker)], ask_download=True) as db:
                with debug_app(exe, tmp, "--ignored", "--exact", "tab_sleep::tests::split_archive_window", no_defaults=True) as (proc, hwnd, ctx):
                    page = wait(lambda: page_with_title(ctx, "Transfer owner"), "download source")
                    for name in gates:
                        page.locator(f'a[href="/{name}"]').click(no_wait_after=True)
                        print("Requested", name, flush=True)
                        choose_destination(proc.pid, root / name)
                    command(proc.pid, hwnd, "History")
                    history_view(ctx)
                    clock.write_text(str(now + 13 * 3600))
                    wait(lambda: marker in entries(db), "unrelated expired tab retired during downloads")
                    assert entries(db) == {marker: 1} and not page.is_closed()
                    gates["first.bin"].set()
                    def complete(name):
                        file = root / name
                        return file.exists() and file.stat().st_size == len(content)
                    wait(lambda: complete("first.bin"), "first transfer completed")
                    # Observe another maintenance cycle while the second transfer is outstanding.
                    page.wait_for_timeout(2200)
                    assert entries(db) == {marker: 1} and not page.is_closed()
                    gates["second.bin"].set()
                    wait(lambda: complete("second.bin"), "second transfer completed")
                    wait(lambda: entries(db) == {marker: 1, owner: 1}, "source retired after last transfer")
                    assert all((root / name).read_bytes() == content for name in gates)
        finally:
            for gate in gates.values():
                gate.set()
            server.shutdown()
    print("Passed two downloads from one owner, independent retirement and release after final completion.", flush=True)


if __name__ == "__main__":
    verify_file(str(Path(sys.argv[1]).resolve()))
    verify_download(str(Path(sys.argv[2]).resolve()))
