"""Exercise the home background switch and its saved selection on Windows."""
import json
import sqlite3
import sys
import tempfile
import time
from pathlib import Path

import win32gui
from verify_browser_controls import application, user
from verify_link_preview import wait


def verify(exe):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        profile = Path(root) / "AerisPrototype"
        profile.mkdir()
        database = profile / "library.sqlite"
        with sqlite3.connect(database) as db:
            db.executescript("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO desktop_settings VALUES('welcome_complete',1); CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);")
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"tabs":[{"url":"aeris://history"}],"settings_page":"themes","home_background":"Sea"})])
        for expected in ("Off", "Sea"):
            with application(exe, root) as (_, window):
                search = wait(lambda: user.GetDlgItem(window, 380), "settings ready")
                scale = user.GetDpiForWindow(window) / 96
                _, _, width, height = win32gui.GetClientRect(window)
                def click(x, y):
                    point = (round(y) << 16) | round(x)
                    for msg in (0x201, 0x202):
                        user.PostMessageW(window, msg, int(msg == 0x201), point)
                time.sleep(0.6)
                click(22 * scale, height - 22 * scale)
                wait(lambda: user.IsWindowVisible(search), "Themes open")
                click(width - 69 * scale, 163 * scale)
                time.sleep(0.3)
            with sqlite3.connect(database) as db:
                state = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
            assert state["home_background"] == expected, state["home_background"]
            assert state["previous_background"] == "Sea"
    print("Home background toggled off and restored Sea after restarting.")


if __name__ == "__main__":
    verify(str(Path(sys.argv[1]).resolve()))
