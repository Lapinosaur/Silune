"""Open internal pages through native shortcuts, commands and Settings using disposable window slots."""
import argparse
import ctypes
import hashlib
import json
from pathlib import Path
import sqlite3
import tempfile
import time
from verify_browser_controls import application, chord
from verify_link_preview import user, wait, windows
from verify_profile_clearing import menu
from verify_native_bubbles import snapshot

HISTORY, BOOK, SCROLL = "aeris://history", "aeris://bookmarks", "aeris://scroll"
SETTING="When an internal page is already open"

def text(hwnd):
    buf=ctypes.create_unicode_buffer(500)
    user.GetWindowTextW(hwnd,buf,len(buf))
    return buf.value

def run(exe,picture):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        folder=Path(tmp)/"AerisPrototype"
        folder.mkdir()
        dbpath=folder/"library.sqlite"
        def query(sql,params=()):
            with sqlite3.connect(dbpath) as db:
                return db.execute(sql,params).fetchall()
        def seed(slot,urls,space=1):
            query("INSERT OR REPLACE INTO session(id,state) VALUES(?,?)",(slot,json.dumps({"space":space,"active":len(urls)-1,"tabs":[{"url":url} for url in urls]})))
        def state(slot=1):
            return json.loads(query("SELECT state FROM session WHERE id=?",(slot,))[0][0])
        def count(slot=1):
            return sum(t["url"]==HISTORY for t in state(slot)["tabs"])
        query("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
        query("CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
        query("INSERT INTO workspace_settings VALUES('spaces',1)")
        query("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
        query("INSERT INTO desktop_settings VALUES('updates.schedule',0)")
        def saved():
            rows=query("SELECT value FROM workspace_settings WHERE key='tabs.internalPage'")
            return rows[0][0] if rows else 0
        def popup(proc,label):
            return next((p for p in windows(proc.pid,"#32770") if text(p)==label+" is open in this workspace"),None)
        def dialog(proc,hwnd,key,label):
            return chord(hwnd,ord(key),lambda:popup(proc,label))
        def choose(dlg,id):
            user.PostMessageW(dlg,0x111,id,0)
            wait(lambda:not user.IsWindow(dlg),"dialog closed")
        def no_popup(proc,hwnd,key):
            def delivered():
                time.sleep(.15)
                return True
            chord(hwnd,ord(key),delivered)
            assert not windows(proc.pid,"#32770")
        def setting(proc,hwnd,choice):
            field=user.GetDlgItem(hwnd,380)
            if not user.IsWindowVisible(field):
                chord(hwnd,0xbc,lambda:user.IsWindowVisible(field))
            user.SendMessageW(field,0x0c,0,SETTING)
            user.PostMessageW(field,0x100,13,1)
            wait(lambda:user.GetWindowTextLengthW(field)==0,"search result")
            user.PostMessageW(hwnd,0x100,13,1)
            menu(proc.pid,hwnd,choice)
            user.PostMessageW(hwnd,0x100,0x1b,1)
            wait(lambda:not user.IsWindowVisible(field),"close Settings")
        seed(1,[HISTORY,BOOK,SCROLL])
        with application(exe,tmp) as (proc,hwnd):
            time.sleep(1.2)
            dlg=dialog(proc,hwnd,"Y","History")
            from verify_shortcut_badges import focused
            assert focused(dlg, user.GetDlgItem(dlg,1))
            assert text(user.GetDlgItem(dlg,103)) == "History is open in this workspace"
            assert not user.IsWindowVisible(user.GetDlgItem(dlg,105))
            if picture:
                picture.parent.mkdir(exist_ok=True,parents=True)
                snapshot(dlg, client_only=False).save(picture.with_stem(picture.stem+"-default"))
            assert SETTING in text(user.GetDlgItem(dlg,105))
            box=user.GetDlgItem(dlg,102)
            user.SendMessageW(box,0xf5,0,0)
            wait(lambda:text(user.GetDlgItem(dlg,1))=="Always switch","remember labels")
            assert text(user.GetDlgItem(dlg,104))=="Always open a new tab"
            assert user.IsWindowVisible(user.GetDlgItem(dlg,105))
            if picture:
                picture.parent.mkdir(exist_ok=True,parents=True)
                image=snapshot(dlg, client_only=False)
                assert image.getextrema()[0][0]<image.getextrema()[0][1]
                image.save(picture)
            # Cancelling with Remember checked does not store anything.
            choose(dlg,2)
            assert saved()==0
            dlg=dialog(proc,hwnd,"B","Bookmarks")
            choose(dlg,1)
            dlg=dialog(proc,hwnd,"Y","History")
            choose(dlg,104)
        assert count()==2,state()
        with application(exe,tmp) as (proc,hwnd):
            time.sleep(1.2)
            dlg=dialog(proc,hwnd,"Y","History")
            user.SendMessageW(user.GetDlgItem(dlg,102),0xf5,0,0)
            choose(dlg,1)
            wait(lambda:saved()==1,"remember switch")
            no_popup(proc,hwnd,"Y")
        assert count()==2,state()
        with application(exe,tmp) as (proc,hwnd):
            time.sleep(1.2)
            setting(proc,hwnd,"Open another tab")
            wait(lambda:saved()==2,"new tab policy")
            no_popup(proc,hwnd,"Y")
        assert count()==3,state()
        # A matching window in the active Space is reusable. Opening never copies its tabs.
        query("UPDATE workspace_settings SET value=0 WHERE key='tabs.internalPage'")
        seed(1,[HISTORY,BOOK]);seed(2,[SCROLL])
        with application(exe,tmp) as (_,first),application(exe,tmp) as (proc,second):
            time.sleep(1.4)
            dlg=dialog(proc,second,"Y","History")
            choose(dlg,1)
        assert count(1)==1 and count(2)==0,(state(1),state(2))
        assert state(1)["tabs"][state(1)["active"]]["url"]==HISTORY,state(1)
        # Two windows can have the same profile but different active Spaces.
        query("INSERT OR REPLACE INTO spaces(id,profile,name,deck) VALUES(2,1,'Testing',NULL)")
        seed(1,[HISTORY,BOOK],1);seed(2,[SCROLL],2)
        with application(exe,tmp) as (_,first),application(exe,tmp) as (proc,second):
            time.sleep(1.4)
            no_popup(proc,second,"Y")
        assert count(2)==1 and state(2)["space"]==2,state(2)
        # Private windows match their own tabs and keep remembered choices in their in-memory database.
        with application(exe,tmp) as (_,first),application(exe,tmp,"--private") as (proc,private):
            time.sleep(1.4)
            no_popup(proc,private,"Y")
            dlg=dialog(proc,private,"Y","History")
            user.SendMessageW(user.GetDlgItem(dlg,102),0xf5,0,0)
            choose(dlg,1)
            no_popup(proc,private,"Y")
            assert saved()==0
            with application(exe,tmp,"--private") as (other,local):
                time.sleep(1)
                no_popup(other,local,"Y")
                choose(dialog(other,local,"Y","History"),104)
        assert saved()==0
        return {"executable_sha256":hashlib.sha256(exe.read_bytes()).hexdigest(),
                "default_focus_existing_tab":True,"settings_path_disclosed_only_when_remembered":True,"cancel_preserves_preference":True,"switch_and_new_tab":True,"remembered_choice":True,
                "setting_changes_choice_after_restart":True,"same_space_across_windows":True,
                "other_space_independent":True,"private_pages_independent":True,"private_local_choice_in_memory":True}

if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("exe",type=Path)
    parser.add_argument("--picture",type=Path)
    args=parser.parse_args()
    print(json.dumps(run(args.exe.resolve(),args.picture),indent=2))
