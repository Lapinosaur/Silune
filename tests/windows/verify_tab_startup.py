"""Verify fresh rows and saved inactivity across real browser restarts."""
import json
from pathlib import Path
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from verify_link_preview import windows, user, wait


def run(exe):
    results = {}
    for fresh in (False, True):
        with tempfile.TemporaryDirectory(prefix="Aeris-TabStartup-", ignore_cleanup_errors=True) as profile:
            root = Path(profile) / "AerisPrototype"
            root.mkdir()
            base = "http://127.0.0.1:9/"
            old = int(time.time()) - 13 * 3600
            def tab(path, **values):
                return dict(url=base + path, **values)
            tabs = [dict(url="aeris://scroll"), tab("expired", touched=old), tab("named", named=True, title="Notes", touched=old),
                    tab("grouped", group="Reading", touched=old), tab("legacy"), tab("future", touched=2**40),
                    tab("pin", pinned=True, touched=old)]
            deck = dict(tabs=tabs, active=0, split=[2, 3], folded=["Reading", "Old group"])
            with sqlite3.connect(root / "library.sqlite") as db:
                db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
                db.execute("INSERT INTO session VALUES(1,?)", (json.dumps(deck),))
                db.execute("CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
                db.execute("INSERT INTO workspace_settings VALUES('start.fresh',?)", (fresh,))
                db.execute("INSERT INTO workspace_settings VALUES('tabs.close.after',1)")
                db.execute("CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT)")
                db.execute("INSERT INTO spaces VALUES(2,1,'Research',?)", (json.dumps(deck),))
                db.execute("INSERT INTO spaces VALUES(3,1,'Loose',?)", (json.dumps(dict(tabs=[tab("other"),tab("pair")],active=1,split=[0,1])),))
            db.close()
            proc = subprocess.Popen([exe], env=dict(os.environ, LOCALAPPDATA=profile))
            try:
                hwnd = wait(lambda: next(iter(windows(proc.pid, "AerisPrototypeWindow")), None), "window")
                # Allow the idle sweep to run after WebView2 has initialized.
                time.sleep(5)
                user.PostMessageW(hwnd, 0x10, 0, 0)
                proc.wait(10)
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    proc.wait()
            with sqlite3.connect(root / "library.sqlite") as db:
                state = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
                parked = json.loads(db.execute("SELECT deck FROM spaces WHERE id=2").fetchone()[0])
                loose = json.loads(db.execute("SELECT deck FROM spaces WHERE id=3").fetchone()[0])
            if fresh:
                for row in (state, parked):
                    urls = [t["url"] for t in row["tabs"]]
                    assert set(urls) == {base + "named", base + "grouped", base + "pin", "aeris://start"}, urls
                    assert urls[row["active"]] == "aeris://start"
                    assert [urls[i] for i in row["split"]] == [base + "named", base + "grouped"]
                    assert row["folded"] == ["Reading"]
                results["fresh_start_applies_to_unopened_spaces"] = True
                results["fresh_start_keeps_named_grouped_pinned_and_complete_split"] = True
                results["fresh_start_opens_a_new_home_tab"] = True
                assert [t["url"] for t in loose["tabs"]] == ["aeris://start"] and loose["split"] is None
                results["loose_space_returns_to_home_only"] = True
            else:
                urls = {t["url"]: t for t in state["tabs"]}
                assert base + "expired" not in urls, list(urls)
                assert all(base + path in urls for path in ("named", "grouped", "legacy", "future", "pin"))
                assert urls[base + "named"]["touched"] == old
                assert old < urls[base + "future"]["touched"] <= int(time.time())
                assert old < urls[base + "legacy"]["touched"] <= int(time.time())
                results["time_away_counts_toward_expiry"] = True
                results["legacy_future_and_kept_tabs_survive"] = True
    return results


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())), indent=2))
