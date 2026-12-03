"""Measure an incoming tab's empty slot and displaced neighbor before release."""

import json
import sys
import time
from pathlib import Path
from unittest.mock import patch

import numpy as np
from verify_tab_icons import captured
import verify_tab_tearout as moves


def preview(db, receiver, sender, scale, horizontal, urls):
    def crop(image, x, y, w, h):
        return image[
            round(y * scale) : round((y + h) * scale),
            round(x * scale) : round((x + w) * scale),
        ].astype(float)

    def sample():
        return captured(receiver, horizontal, lambda frame: frame.std() > 5)

    def changed(a, b):
        return np.abs(a - b).mean(axis=2) > 12

    # Set the window positions before taking the reference frame.
    origin = moves.win32api.EnumDisplayMonitors()[-1][2][:2]
    moves.peer_drag(
        receiver, sender, scale, horizontal, origin=origin, held=lambda: None
    )
    time.sleep(0.25)
    before = sample()
    x, y, w, h = (82, 15, 80, 21) if horizontal else (16, 55, 145, 22)
    initial = crop(before, x, y, w, h)
    original = db.execute("SELECT state FROM session WHERE id=1").fetchone()

    def hold():
        time.sleep(0.27)
        paint = sample()
        empty = crop(paint, x, y, w, h)
        delta = changed(initial, empty)
        assert delta.sum() > 35, ("slot", horizontal, delta.sum())
        # Tab text and favicon from the old slot must now appear one slot over.

        def contrast(a):
            return (np.max(a, axis=2) - np.median(a)) > 45

        original_ink = contrast(initial)

        def match(region):
            m = contrast(region)
            return (original_ink & m).sum() / max(1, original_ink.sum())

        # Measure the neighbor's new position instead of assuming equal-width tabs.
        offsets = [(dx, 0) for dx in range(64, 214, 2)] if horizontal else [(0, 30)]
        neighbor_match = max(
            match(crop(paint, x + dx, y + dy, w, h)) for dx, dy in offsets
        )
        assert neighbor_match > match(empty) + 0.32, (
            "neighbor",
            horizontal,
            neighbor_match,
            match(empty),
        )
        assert db.execute("SELECT state FROM session WHERE id=1").fetchone() == original
        moves.user.SendMessageW(sender, 0x100, 27, 1)
        time.sleep(0.25)
        restored = sample()
        assert match(crop(restored, x, y, w, h)) > 0.85, (
            "Escape must restore the original row"
        )

    moves.peer_drag(receiver, sender, scale, horizontal, held=hold, origin=origin)()
    assert moves.user.IsWindow(sender)


def overflow(db, receiver, sender, scale, horizontal, urls):
    origin = moves.win32api.EnumDisplayMonitors()[-1][2][:2]
    samples = []

    def held():
        time.sleep(0.25)
        samples.append(captured(receiver, True, lambda frame: frame.std() > 5))

    moves.peer_drag(
        receiver, sender, scale, horizontal, held=held, origin=origin, drop=(350, 190)
    )()
    moves.wait(
        lambda: not moves.user.IsWindow(sender),
        "crowded strip accepted the incoming tab",
    )
    state = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
    assert (
        state["active"] == 31
        and [t["url"] for t in state["tabs"]] == urls[1:] + urls[:1]
    )
    # The selected final tab occupies the same place that was empty before release.
    after = captured(receiver, True, lambda frame: frame.std() > 5)

    def area(frame):
        return frame[
            round(12 * scale) : round(40 * scale),
            round(76 * scale) : round(680 * scale),
        ].astype(float)

    assert (
        np.count_nonzero(np.max(np.abs(area(after) - area(samples[0])), axis=2) > 12)
        > 60
    )


if __name__ == "__main__":
    moves.user.SetProcessDpiAwarenessContext(moves.ctypes.c_void_p(-4))
    origin = moves.win32api.EnumDisplayMonitors()[-1][2][:2]
    with patch.object(moves, "return_to_window", preview):
        for horizontal in (True, False):
            moves.gesture(str(Path(sys.argv[1]).resolve()), horizontal, origin=origin)
    with patch.object(moves, "return_to_window", overflow):
        moves.gesture(str(Path(sys.argv[1]).resolve()), True, count=32, origin=origin)
    print(
        "Before release, the destination showed the empty slot, moved the neighbor and restored it on Escape in both tab layouts."
    )
