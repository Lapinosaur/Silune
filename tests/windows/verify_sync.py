"""Run two Windows browser processes in independent temporary profiles and a shared folder."""
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from contextlib import closing
from pathlib import Path
from verify_link_preview import windows, user


def wait(check, label):
    until=time.monotonic()+45
    while time.monotonic()<until:
        if check():return
        time.sleep(.2)
    raise AssertionError(label)


def run(exe):
    with tempfile.TemporaryDirectory(prefix="Aeris-Sync-",ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        shared=root/"shared"
        shared.mkdir()
        databases=[]
        peers=[]
        try:
            for name in ["a","b"]:
                home=root/name
                data=home/"AerisPrototype"
                data.mkdir(parents=True)
                db=sqlite3.connect(data/"library.sqlite",timeout=5)
                databases.append(db)
                with db:
                    db.execute("CREATE TABLE bookmark_sync_config(id INTEGER PRIMARY KEY,folder TEXT,device TEXT)")
                    db.execute("INSERT INTO bookmark_sync_config VALUES(1,?,?)",(str(shared),name*32))
                peers.append(subprocess.Popen([str(exe)],env=dict(os.environ,LOCALAPPDATA=str(home))))
            src,dst=databases
            def has(db,sql):
                try:return bool(db.execute(sql).fetchone()[0])
                except sqlite3.OperationalError:return False
            for db in databases:
                wait(lambda:has(db,"SELECT count(*) FROM spaces"),"initialized peer")
            with src:
                src.executescript("INSERT INTO profiles VALUES(2,'Studio');INSERT INTO spaces VALUES(2,2,'Research',NULL),(3,2,'Isolated',NULL);INSERT INTO isolated_spaces VALUES(3);INSERT INTO space_colours VALUES(2,4);INSERT INTO pins VALUES(1,2,'https://work.test/'),(2,3,'https://isolated.test/');INSERT INTO entries VALUES('aeris://history','https://history.test/','Secret');INSERT INTO entries VALUES('aeris://bookmarks','https://read.test/','Read');")
            pin="SELECT count(*) FROM pins WHERE home='https://work.test/'"
            wait(lambda:has(dst,pin),"peer received ordinary pin")
            assert has(dst,"SELECT count(*) FROM spaces s JOIN profiles p ON s.profile=p.id JOIN space_colours c ON c.space=s.id WHERE p.name='Studio' AND s.name='Research' AND c.colour=4")
            assert has(dst,"SELECT count(*) FROM entries WHERE url='https://read.test/'")
            assert not has(dst,"SELECT count(*) FROM entries WHERE url='https://history.test/'")
            assert not has(dst,"SELECT count(*) FROM pins WHERE home='https://isolated.test/'")
            with dst:dst.execute("DELETE FROM pins WHERE home='https://work.test/'")
            wait(lambda:not has(src,pin),"pin deletion propagated to origin")
            (shared/"aeris-sync-reset-v1.json").write_text(json.dumps({"format":"aeris-sync-reset","generation":"c"*32}))
            wait(lambda:all(not has(db,"SELECT count(*) FROM bookmark_sync_config") for db in databases),"both peers disconnected after generation change")
            assert all(has(db,"SELECT count(*) FROM entries WHERE url='https://read.test/'") for db in databases)
            for proc in peers:
                for h in windows(proc.pid,"AerisPrototypeWindow"):user.PostMessageW(h,0x10,0,0)
                assert proc.wait(12)==0
        finally:
            for proc in peers:
                if proc.poll() is None:
                    proc.terminate();proc.wait()
            for db in databases:db.close()
    return {"two_independent_windows_profiles":True,"space_colour_and_pin_propagated":True,"isolated_pin_and_history_excluded":True,"deletion_propagated_to_origin":True,"remote_reset_disconnected_peers_and_preserved_local_bookmarks":True}

if __name__=="__main__":print(json.dumps(run(Path(sys.argv[1]).resolve())))
