"""Check local address-command offers, keyboard selection and the saved opt-out."""

import ctypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from contextlib import ExitStack
from pathlib import Path
import json
import sqlite3
import sys
import tempfile
from threading import Thread

from verify_address_line import put, rows, shortcut, value
from verify_browser_controls import application, chord
from verify_link_preview import wait, windows, user


def verify(exe):
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b"<title>Fixture</title>")

        def log_message(self, *_):
            pass

    results = {}
    with (
        ThreadingHTTPServer(("127.0.0.1", 0), Handler) as srv,
        ExitStack() as cleanup,
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp,
    ):
        Thread(target=srv.serve_forever, daemon=True).start()
        cleanup.callback(srv.shutdown)
        base = f"http://127.0.0.1:{srv.server_port}"
        folder = Path(temp) / "AerisPrototype"
        folder.mkdir()
        dbpath = folder / "library.sqlite"
        with sqlite3.connect(dbpath) as db:
            db.executescript("""
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO visual_preferences VALUES('address.shown',1);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('spaces',1);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                """)
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                [
                    json.dumps(
                        {
                            "active": 0,
                            "engine": "Custom",
                            "custom_engine": base + "/search?q=%s",
                            "tabs": [{"url": base + "/front"}],
                        }
                    )
                ],
            )

        def start_field(hwnd):
            return shortcut(
                hwnd,
                "L",
                lambda: next(
                    (
                        h
                        for h in windows(proc.pid, "Edit", hwnd)
                        if user.GetDlgCtrlID(h) != 380
                    ),
                    None,
                ),
            )

        def send_enter(h):
            user.PostMessageW(h, 0x100, 13, 1)

        with application(exe, temp) as (proc, hwnd):
            wait(lambda: "/front" in requests, "fixture loaded")
            field = start_field(hwnd)
            for query, label in [
                ("settings", "Settings"),
                ("preferences", "Settings"),
                ("private tab", "New private window"),
                ("new private tab", "New private window"),
                ("toggle sidebar", "Toggle sidebar"),
                ("sidebar", "Toggle sidebar"),
                ("new space", "New space"),
                ("bookmarks", "Bookmarks"),
                ("history", "History"),
                ("downloads", "Downloads"),
                ("passwords", "Saved sign-ins"),
                ("new tab", "New tab"),
                ("dwn", "Downloads"),
                ("appear", "Appearance Settings"),
            ]:
                put(field, query)

                def offers():
                    lists = windows(proc.pid, "ListBox", hwnd)
                    if lists and label in rows(lists[0]):
                        return lists[0]

                lst = wait(offers, query + " -> " + label)
                assert user.SendMessageW(lst, 0x188, 0, 0) == -1
                results[query] = rows(lst)
            send_enter(field)
            wait(
                lambda: "/search?q=appear" in requests,
                "unselected partial word searches",
            )
            field = start_field(hwnd)
            put(field, "appear")
            lst = wait(
                lambda: next(
                    (
                        h
                        for h in windows(proc.pid, "ListBox", hwnd)
                        if "Appearance Settings" in rows(h)
                    ),
                    None,
                ),
                "partial Settings page",
            )
            index = rows(lst).index("Appearance Settings")
            assert any(row.startswith(base + "/search") for row in rows(lst))
            for nth in range(index + 1):
                user.PostMessageW(field, 0x100, 0x28, 1)
                wait(
                    lambda: user.SendMessageW(lst, 0x188, 0, 0) == nth,
                    "selected keyboard offer",
                )
            send_enter(field)
            wait(
                lambda: user.IsWindowVisible(user.GetDlgItem(hwnd, 380)),
                "Settings opened",
            )
        with sqlite3.connect(dbpath) as db:
            state = json.loads(
                db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]
            )
            assert state["settings_page"] == "appearance", state["settings_page"]
        with application(exe, temp) as (proc, hwnd):
            field = user.GetDlgItem(hwnd, 380)
            chord(hwnd, 0xBC, lambda: user.IsWindowVisible(field))
            user.SendMessageW(field, 0x0C, 0, "Address bar commands")
            user.PostMessageW(field, 0x100, 13, 1)
            wait(lambda: value(field) == "", "focused address commands setting")
            user.PostMessageW(hwnd, 0x100, 32, 1)
            user.PostMessageW(hwnd, 0x100, 27, 1)
            wait(lambda: not user.IsWindowVisible(field), "dismissed Settings")
        with sqlite3.connect(dbpath) as db:
            state = json.loads(
                db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]
            )
            assert state["address_commands"] is False
        with application(exe, temp) as (proc, hwnd):
            field = start_field(hwnd)
            put(field, "preferences")
            send_enter(field)
            wait(
                lambda: "/search?q=preferences" in requests, "opted-out alias searches"
            )
        return {
            "offers": results,
            "partial_word_searches_until_selected": True,
            "selected_offer_opens_appearance_page": True,
            "persisted_opt_out_preserves_search": True,
        }


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve())), indent=2))
