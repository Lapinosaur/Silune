"""Move square and row pins together through the native menu and undo the batch."""
import json
from pathlib import Path
import sqlite3
import sys
import tempfile

from verify_batch_group import control_held, drag_selection
from verify_browser_controls import chord
from verify_parked_tab_archive import debug_app, history_view, page_with_title
from verify_link_preview import user, wait, windows
from verify_profile_clearing import menu


def exercise(exe, mode):
    anchored = mode in ("before", "after", "restart", "same_folder")
    new = not anchored and mode not in ("existing","drag","outside","cancel","feed")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        profile = Path(root) / "AerisPrototype"
        profile.mkdir()
        with sqlite3.connect(profile / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE pins(id INTEGER PRIMARY KEY AUTOINCREMENT,space INTEGER NOT NULL,home TEXT NOT NULL);
                INSERT INTO pins VALUES(1,1,'aeris://bookmarks'),(2,1,'aeris://downloads');
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('pins.list',1);
                CREATE TABLE space_exchange(space INTEGER PRIMARY KEY,extras TEXT NOT NULL);
                INSERT INTO space_exchange VALUES(1,'{"folders":[{"id":"notes","name":"Notes"}]}');
                CREATE TABLE pin_exchange(pin INTEGER PRIMARY KEY,attributes TEXT NOT NULL);
                INSERT INTO pin_exchange VALUES(1,'{"listed":false}'),(2,'{"listed":true}');
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
            """)
            db.execute("INSERT INTO workspace_settings VALUES('pins.commandNewTab',?)", [int(new)])
            tabs = [dict(url=url,pin_id=pin,pinned=True) for pin,url in db.execute("SELECT id,home FROM pins ORDER BY id")]
            if anchored:
                for pin, url in ((3, "aeris://extensions"), (4, "aeris://whats-new")):
                    db.execute("INSERT INTO pins VALUES(?,1,?)", (pin,url))
                    db.execute("INSERT INTO pin_exchange VALUES(?,?)", (pin,json.dumps({"listed":True, "folder":"notes"})))
                    tabs.append(dict(url=url,pin_id=pin,pinned=True))
                tabs = [tabs[i] for i in (2,0,3,1)]
                if mode == "same_folder":
                    db.execute("UPDATE pin_exchange SET attributes=json_set(attributes,'$.listed',json('true'),'$.folder','notes')")
            tabs.append({"url":"aeris://history"})
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(dict(active=len(tabs)-1,tabs=tabs))])
            if mode == "feed":
                db.execute("UPDATE space_exchange SET extras=json_set(extras,'$.folders[0].feed','https://feed.example.test/rss')")
            db.commit()
            def placements():
                return db.execute("SELECT json_extract(attributes,'$.listed'),json_extract(attributes,'$.folder') FROM pin_exchange ORDER BY pin").fetchall()
            def folders():
                return json.loads(db.execute("SELECT extras FROM space_exchange WHERE space=1").fetchone()[0])["folders"]
            with debug_app(exe,root) as (proc,hwnd,ctx):
                history = history_view(ctx)
                scale = user.GetDpiForWindow(hwnd)/96
                def point(x,y):
                    return round(x*scale) | round(y*scale)<<16
                square = point(26,66)
                modifiers = 0x08 | (0x04 if new else 0)
                if mode == "same_folder":
                    # No square grid. The four rows follow the folder heading.
                    selected = (point(70,130),point(70,190))
                elif anchored:
                    selected = (square,point(70,195))
                else:
                    selected = (square,point(70,135))
                for at in selected:
                    user.SendMessageW(hwnd,0x201,1 | modifiers,at)
                    user.SendMessageW(hwnd,0x202,modifiers,at)
                if anchored:
                    def order():
                        state = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
                        assert state["tabs"][state["active"]]["url"] == "aeris://history"
                        return [t["pin_id"] for t in state["tabs"] if t.get("pin_id")]
                    start = order()
                    assert start == [3,1,4,2], start
                    original = placements()
                    if mode == "same_folder":
                        # Place pins 1 and 2 before the first row (pin 3).
                        dest_y, expected = 95, [1,2,3,4]
                    else:
                        dest_y = 158 if mode in ("before", "restart") else 177
                        expected = [3,1,2,4] if dest_y == 158 else [3,4,1,2]
                    drag_selection(hwnd, selected[0], point(70,dest_y))
                    wait(lambda: order() == expected and placements() == [(1,"notes")] * 4,
                         f"ordered {mode} drop; expected {expected}")
                    if mode != "restart":
                        armed = "window[Symbol.for('aeris.lastTabUndo')]"
                        history.wait_for_function(f"{armed} && !{armed}.signal.aborted",timeout=8000)
                        history.keyboard.press("Control+z")
                        wait(lambda: order()==start and placements()==original, "restore the original pin order and placement")
                    else:
                        # Request a normal shutdown so the session saved on exit is also exercised.
                        user.PostMessageW(hwnd,0x10,0,0)
                        proc.wait(timeout=12)
                    print("Verified ordered pin drop:", mode, flush=True)
                    if mode != "restart":
                        return
                elif mode in ("drag","outside","cancel","feed"):
                    drag_selection(hwnd, square, point(70,104) if mode != "outside" else point(1400,300), cancel=mode=="cancel")
                    if mode != "drag":
                        assert placements() == [(0,None),(1,None)]
                        assert len(windows(proc.pid,"AerisPrototypeWindow")) == 1
                        print("Verified pin drag",mode,flush=True)
                        return
                else:
                    user.PostMessageW(hwnd,0x205,0,square)
                    menu(proc.pid,hwnd,"New folder from 2 pins" if new else "Move to Notes")
                if not anchored:
                    if new:
                        edit = wait(lambda: next(iter(windows(proc.pid,"Edit",hwnd)),None),"folder name")
                        user.SendMessageW(edit,0x0c,0,"Reading")
                        user.PostMessageW(edit,0x100,13,1)
                    def moved():
                        values = placements()
                        return values[0][1] if values[0]==values[1] and values[0][0]==1 else None
                    dest = wait(moved,"both pins moved into one folder")
                    assert dest == (folders()[-1]["id"] if new else "notes")
                    if mode == "renamed":
                        db.execute("UPDATE space_exchange SET extras=json_set(extras,'$.folders[1].name','Keep me') WHERE space=1")
                        db.commit()
                    if mode == "conflict":
                        db.execute("UPDATE pin_exchange SET attributes=json_set(attributes,'$.folder','notes') WHERE pin=2")
                        db.commit()
                        with control_held(hwnd):
                            user.SendMessageW(hwnd,0x100,ord("Z"),1)
                        assert placements() == [(1,dest),(1,"notes")]
                        assert folders()[-1]["id"] == dest
                        print("Verified a conflicting edit leaves the entire batch intact.", flush=True)
                        return
                    chord(hwnd,ord("Z"),lambda: placements()==[(0,None),(1,None)])
                    assert [f["name"] for f in folders()] == (["Notes","Keep me"] if mode=="renamed" else ["Notes"])
            if mode == "restart":
                with debug_app(exe,root) as (_,restored,ctx):
                    history_view(ctx)
                    assert order() == expected and placements() == [(1,"notes")] * 4
                    for y, title in ((130, "Bookmarks"), (160, "Downloads")):
                        pos = point(70,y)
                        user.SendMessageW(restored,0x201,1,pos)
                        user.SendMessageW(restored,0x202,0,pos)
                        wait(lambda: page_with_title(ctx,title), f"{title} opens from its restored row")
                    print("Verified both restored rows open their own pages.", flush=True)
                return
    print("Verified batch move and undo:", mode, flush=True)


if __name__ == "__main__":
    for mode in sys.argv[2:] or ("existing","new","renamed","conflict","drag","outside","cancel","feed","before","after","same_folder","restart"):
        exercise(str(Path(sys.argv[1]).resolve()), mode)
