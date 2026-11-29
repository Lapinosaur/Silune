"""Verify the Spaces master switch, legacy migration and home Space restoration."""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
import urllib.request

from verify_browser_privacy import close_window
from verify_download_folder import click
from verify_link_preview import user, wait, windows


def verify(executable):
    with TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        data = Path(folder) / "AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('spaces.buttons',1);
            """)
            home = {"tabs": [{"url": "aeris://start", "title": "Home note", "named": True}]}
            work = {"tabs": [{"url": "aeris://scroll", "title": "Work note", "named": True}]}
            db.executemany("INSERT INTO spaces VALUES(?,1,?,?)", [
                (1, "Home", json.dumps(home)), (2, "Work", json.dumps(work))])
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(dict(work, space=2, settings_page="spaces"))])
            db.commit()
            def value():
                return db.execute("SELECT value FROM workspace_settings WHERE key='spaces'").fetchone()[0]
            def current():
                return json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])["space"]
            for restart in (False, True):
                with socket.socket() as sock:
                    sock.bind(("127.0.0.1", 0))
                    port = sock.getsockname()[1]
                env = dict(os.environ, LOCALAPPDATA=folder, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1")
                app = subprocess.Popen([executable], env=env)
                try:
                    hwnd = wait(lambda: next(iter(windows(app.pid, "AerisPrototypeWindow")), None), "browser window")
                    def started():
                        try:
                            with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=1) as response:
                                return any(target["type"] == "page" and (restart or "Scroll test" in target.get("title", "")) for target in json.load(response))
                        except OSError:
                            return False
                    wait(started, "restored page")
                    assert current() == (1 if restart else 2) and value() == (0 if restart else 1)
                    rect = wintypes.RECT()
                    user.GetClientRect(hwnd, ctypes.byref(rect))
                    height = rect.bottom * 96 / user.GetDpiForWindow(hwnd)
                    click(hwnd, 21, height - 20)
                    wait(lambda: user.IsWindowVisible(user.GetDlgItem(hwnd,380)), "native Settings")
                    click(hwnd, 265, 302)
                    click(hwnd, 610, 214)
                    wait(lambda: value() == int(restart), "Spaces toggled in Settings")
                    if not restart:
                        wait(lambda: current() == 1, "returned to Home")
                        saved = json.loads(db.execute("SELECT deck FROM spaces WHERE id=2").fetchone()[0])
                        assert saved["tabs"][0]["title"] == "Work note"
                    else:
                        click(hwnd, 21, height - 20)
                        wait(lambda: not user.IsWindowVisible(user.GetDlgItem(hwnd,380)), "Settings closed")
                        click(hwnd, 130, height - 58)
                finally:
                    close_window(app)
            assert current() == 2 and value() == 1
            assert db.execute("SELECT value FROM workspace_settings WHERE key='spaces.buttons'").fetchone()[0] == 1
    return {"legacy_spaces_enabled": True, "switch_returns_to_home": True,
            "disabled_state_survives_restart": True, "space_and_named_tabs_preserved": True}


if __name__ == "__main__":
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve())), indent=2))
