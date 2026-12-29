"""Check restart and final-save behaviour of the uninstrumented x64 package."""

import ctypes
import os
import sqlite3
import subprocess
import tempfile
import time
from contextlib import closing
from pathlib import Path

import win32api
import win32con as c
import win32gui as w
import win32process

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / "dist" / "LexoraPDF-x64" / "LexoraPDF.exe"
PDF = EXE.with_name("example.pdf")
USER = ctypes.windll.user32
USER.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))


def window(pid):
    handles = []

    def add(h, _):
        if (
            win32process.GetWindowThreadProcessId(h)[1] == pid
            and w.IsWindowVisible(h)
            and w.GetWindowText(h) == f"{PDF.name} - LexoraPDF"
        ):
            handles.append(h)

    for _ in range(80):
        w.EnumWindows(add, None)
        if handles:
            return handles[0]
        time.sleep(0.1)
    raise RuntimeError("reader window did not appear")


def launch(profile, first):
    process = subprocess.Popen(
        [str(EXE), str(PDF)],
        cwd=EXE.parent,
        env=dict(os.environ, LOCALAPPDATA=str(profile)),
    )
    h = None
    try:
        h = window(process.pid)
        time.sleep(1.2)
        scale = USER.GetDpiForWindow(h) / 96
        width, height = [v / scale for v in w.GetClientRect(h)[2:]]
        print("Client", width, height, "scale", scale)
        assert width >= 975, "this test uses the full-width toolbar"

        def click(x, y):
            xy = win32api.MAKELONG(round(x * scale), round(y * scale))
            w.PostMessage(h, c.WM_MOUSEMOVE, 0, xy)
            w.PostMessage(h, c.WM_LBUTTONDOWN, c.MK_LBUTTON, xy)
            w.PostMessage(h, c.WM_LBUTTONUP, 0, xy)
            time.sleep(0.18)

        def key(code):
            flags = 1 | (win32api.MapVirtualKey(code, 0) << 16) | (1 << 24)
            w.PostMessage(h, c.WM_KEYDOWN, code, flags)
            w.PostMessage(h, c.WM_KEYUP, code, 0xC0000000 | flags)
            time.sleep(0.12)

        if first:
            click(75, 360)  # second thumbnail
            click(width - 321, 58)  # clockwise
            click(width - 178, 58)
            click(width - 178, 58)
            click(width - 52, height - 36)  # horizontal scrollbar
            time.sleep(0.65)
        # One down-arrow moves exactly 48 logical pixels. Close before the
        # next 500 ms checkpoint. The second process has no other input.
        key(c.VK_DOWN)
    finally:
        if h and w.IsWindow(h):
            w.PostMessage(h, c.WM_CLOSE, 0, 0)
        try:
            assert process.wait(6) == 0
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            raise

    database = profile / "LexoraPDF" / "history.sqlite3"
    with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        assert db.execute("SELECT count(*) FROM recent_files").fetchone() == (1,)
        state = db.execute(
            "SELECT page, center_x, top_offset, zoom, rotations FROM documents"
        ).fetchone()
        print("Release state", state, flush=True)
        assert state is not None
        page, x, y, zoom, turns = state
        assert page == 1 and x > 0.5 and y > 0
        assert abs(zoom - 1.44) < 1e-7 and turns == bytes([0, 1, 0, 0])
        return x, y, zoom


if __name__ == "__main__":
    before = (PDF.read_bytes(), PDF.stat().st_mtime_ns)
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
        x, y, zoom = launch(Path(tmp), True)
        next_x, next_y, _ = launch(Path(tmp), False)
        # Page two is 540 pt wide. After rotation this is its height.
        dy = (next_y - y) * 540 * 96 / 72 * zoom
        assert abs(next_x - x) < 1e-7 and abs(dy - 48) < 1e-6
        assert (PDF.read_bytes(), PDF.stat().st_mtime_ns) == before
        print(
            "Release restored page 2, horizontal offset, 144%, 90 degrees. Delta:", dy
        )
