"""Check ranked local places and selected UTF-16 completion ranges in the native address field."""
import ctypes
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory

from verify_address_line import rows, shortcut, value
from verify_link_preview import user, wait, windows


def verify(exe):
    with TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root = Path(folder) / "AerisPrototype"
        root.mkdir()
        with sqlite3.connect(root / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE entries(kind TEXT,url TEXT,title TEXT,PRIMARY KEY(kind,url));
                CREATE TABLE visit_counts(kind TEXT,url TEXT,count INTEGER,last INTEGER,PRIMARY KEY(kind,url));
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO visual_preferences VALUES('address.shown',1),('address.place',1);
                CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO browser_options VALUES('top_suggestion',0);
            """)
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"tabs":[{"url":"aeris://scroll"}],"active":0})])
            for url, count in [("https://www.quartz.example/",1),("https://www.quartz.example/Journal",20),
                               ("https://quartz-other.example/",3),("https://alpine.example/",2)]:
                db.execute("INSERT INTO entries VALUES('aeris://history',?,'Field Notes')",[url])
                db.execute("INSERT INTO visit_counts VALUES('aeris://history',?,?,unixepoch())",(url,count))
            db.execute("INSERT INTO entries VALUES('aeris://bookmarks','https://bookmark.example/','Saved marker')")
        app=subprocess.Popen([exe],env=dict(os.environ,LOCALAPPDATA=folder))
        try:
            hwnd=wait(lambda: next(iter(windows(app.pid,"AerisPrototypeWindow")),None),"browser window")
            child=lambda name:next(iter(windows(app.pid,name,hwnd)),None)
            wait(lambda:child("AerisPageHost"),"WebView2 page")
            edit=shortcut(hwnd,"L",lambda:child("Edit"))
            wait(lambda:"scroll" in value(edit),"restored address")
            def send(ch):
                user.SendMessageW(edit,0x102,ord(ch),1)
            def select_all():
                user.SendMessageW(edit,0xb1,0,-1)
            def selection():
                a,b=ctypes.c_uint32(),ctypes.c_uint32()
                user.SendMessageW(edit,0xb0,ctypes.byref(a),ctypes.byref(b))
                return a.value,b.value
            select_all()
            send("q")
            wait(lambda:value(edit)=="quartz.example","frequently visited host")
            assert selection()==(1,len("quartz.example"))
            send("u")
            wait(lambda:selection()==(2,len("quartz.example")),"typing replaces the selected suffix")
            lst=wait(lambda:child("ListBox"),"ranked addresses")
            assert rows(lst)[0]=="https://www.quartz.example/",rows(lst)
            select_all()
            send("b")
            wait(lambda:value(edit)=="b","single-letter bookmark stays literal")
            select_all()
            user.SendMessageW(edit,0x10d,0,0)  # WM_IME_STARTCOMPOSITION
            send("a")
            send("l")
            assert value(edit)=="al" and selection()==(2,2),"composition changed before commit"
            user.SendMessageW(edit,0x10e,0,0)  # WM_IME_ENDCOMPOSITION
            wait(lambda:value(edit)=="alpine.example" and selection()==(2,len("alpine.example")),"committed IME text")
            return {"visited_host_popularity_ranks_list_and_inline":True,
                    "one_letter_visited_homepage_only":True,
                    "typed_characters_replace_selected_ending":True,
                    "composition_preserves_preedit_then_completes_committed_text":True}
        finally:
            for window in windows(app.pid,"AerisPrototypeWindow"):user.PostMessageW(window,0x10,0,0)
            try:app.wait(timeout=5)
            except subprocess.TimeoutExpired:app.terminate();app.wait()


if __name__=="__main__":
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve())),indent=2))
