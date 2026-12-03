"""Measure native page-host positions during a sidebar fold, reveal and reversal."""

import ctypes
from ctypes import wintypes
import json
from pathlib import Path
import sqlite3
import sys
from tempfile import TemporaryDirectory
from time import perf_counter, sleep

from verify_browser_controls import application
from verify_link_preview import user, wait, windows


def measure(exe, reduced, slides=True):
    with TemporaryDirectory(ignore_cleanup_errors=True) as root:
        data = Path(root) / "AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data / "library.sqlite") as db:
            db.executescript("""
            CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
            INSERT INTO visual_preferences VALUES('sidebar.slides',1),('sidebar.foldButton',1);
            INSERT INTO visual_preferences VALUES('show.back',1),('show.forward',1),('show.reload',1);
            CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
            INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.automatic',0);
            CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
            """)
            db.execute(
                "INSERT INTO visual_preferences VALUES('motion.instant',?)",
                [int(reduced)],
            )
            db.execute(
                "UPDATE visual_preferences SET value=? WHERE key='sidebar.slides'",
                [int(slides)],
            )
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                [
                    json.dumps(
                        {
                            "active": 0,
                            "tabs": [{"url": "aeris://scroll"}],
                            "side_width": 240,
                        }
                    )
                ],
            )
        with application(exe, root) as (proc, hwnd):
            host = wait(
                lambda: next(iter(windows(proc.pid, "AerisPageHost", hwnd)), None),
                "page host",
            )
            scale = user.GetDpiForWindow(hwnd) / 96

            def left():
                r = wintypes.RECT()
                assert user.GetWindowRect(host, ctypes.byref(r))
                pt = wintypes.POINT(r.left, r.top)
                assert user.ScreenToClient(hwnd, ctypes.byref(pt))
                return pt.x

            wide = wait(
                lambda: left() if abs(left() - 240 * scale) < 1 else None,
                "restored column width",
            )

            sleep(0.3)

            def switch(opening):
                rect = wintypes.RECT()
                assert user.GetClientRect(hwnd, ctypes.byref(rect))
                # The three navigation controls are visible and no update is staged.
                x = rect.right - round(34 * scale) if opening else round(210 * scale)
                point = x | (round(25 * scale) << 16)
                start = perf_counter()
                user.SendMessageW(hwnd, 0x201, 1, point)
                user.SendMessageW(hwnd, 0x202, 0, point)
                return start

            def sample(start, seconds):
                points = []
                while (time := perf_counter() - start) < seconds:
                    x = left()
                    if not points or points[-1][1] != x:
                        points.append((time, x))
                    sleep(0.002)
                return points

            def check(start, end, points):
                assert points and points[-1][1] == end, (start, end, points)
                middle = [x for _, x in points if min(start, end) < x < max(start, end)]
                assert len(middle) >= 3 if not reduced else not middle, points
                span = end - start
                assert all(
                    (b - a) / span >= 0
                    for a, b in zip(
                        [start] + [x for _, x in points], [x for _, x in points]
                    )
                ), points
                return {
                    "intermediate_native_positions": len(middle),
                    "first_observed_endpoint_ms": round(points[-1][0] * 1000, 1),
                    "first_observed_90_percent_ms": round(
                        next(t for t, x in points if (x - start) / span >= 0.9) * 1000,
                        1,
                    ),
                }

            closing = sample(switch(False), 0.45)
            narrow = closing[-1][1]
            assert narrow < wide / 2, (narrow, wide)
            close = check(wide, narrow, closing)
            opening = sample(switch(True), 0.45)
            show = check(narrow, wide, opening)
            if not reduced and slides:
                start = switch(False)
                forward = sample(start, 0.116)
                at_turn = left()
                assert narrow < at_turn < wide
                backward = sample(switch(True), 0.45)
                assert backward[-1][1] == wide
                assert all(x > narrow for _, x in backward)
                minimum = min(x for _, x in backward)
                # The UI can finish a closing frame while the two mouse messages
                # are in flight. Bound that travel by the easing curve's peak
                # speed plus one refresh, rather than assuming zero input latency.
                max_delta = (wide - narrow) * 1.8 / 0.22 * (backward[0][0] + 0.025)
                assert at_turn - minimum <= max_delta, (at_turn, backward)
                assert all(a[1] <= b[1] for a, b in zip(backward, backward[1:]))
                retreat = round((wide - at_turn) / scale, 1)
            else:
                retreat = None
            return {
                "close": close,
                "open": show,
                "full_travel_dip": round((wide - narrow) / scale, 1),
                "interrupted_distance_from_open_dip": retreat,
            }


if __name__ == "__main__":
    exe = str(Path(sys.argv[1]).resolve())
    print(
        json.dumps(
            {
                "animated": measure(exe, False),
                "reduced_motion": measure(exe, True),
                "default_spring": measure(exe, False, slides=False),
            },
            indent=2,
        )
    )
