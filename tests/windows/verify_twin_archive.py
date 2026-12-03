"""Exercise idle retirement in two native windows sharing one profile and mirrored row."""
from http.server import ThreadingHTTPServer
from pathlib import Path
import json
import sqlite3
import sys
import tempfile
import threading
import time

from verify_browser_controls import application, chord
from verify_parked_tab_archive import debug_app, history_view, page_with_title, wait
from verify_split_archive import Page

ARGS = ("--ignored", "--exact", "tab_sleep::tests::split_archive_window")


def run(exe, base, mode):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        folder = root / "AerisPrototype"
        folder.mkdir()
        clock = root / "split-clock"
        now = int(time.time())

        def advance(hours):
            clock.with_suffix(".tmp").write_text(str(now + hours * 3600))
            clock.with_suffix(".tmp").replace(clock)

        release = mode == "release"
        arguments = () if release else ARGS
        advance(0)
        url = base + "/Shared"
        marker = base + "/Expired"
        with sqlite3.connect(folder / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('tabs.close.after',1);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
                CREATE TABLE tab_sharing(id INTEGER PRIMARY KEY,enabled INTEGER NOT NULL,epoch INTEGER NOT NULL);
                INSERT INTO tab_sharing VALUES(1,1,1);
                CREATE TABLE shared_tabs(id INTEGER PRIMARY KEY AUTOINCREMENT,space INTEGER NOT NULL,epoch INTEGER NOT NULL,url TEXT NOT NULL,group_name TEXT);
            """)
            db.execute("INSERT INTO shared_tabs VALUES(1,1,1,?,NULL)", [url])
            db.execute("INSERT INTO shared_tabs VALUES(2,1,1,?,NULL)", [marker])
            if release:
                db.execute("UPDATE workspace_settings SET value=0")
            touched = now - 13 * 3600 if release else now
            for slot, active in [(1, 1), (2, 1 if release else 0)]:
                tabs = [
                    {"url": url, "touched": touched, "twin": [1, 1, url, None]},
                    {"url": "aeris://history"},
                    {"url": marker, "touched": touched, "twin": [2, 1, marker, None]},
                ]
                state = {"active": active, "tabs": tabs}
                if mode == "split-draft" and slot == 2:
                    tabs.append({"url": base + "/Partner", "touched": touched})
                    state["split"] = [0, 3]
                db.execute("INSERT INTO session VALUES(?,?)", [slot, json.dumps(state)])
            db.commit()

            def archived():
                return db.execute("SELECT store,url FROM archived_tabs WHERE url=?", [url]).fetchall()

            with debug_app(exe, tmp, *arguments, no_defaults=True) as (_, _, ctx):
                history = history_view(ctx)
                history.get_by_role("button", name="Archived tabs", exact=True).click()
                with application(exe, tmp, *arguments) as (peer, hwnd):
                    if release:
                        def histories_ready():
                            ctx.cookies()
                            return sum(p.title() == "History" for p in ctx.pages) == 2

                        wait(histories_ready, "two windows restored")
                        db.execute("UPDATE workspace_settings SET value=1 WHERE key='tabs.close.after'")
                        db.commit()
                        wait(lambda: archived() == [(1, url)], "release binary archived shared tab")
                        wait(lambda: db.execute("SELECT 1 FROM archived_tabs WHERE url=?", [marker]).fetchone(), "both shared rows archived")
                        history.wait_for_timeout(2200)
                    else:
                        page = wait(lambda: page_with_title(ctx, "Shared"), "shared tab in second window")
                        assert page.evaluate("!document.hidden")
                        if mode in ("draft", "split-draft"):
                            draft = page if mode == "draft" else wait(lambda: page_with_title(ctx, "Partner"), "split companion")
                            draft.evaluate("""() => {
                                const query = document.querySelectorAll.bind(document);
                                window.formProbes = 0;
                                document.querySelectorAll = selectors => {
                                    if (selectors.includes('[contenteditable]')) window.formProbes++;
                                    return query(selectors);
                                };
                            }""")
                            draft.get_by_role("textbox", name="Draft").fill("Unsent message")
                        advance(13)
                        wait(lambda: db.execute("SELECT 1 FROM archived_tabs WHERE url=?", [marker]).fetchone(), "unrelated expired twin archived")
                        assert not archived() and page.evaluate("!document.hidden")
                        chord(hwnd, ord("J"), lambda: page_with_title(ctx, "Downloads"))
                        assert page_with_title(ctx, "Downloads").evaluate("!document.hidden")
                        advance(24)
                        page.wait_for_timeout(1800)
                        assert not archived()
                        if mode != "exit":
                            advance(26)
                            if mode in ("draft", "split-draft"):
                                wait(lambda: draft.evaluate("window.formProbes") > 0, "draft inspected at expiry")
                                page.wait_for_timeout(2200)
                                assert not archived() and draft.locator("textarea").input_value() == "Unsent message"
                            else:
                                wait(lambda: archived() == [(1, url)], "both copies expired")
                                wait(lambda: (ctx.cookies(), page.is_closed())[1], "peer independently retired")
                if mode in ("draft", "split-draft"):
                    return
                if release:
                    snapshot = json.loads(db.execute("SELECT state FROM session WHERE id=2").fetchone()[0])
                    assert url not in [t["url"] for t in snapshot["tabs"]]
                if mode == "exit":
                    assert db.execute("SELECT touched FROM twin_last_use WHERE twin=1").fetchone() == (now + 13 * 3600,)
                    history.wait_for_timeout(1500)
                    assert not archived()
                    advance(26)
                    wait(lambda: archived() == [(1, url)], "last use survives closing other window")
                row = history.locator("#history-archive-view .archive-row").filter(has_text=url)
                row.get_by_role("button", name="Reopen").click()
                reopened = wait(lambda: page_with_title(ctx, "Shared"), "restored shared tab")
                assert reopened.url == url and reopened.evaluate("!document.hidden") and not archived()


if __name__ == "__main__":
    with ThreadingHTTPServer(("127.0.0.1", 0), Page) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for mode in sys.argv[2:] or ("clean", "draft", "split-draft", "exit"):
                run(str(Path(sys.argv[1]).resolve()), f"http://127.0.0.1:{server.server_port}", mode)
                print("Passed mirrored tab retirement:", mode, flush=True)
        finally:
            server.shutdown()
