"""Exercise browser and HTML bookmark imports with synthetic source and destination profiles."""

import argparse
import ctypes
import hashlib
import json
from pathlib import Path
import sqlite3
import tempfile

from verify_address_line import value
from verify_browser_controls import application, chord
from verify_link_preview import user, wait, windows
from verify_profile_clearing import menu


BOOK = "aeris://bookmarks"
ALPHA = "https://reading.example.test/alpha"
BETA = "https://reading.example.test/beta"
LOCAL = "https://html.example.test/notes"
GENERAL = "Import Chrome or Edge bookmarks"
ICLOUD = "Import iCloud bookmarks from a browser"


def run(executable, baseline):
    checks = {}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        root = Path(temp)
        destination = root / "AerisPrototype"
        destination.mkdir()
        chrome = root / "Google/Chrome/User Data/Default"
        edge = root / "Microsoft/Edge/User Data/Profile 4"
        extension = edge / "Extensions/lbfbbhdljlmhnpbcdcajkdanonpgbhlh/1.0"
        for folder in [chrome, extension]:
            folder.mkdir(parents=True)
        (extension / "manifest.json").write_text("{}", encoding="utf8")

        def mark(url, name):
            return dict(type="url", url=url, name=name)

        def folder(name, children):
            return dict(type="folder", name=name, children=children)

        def bookfile(entries):
            return json.dumps(
                {"roots": {"bookmark_bar": folder("Bar", entries)}}
            ).encode()

        marks = bookfile(
            [
                mark(ALPHA, "Source Alpha"),
                folder(
                    "Reading",
                    [
                        mark(ALPHA, "Second occurrence"),
                        mark(BETA, "Source Beta"),
                        folder("Empty", []),
                    ],
                ),
                mark("mailto:example@example.test", "Email"),
            ]
        )
        edge_url = "https://edge.example.test/reading"
        edge_marks = bookfile([mark(edge_url, "Edge reading")])
        (chrome / "Bookmarks").write_bytes(marks)
        (edge / "Bookmarks").write_bytes(edge_marks)

        html = root / "Reading.html"
        html.write_text(
            f'<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><H3>Notes</H3><DL><DT><A HREF="{LOCAL}">Two &amp; Three</A></DL></DL>',
            encoding="utf8",
        )
        html_digest = hashlib.sha256(html.read_bytes()).hexdigest()
        db = sqlite3.connect(destination / "library.sqlite")
        db.executescript("""
        CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
        CREATE TABLE profiles(id INTEGER PRIMARY KEY,name TEXT NOT NULL);
        INSERT INTO profiles VALUES(1,'Personal'),(2,'Research');
        CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
        INSERT INTO spaces VALUES(1,1,'Home',NULL),(2,2,'Lab',NULL);
        CREATE TABLE entries(kind TEXT,url TEXT,title TEXT,PRIMARY KEY(kind,url));
        CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
        INSERT INTO desktop_settings VALUES('welcome_complete',1);
        """)
        db.execute(
            "INSERT INTO session VALUES(1,?)",
            [
                json.dumps(
                    {"space": 2, "active": 0, "tabs": [{"url": "aeris://scroll"}]}
                )
            ],
        )
        db.executemany(
            "INSERT INTO entries VALUES(?,?,?)",
            [(BOOK, ALPHA, "Personal title"), ("2/" + BOOK, ALPHA, "Research title")],
        )
        db.commit()

        def entries(profile=2):
            kind = BOOK if profile == 1 else str(profile) + "/" + BOOK
            return db.execute(
                "SELECT url,title FROM entries WHERE kind=? ORDER BY url", [kind]
            ).fetchall()

        def snapshot():
            return {
                "entries": entries(),
                "locations": db.execute(
                    "SELECT url,folder FROM bookmark_locations WHERE profile=2 ORDER BY url,folder"
                ).fetchall(),
                "empty": db.execute(
                    "SELECT folder FROM bookmark_directories WHERE profile=2 ORDER BY folder"
                ).fetchall(),
            }

        with application(str(executable), temp) as (proc, hwnd):
            field = user.GetDlgItem(hwnd, 380)

            def settings(label):
                if not user.IsWindowVisible(field):
                    chord(hwnd, 0xBC, lambda: user.IsWindowVisible(field))
                user.SendMessageW(field, 0x0C, 0, label)
                user.PostMessageW(field, 0x100, 13, 1)
                wait(lambda: value(field) == "", "reveal " + label)
                user.PostMessageW(hwnd, 0x100, 13, 1)

            def dialog(button):
                return wait(
                    lambda: next(
                        (
                            h
                            for h in windows(proc.pid, "#32770")
                            if user.GetDlgItem(h, button)
                        ),
                        None,
                    ),
                    "dialog with button " + str(button),
                )

            def content(hwnd):
                return "\n".join(value(ch) for ch in windows(proc.pid, "Static", hwnd))

            def resolve(hwnd, button):
                user.PostMessageW(hwnd, 0x111, button, 0)
                wait(lambda: not user.IsWindow(hwnd), "dialog closed")

            def choose_file(label, path):
                settings(label)
                picker = dialog(1)
                edit = wait(
                    lambda: next(
                        (
                            e
                            for e in windows(proc.pid, "Edit", picker)
                            if user.GetDlgCtrlID(e) in (1001, 1148)
                        ),
                        None,
                    ),
                    "file name",
                )
                user.SendMessageW(edit, 0xB1, 0, -1)
                user.SendMessageW(edit, 0xC2, 1, str(path))
                user.PostMessageW(edit, 0x100, 13, 1)
                wait(lambda: not user.IsWindow(picker), "file picker accepted")

            def select_html(accept):
                choose_file("Import bookmarks from HTML", html)
                confirm = dialog(6)
                text = content(confirm)
                assert (
                    "Add 1 bookmark to Research?" in text
                    and "Notes / Two & Three" in text
                ), text
                resolve(confirm, 6 if accept else 7)
                return text

            initial = snapshot()
            select_html(False)
            assert snapshot() == initial
            checks["html_preview"] = select_html(True)
            wait(lambda: (LOCAL, "Two & Three") in entries(), "confirmed HTML import")
            assert (LOCAL, json.dumps(["Notes"])) in snapshot()["locations"]
            assert hashlib.sha256(html.read_bytes()).hexdigest() == html_digest
            checks["html_cancel_and_source_unchanged"] = True

            def import_space(filename, data, space_name):
                path = root / filename
                raw = json.dumps(data).encode()
                path.write_bytes(raw)
                choose_file("Import Search spaces or Arc sidebar", path)
                wait(
                    lambda: db.execute(
                        "SELECT 1 FROM spaces WHERE profile=2 AND name=?", [space_name]
                    ).fetchone(),
                    "imported " + space_name,
                )
                assert path.read_bytes() == raw

            shape = {
                "name": "Published space",
                "colour": 0,
                "pins": [],
                "folders": [],
                "groups": [],
                "tabs": [],
            }
            import_space(
                "spaces.json",
                {
                    "format": "search-spaces",
                    "version": 1,
                    "profiles": [
                        {"name": "Research", "everySpace": [], "spaces": [shape]}
                    ],
                },
                "Published space",
            )
            pin = {
                "id": "page",
                "data": {
                    "tab": {
                        "savedURL": "https://arc.example.test/manual",
                        "savedTitle": "Manual",
                    }
                },
            }
            archive = {
                "id": "folder",
                "title": "Archive",
                "childrenIds": ["page"],
                "data": {"list": {}},
            }
            container = {
                "spaces": [
                    "space",
                    {"title": "Arc workspace", "containerIDs": ["pinned", "pins"]},
                ],
                "items": [{"id": "pins", "childrenIds": ["folder"]}, archive, pin],
            }
            import_space(
                "StorableSidebar.json",
                {"sidebar": {"containers": [container]}},
                "Arc workspace",
            )
            target = db.execute(
                "SELECT p.space,json_extract(e.attributes,'$.folder') FROM pins p JOIN pin_exchange e ON e.pin=p.id WHERE home=?",
                ["https://arc.example.test/manual"],
            ).fetchone()
            assert target and target[1] == "folder", target
            assert db.execute(
                "SELECT profile,name FROM spaces WHERE id=?", [target[0]]
            ).fetchone() == (2, "Arc workspace")
            checks["native_spaces_bundle_and_nested_arc_pin"] = True

            def source_menu(label):
                settings(label)

                def open_when_idle():
                    current = windows(proc.pid, "#32768")
                    if current:
                        return current[0]
                    # A previous import keeps the selected Settings row disabled
                    # until its background transaction has reported back.
                    user.PostMessageW(hwnd, 0x100, 13, 1)

                popup = wait(open_when_idle, "browser sources")
                handle = user.SendMessageW(popup, 0x1E1, 0, 0)

                rows = []
                for i in range(user.GetMenuItemCount(handle)):
                    text = ctypes.create_unicode_buffer(512)
                    user.GetMenuStringW(handle, i, text, len(text), 0x400)
                    rows.append(text.value)
                return rows

            def import_from(label, source):
                rows = source_menu(label)
                menu(proc.pid, hwnd, source)
                return rows, dialog(2)

            rows, confirm = import_from(ICLOUD, "Edge")
            assert not any("Chrome" in row for row in rows) and any(
                "Set up iCloud" in row for row in rows
            ), rows
            assert "iCloud" in content(confirm)
            resolve(confirm, 2)
            checks["icloud_source_choices"] = rows

            if not baseline:
                before = snapshot()
                rows, confirm = import_from(GENERAL, "Chrome")
                assert any("Chrome" in row for row in rows) and any(
                    "Edge" in row for row in rows
                )
                assert not any("iCloud" in row for row in rows), rows
                text = content(confirm)
                for fragment in (
                    "3 bookmark entries",
                    "1 empty folder",
                    "Research",
                    "Reading / Source Beta",
                    "Existing bookmarks keep their titles.",
                ):
                    assert fragment in text, text
                resolve(confirm, 2)
                assert snapshot() == before
                checks["browser_source_choices"] = rows
                checks["cancel_left_profile_unchanged"] = True
                checks["source_preview"] = text
                _, confirm = import_from(GENERAL, "Chrome")
                # Modify only this synthetic source after preview to verify the accepted snapshot.
                (chrome / "Bookmarks").write_bytes(
                    bookfile(
                        [mark("https://later.example.test/", "Changed after preview")]
                    )
                )
                resolve(confirm, 1)
                wait(
                    lambda: (BETA, "Source Beta") in entries(),
                    "source snapshot committed",
                )
                assert entries(1) == [(ALPHA, "Personal title")]
                assert (ALPHA, "Research title") in entries()
                imported = snapshot()
                assert not any(
                    "later.example" in url or url.startswith("mailto:")
                    for url, _ in entries()
                )
                assert sorted(
                    (url, json.loads(path))
                    for url, path in imported["locations"]
                    if url in (ALPHA, BETA)
                ) == sorted(
                    [
                        (ALPHA, ["Bar"]),
                        (ALPHA, ["Bar", "Reading"]),
                        (BETA, ["Bar", "Reading"]),
                    ]
                )
                assert [json.loads(path) for (path,) in imported["empty"]] == [
                    ["Bar", "Reading", "Empty"]
                ]
                (chrome / "Bookmarks").write_bytes(marks)
                _, confirm = import_from(GENERAL, "Chrome")
                resolve(confirm, 1)
                # Opening another source selection waits until the background import finishes.
                rows, confirm = import_from(GENERAL, "Edge")
                resolve(confirm, 2)
                assert (
                    snapshot() == imported
                    and (chrome / "Bookmarks").read_bytes() == marks
                )
                manual = root / "Exported browser profile"
                manual.mkdir()
                (manual / "Bookmarks").write_bytes(marks)
                source_menu(GENERAL)
                menu(proc.pid, hwnd, "Choose a browser profile folder")
                picker = dialog(1)
                field_folder = wait(
                    lambda: next(
                        (
                            e
                            for e in windows(proc.pid, "Edit", picker)
                            if user.GetDlgCtrlID(e) in (1001, 1148, 1152)
                        ),
                        None,
                    ),
                    "folder input",
                )
                user.SendMessageW(field_folder, 0xB1, 0, -1)
                user.SendMessageW(field_folder, 0xC2, 1, str(manual))
                user.PostMessageW(field_folder, 0x100, 13, 1)
                wait(
                    lambda: not user.IsWindowVisible(picker)
                    or any(
                        manual.name in value(toolbar)
                        for toolbar in windows(proc.pid, "ToolbarWindow32", picker)
                    ),
                    "folder chosen",
                )
                if user.IsWindowVisible(picker):
                    user.PostMessageW(user.GetDlgItem(picker, 1), 0xF5, 0, 0)
                wait(lambda: not user.IsWindow(picker), "folder dialog closed")
                confirm = dialog(2)
                assert manual.name in content(
                    confirm
                ) and "3 bookmark entries" in content(confirm)
                resolve(confirm, 2)
                assert snapshot() == imported
                checks["explicit_folder_preview_and_cancel"] = True
                _, edge_confirmation = import_from(GENERAL, "Edge")
                assert "1 bookmark entry" in content(edge_confirmation)
                resolve(edge_confirmation, 1)
                wait(
                    lambda: (edge_url, "Edge reading") in entries(),
                    "direct Edge bookmark import",
                )
                checks["edge_profile_bookmark_committed"] = True
                checks.update(
                    accepted_snapshot_is_stable=True,
                    existing_and_other_profile_titles_preserved=True,
                    reimport_is_idempotent=True,
                    locations_and_empty_folders_preserved=True,
                )
            assert entries(1) == [(ALPHA, "Personal title")]
            assert (edge / "Bookmarks").read_bytes() == edge_marks
        db.close()
    return {
        "executable_sha256": hashlib.sha256(executable.read_bytes()).hexdigest(),
        "baseline": baseline,
        "checks": checks,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    print(json.dumps(run(args.exe.resolve(), args.baseline), indent=2))
