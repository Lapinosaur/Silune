"""Capture a folded column under a process-local reduced-motion preference."""

import argparse
import ctypes
from ctypes import wintypes
import json
from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory
from threading import Event, Lock
from time import perf_counter, sleep

import numpy as np
from PIL import Image, ImageDraw
from windows_capture import WindowsCapture
from verify_browser_controls import application
from verify_link_preview import user, wait, windows


def measure(exe, edge, pictures, instant=False, slides=True):
    with TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        directory = Path(tmp) / "AerisPrototype"
        directory.mkdir()
        with sqlite3.connect(directory / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO visual_preferences VALUES ('sidebar.slides',1),('sidebar.foldButton',1),
                  ('show.back',1),('show.forward',1),('show.reload',1),('look.system',0),('look.manualDark',1);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.automatic',0);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
            """)
            if edge == "right":
                db.execute("INSERT INTO visual_preferences VALUES('tabs.layout',1)")
            if instant:
                db.execute("INSERT INTO visual_preferences VALUES('motion.instant',1)")
            if not slides:
                db.execute(
                    "UPDATE visual_preferences SET value=0 WHERE key='sidebar.slides'"
                )
            tabs = [
                {"url": "aeris://scroll", "title": name, "named": True}
                for name in ("Morning paper", "Library catalogue", "Trail notes")
            ]
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                [
                    json.dumps(
                        {"active": 0, "side_width": 240, "material": 2, "tabs": tabs}
                    )
                ],
            )
        with application(exe, tmp, "--force-prefers-reduced-motion") as (proc, hwnd):
            scale = user.GetDpiForWindow(hwnd) / 96
            rect = wintypes.RECT()
            user.GetClientRect(hwnd, ctypes.byref(rect))
            host = wait(
                lambda: next(iter(windows(proc.pid, "AerisPageHost", hwnd)), None),
                "page host",
            )

            def inset():
                bounds = wintypes.RECT()
                user.GetWindowRect(host, ctypes.byref(bounds))
                pt = wintypes.POINT(
                    bounds.right if edge == "right" else bounds.left, bounds.top
                )
                user.ScreenToClient(hwnd, ctypes.byref(pt))
                return rect.right - pt.x if edge == "right" else pt.x

            wide = wait(
                lambda: inset() if abs(inset() - round(240 * scale)) < 3 else None,
                "expanded page host",
            )
            left = (
                round(14 * scale) if edge == "left" else rect.right - round(226 * scale)
            )
            capture = WindowsCapture(
                cursor_capture=False,
                draw_border=False,
                minimum_update_interval=1,
                window_hwnd=hwnd,
            )
            frames = []
            lock = Lock()
            ready = Event()

            @capture.event
            def on_frame_arrived(frame, _control):
                crop = frame.frame_buffer[
                    round(53 * scale) : round(151 * scale),
                    left : left + round(183 * scale),
                    :3,
                ].copy()
                with lock:
                    frames.append((perf_counter(), crop))
                ready.set()

            @capture.event
            def on_closed():
                pass

            def fold(opening):
                x = rect.right - round(34 * scale) if opening else round(210 * scale)
                if edge == "right" and not opening:
                    x += rect.right - round(240 * scale)
                point = x | (round(25 * scale) << 16)
                start = perf_counter()
                user.SendMessageW(hwnd, 0x201, 1, point)
                user.SendMessageW(hwnd, 0x202, 0, point)
                positions = []
                while perf_counter() - start < 0.38:
                    positions.append(inset())
                    sleep(0.004)
                user.InvalidateRect(hwnd, None, False)
                sleep(0.09)
                with lock:
                    return positions, [(t - start, f) for t, f in frames if t >= start]

            control = capture.start_free_threaded()
            try:
                assert ready.wait(8)
                sleep(0.75)
                user.InvalidateRect(hwnd, None, False)
                sleep(0.12)
                with lock:
                    opened = frames[-1][1].copy()
                positions, close = fold(False)
                narrow = positions[-1]
                assert narrow < wide / 2 and set(positions) <= {wide, narrow}, positions
                positions, show = fold(True)
                assert positions[-1] == wide and set(positions) <= {wide, narrow}, (
                    positions
                )

                # Subtract a smooth horizontal background to measure the actual
                # stationary letter strokes, independently of the underlying page.
                def strokes(image):
                    field = image.astype(float).mean(axis=2)
                    return np.diff(field, axis=1)

                reference = strokes(opened)
                mask = np.abs(reference) > 55
                assert mask.sum() > 40, int(mask.sum())
                ref = reference[mask]

                def sample(seq):
                    return [
                        (
                            t,
                            round(
                                float(np.dot(strokes(f)[mask], ref) / np.dot(ref, ref)),
                                2,
                            ),
                        )
                        for t, f in seq
                    ]

                falling, rising = sample(close), sample(show)

                def verify(trace, up):
                    levels = [v for t, v in trace if 0 < t < 0.30 and 0.08 < v < 0.92]
                    if instant or not slides:
                        assert not levels, trace
                    else:
                        assert len(set(levels)) >= 2, trace
                        assert (levels[-1] > levels[0]) == up, trace
                    assert abs(trace[-1][1] - (1 if up else 0)) < 0.12, trace
                    return [{"ms": round(t * 1000), "opacity": v} for t, v in trace]

                results = {
                    "close": verify(falling, False),
                    "open": verify(rising, True),
                    "stationary_page_host_endpoints_px": [narrow, wide],
                    "fixed_glyph_edges_measured": int(mask.sum()),
                }
                if pictures:
                    pictures.mkdir(parents=True, exist_ok=True)
                    sheet = Image.new(
                        "RGB", (opened.shape[1] * 4, opened.shape[0] + 24), "#242424"
                    )
                    draw = ImageDraw.Draw(sheet)
                    for i, level in enumerate([1, 0.65, 0.32, 0]):
                        j = min(
                            range(len(falling)),
                            key=lambda j: abs(falling[j][1] - level),
                        )
                        img = opened if i == 0 else close[j][1]
                        x = i * opened.shape[1]
                        sheet.paste(Image.fromarray(img[:, :, ::-1]), (x, 24))
                        draw.text(
                            (x + 5, 5),
                            f"{round((1 if i == 0 else falling[j][1]) * 100)}%",
                            fill="white",
                        )
                    sheet.save(pictures / f"column-fade-{edge}.png")
                return results
            finally:
                control.stop()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("--pictures", type=Path)
    args = parser.parse_args()
    exe = str(args.exe.resolve())
    results = {edge: measure(exe, edge, args.pictures) for edge in ["left", "right"]}
    results["app_reduce_animations"] = measure(exe, "left", None, instant=True)
    results["ordinary_fold_with_reduced_motion"] = measure(
        exe, "left", None, slides=False
    )
    print(json.dumps(results, indent=2))
