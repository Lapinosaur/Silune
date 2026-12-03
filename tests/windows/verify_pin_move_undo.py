"""Move an existing square pin through its native menu and undo with Ctrl+Z."""
import json
from pathlib import Path
import sqlite3
import sys
import tempfile

from verify_browser_controls import chord
from verify_parked_tab_archive import debug_app, history_view, page_with_title
from verify_link_preview import user, wait, windows
from verify_menu_tree import submenu
from verify_profile_clearing import menu


def run(exe):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        profile = Path(root) / "AerisPrototype"
        profile.mkdir()
        with sqlite3.connect(profile / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE pins(id INTEGER PRIMARY KEY AUTOINCREMENT,space INTEGER NOT NULL,home TEXT NOT NULL);
                INSERT INTO pins VALUES(1,1,'aeris://bookmarks');
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('pins.list',1);
                CREATE TABLE space_exchange(space INTEGER PRIMARY KEY,extras TEXT NOT NULL);
                INSERT INTO space_exchange VALUES(1,'{"folders":[{"id":"notes","name":"Notes"}]}');
                CREATE TABLE pin_exchange(pin INTEGER PRIMARY KEY,attributes TEXT NOT NULL);
                INSERT INTO pin_exchange VALUES(1,'{"listed":false,"colour":"mint"}');
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
            """)
            state = {"active":1, "tabs":[{"url":"aeris://bookmarks","pin_id":1,"pinned":True},{"url":"aeris://history"}]}
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(state)])
            db.commit()
            def placement():
                return json.loads(db.execute("SELECT attributes FROM pin_exchange WHERE pin=1").fetchone()[0])
            with debug_app(exe, root) as (proc, hwnd, ctx):
                history_view(ctx)
                wait(lambda: user.GetDlgItem(hwnd,380), "browser controls")
                scale = user.GetDpiForWindow(hwnd) / 96
                user.PostMessageW(hwnd,0x205,0,round(26*scale) | round(66*scale)<<16)
                popup = wait(lambda: next(iter(windows(proc.pid,"#32768")),None), "pin menu")
                submenu(proc.pid,submenu(proc.pid,popup,"Move to"),"Pinned tabs")
                menu(proc.pid,hwnd,"Notes")
                wait(lambda: placement().get("folder") == "notes", "pin moved into Notes")
                db.execute("UPDATE pin_exchange SET attributes=json_set(attributes,'$.colour','blue') WHERE pin=1")
                db.commit()
                wait(lambda: page_with_title(ctx, "Bookmarks"), "selected pin loaded")
                chord(hwnd,ord("Z"),lambda: placement().get("listed") is False)
                assert placement() == {"listed":False,"folder":None,"colour":"blue"}
            assert db.execute("SELECT space,home FROM pins WHERE id=1").fetchone() == (1,"aeris://bookmarks")
    print("Verified folder move and Ctrl+Z back to a square pin, preserving other pin attributes.")


if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()))
