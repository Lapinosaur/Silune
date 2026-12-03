"""Reorder profiles in the Windows menu and navigate to their last-used Spaces."""

import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

from verify_browser_controls import application
from verify_link_preview import wait
from verify_profile_clearing import command, menu


def run(exe):
    seen = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            path = urlsplit(self.path).path
            if path.startswith("/seen/"):
                seen.append(path.removeprefix("/seen/"))
                self.send_response(204)
                self.end_headers()
                return
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b"""<title>Profile test</title><script>
              const id = location.pathname.slice(1);
              const marker = id === 'research' ? 'work' : id;
              localStorage.profile ||= marker;
              setInterval(() => { if (!document.hidden) fetch('/seen/' + id + '/' + localStorage.profile); }, 90);
            </script>""")

        def log_message(self, *_):
            pass

    with (
        ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server,
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root,
    ):
        threading.Thread(target=server.serve_forever, daemon=True).start()
        base = f"http://127.0.0.1:{server.server_port}"

        def deck(page):
            return {"tabs": [{"url": f"{base}/{page}"}], "active": 0}

        data = Path(root) / "AerisPrototype"
        data.mkdir()
        try:
            with sqlite3.connect(data / "library.sqlite") as db:
                db.executescript("""
                    CREATE TABLE profiles(id INTEGER PRIMARY KEY,name TEXT NOT NULL);
                    INSERT INTO profiles VALUES(1,'Personal'),(2,'Work'),(3,'Study');
                    CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
                    CREATE TABLE recent_space(profile INTEGER PRIMARY KEY,space INTEGER NOT NULL);
                    INSERT INTO recent_space VALUES(2,4);
                    CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO workspace_settings VALUES('spaces',1),('profiles.oneWindow',1);
                    CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                """)
                for i, p, name in [
                    (1, 1, "personal"),
                    (2, 2, "work"),
                    (3, 3, "study"),
                    (4, 2, "research"),
                ]:
                    db.execute(
                        "INSERT INTO spaces VALUES(?,?,?,?)",
                        [i, p, name, json.dumps(deck(name))],
                    )
                db.execute(
                    "INSERT INTO session VALUES(1,?)",
                    [json.dumps(dict(deck("personal"), space=1))],
                )
                db.commit()

                def order():
                    return [
                        r[0]
                        for r in db.execute(
                            "SELECT name FROM ordered_profiles ORDER BY position,id"
                        )
                    ]

                def change(proc, hwnd, label, expected):
                    seen.clear()
                    command(proc.pid, hwnd, label)
                    wait(lambda: expected in seen, label + " restored " + expected)

                with application(exe, root) as (proc, hwnd):
                    wait(lambda: "personal/personal" in seen, "personal profile")
                    command(proc.pid, hwnd, "Manage profiles")
                    assert not menu(proc.pid, hwnd, "Move profile up", choose=False)
                    menu(proc.pid, hwnd, "Move profile down")
                    wait(
                        lambda: order() == ["Work", "Personal", "Study"],
                        "new profile order",
                    )
                    change(proc, hwnd, "Profile 1", "research/work")
                    change(proc, hwnd, "Previous profile", "study/study")
                    change(proc, hwnd, "Next profile", "research/work")
                    change(proc, hwnd, "Profile 2", "personal/personal")
                seen.clear()
                with application(exe, root) as (proc, hwnd):
                    assert order() == ["Work", "Personal", "Study"]
                    wait(
                        lambda: "personal/personal" in seen, "restored personal profile"
                    )
                    change(proc, hwnd, "Profile 1", "research/work")
                    command(proc.pid, hwnd, "Manage profiles")
                    assert not menu(proc.pid, hwnd, "Move profile up", choose=False)
                    menu(proc.pid, hwnd, "Move profile down")
                    wait(
                        lambda: order() == ["Personal", "Work", "Study"],
                        "original order",
                    )
        finally:
            server.shutdown()
    return {
        "menu_reorders_profiles_across_restart": True,
        "edge_move_disabled": True,
        "numbered_destinations_follow_order": True,
        "next_and_previous_wrap": True,
        "return_restores_recent_space_and_separate_site_storage": True,
    }


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())), indent=2))
