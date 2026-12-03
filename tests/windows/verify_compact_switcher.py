"""Exercise compact-window card shortcuts across independent native browser processes."""

import ctypes
import json
import sqlite3
import sys
import tempfile
import threading
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from verify_browser_controls import application
from verify_link_preview import user, wait
from verify_profile_clearing import menu
from verify_switcher import gesture


def verify(exe):
    requests = Counter()
    checks = {}

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            requests[self.path] += 1
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(
                f"<!doctype html><title>Fixture {self.path}</title>".encode()
            )

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}"
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
            data = Path(root) / "AerisPrototype"
            data.mkdir()
            db_path = data / "library.sqlite"
            with sqlite3.connect(db_path) as db:
                db.execute(
                    "CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)"
                )
                db.execute(
                    "INSERT INTO session VALUES(1,?)",
                    [json.dumps({"active": 0, "tabs": [{"url": base + "/owner"}]})],
                )
                db.execute(
                    "CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)"
                )
                db.executemany(
                    "INSERT INTO desktop_settings VALUES(?,?)",
                    [("external_compact", 1), ("updates.automatic", 0)],
                )
            db.close()
            with application(exe, root) as (_, owner):
                wait(lambda: requests["/owner"] == 1, "owner loaded")
                with application(exe, root, "--open", base + "/keep") as (peer, hwnd):

                    def titled():
                        caption = ctypes.create_unicode_buffer(200)
                        user.GetWindowTextW(hwnd, caption, len(caption))
                        return "Fixture /keep" in caption.value

                    wait(titled, "compact page caption")
                    wait(lambda: user.GetDlgItem(hwnd, 0x764), "compact window")
                    with tempfile.TemporaryDirectory(
                        ignore_cleanup_errors=True
                    ) as other:
                        other_data = Path(other) / "AerisPrototype"
                        other_data.mkdir()
                        with sqlite3.connect(other_data / "library.sqlite") as other_db:
                            other_db.execute(
                                "CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)"
                            )
                            other_db.execute(
                                "INSERT INTO desktop_settings VALUES('external_compact',1)"
                            )
                        other_db.close()
                        with application(exe, other, "--open", base + "/foreign") as (
                            _,
                            foreign,
                        ):
                            wait(
                                lambda: requests["/foreign"] == 1
                                and user.GetDlgItem(foreign, 0x764),
                                "unrelated compact window",
                            )
                            gesture(
                                owner, (ord("M"), False), (ord("R"), False), (27, False)
                            )
                            assert requests["/foreign"] == 1 and user.IsWindow(foreign)
                            checks[
                                "a_newer_compact_window_in_another_data_folder_is_excluded"
                            ] = True
                    wait(lambda: requests["/keep"] == 2, "compact page reloaded")
                    assert requests["/owner"] == 1 and user.GetDlgItem(hwnd, 0x764)
                    checks[
                        "reload_targets_the_other_process_without_leaving_the_owner_row"
                    ] = True
                    gesture(owner, (ord("O"), False))
                    wait(
                        lambda: not user.GetDlgItem(hwnd, 0x764),
                        "selected compact window promoted",
                    )
                    assert peer.poll() is None and requests["/keep"] == 2
                    checks[
                        "keep_expands_the_selected_hwnd_and_preserves_its_loaded_webview"
                    ] = True
                    scale = user.GetDpiForWindow(hwnd) / 96
                    with sqlite3.connect(db_path) as db:
                        deck = json.loads(
                            db.execute(
                                "SELECT deck FROM window_decks WHERE window=2 AND space=1"
                            ).fetchone()[0]
                        )
                    db.close()
                    index = deck["active"]
                    assert deck["tabs"][index]["url"] == base + "/keep"
                    point = round((66 + 30 * index) * scale) << 16 | round(72 * scale)
                    user.PostMessageW(hwnd, 0x205, 0, point)
                    menu(peer.pid, hwnd, "Site information")
                    menu(peer.pid, hwnd, "Unmute tab")
                    checks["mute_reaches_the_remote_webview_and_survives_promotion"] = (
                        True
                    )
                with application(exe, root, "--open", base + "/close") as (peer, hwnd):
                    wait(
                        lambda: requests["/close"] == 1
                        and user.GetDlgItem(hwnd, 0x764),
                        "second compact page",
                    )
                    gesture(owner, (ord("W"), False), (ord("W"), True))
                    wait(
                        lambda: peer.poll() is not None,
                        "selected compact window closed",
                    )
                    assert user.IsWindow(owner) and requests["/owner"] == 1
                    checks["close_ends_only_the_selected_compact_process"] = True
            with sqlite3.connect(db_path) as db:
                state = json.loads(
                    db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]
                )
                assert [t["url"] for t in state["tabs"]] == [base + "/owner"]
                assert state["active"] == 0
                checks[
                    "the_original_row_and_its_active_tab_survive_all_four_actions"
                ] = True
            db.close()
    finally:
        server.shutdown()
        server.server_close()
    return checks


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve())), indent=2))
