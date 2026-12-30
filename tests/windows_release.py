"""Test the Windows x64 package via its own native windows only. Run window_smoke.py --stress first."""

import ctypes
import os
import sqlite3
import subprocess
import time
from contextlib import closing
from ctypes import windll
from pathlib import Path

import psutil
import pywintypes
import win32api as a
import win32con as c
import win32gui as w
import win32process

user = windll.user32
user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
exe = Path("dist/LexoraPDF-x64/LexoraPDF.exe").resolve()
doc = Path("target/长文档 600.pdf").resolve()
before = doc.stat()
app_data = Path("target/release-user").resolve()
process = subprocess.Popen(
    [str(exe)], cwd=exe.parent, env=dict(os.environ, LOCALAPPDATA=str(app_data))
)
proc = psutil.Process(process.pid)


def owned():
    ids = []

    def add(h, _):
        if win32process.GetWindowThreadProcessId(h)[
            1
        ] == process.pid and w.IsWindowVisible(h):
            ids.append(h)

    w.EnumWindows(add, None)
    return ids


def wait_until(fn, limit=6):
    start = time.time()
    while time.time() - start < limit and process.poll() is None:
        found = fn()
        if found:
            return found
        time.sleep(0.12)
    raise RuntimeError(
        "Timed out waiting for reader " + str([w.GetClassName(i) for i in owned()])
    )


def find_dialog():
    return next((h for h in owned() if w.GetClassName(h) == "#32770"), None)


h = None
try:
    h = wait_until(
        lambda: next((win for win in owned() if w.GetClientRect(win)[2] > 500), None)
    )
    # The native window can exist before the first GPUI frame is interactive.
    time.sleep(1.4)
    assert proc.name() == "LexoraPDF.exe", proc.name()
    assert w.GetWindowText(h) == "LexoraPDF", w.GetWindowText(h)
    print("Welcome title", w.GetWindowText(h), flush=True)
    scale = user.GetDpiForWindow(h) / 96
    print(
        "window", w.GetClassName(h), w.GetClientRect(h), "DPI factor", scale, flush=True
    )

    def click(x, y):
        xy = a.MAKELONG(int(x * scale), int(y * scale))
        for kind, buttons in [
            (c.WM_MOUSEMOVE, 0),
            (c.WM_LBUTTONDOWN, c.MK_LBUTTON),
            (c.WM_LBUTTONUP, 0),
        ]:
            w.PostMessage(h, kind, buttons, xy)
            time.sleep(0.065)

    def row_colors():
        # Read two points on the reader's own client surface. PrintWindow
        # cannot copy the Direct3D swap chain.
        if w.IsIconic(h):
            w.ShowWindow(h, c.SW_SHOWNOACTIVATE)
            time.sleep(0.35)
        dc = w.GetDC(h)
        try:
            colors = []
            for y in (150, 218):
                pt = (int(195 * scale), int(y * scale))
                owner = w.WindowFromPoint(w.ClientToScreen(h, pt))
                if owner != h and not w.IsChild(h, owner):
                    return None
                try:
                    colors.append(w.GetPixel(dc, *pt))
                except pywintypes.error:
                    # An exposed Direct3D window can still have no readable GDI surface.
                    return None
            return colors
        finally:
            w.ReleaseDC(h, dc)

    for _ in range(3):
        click(29, 58)  # open
        time.sleep(0.65)
        if find_dialog():
            break
    dlg = wait_until(find_dialog)
    time.sleep(0.65)
    edits = []

    def match(element, _):
        if w.GetClassName(element) == "Edit" and w.IsWindowVisible(element):
            edits.append(element)

    w.EnumChildWindows(dlg, match, None)
    print(
        "file dialog controls",
        [(w.GetDlgCtrlID(e), w.GetClassName(w.GetParent(e))) for e in edits],
        flush=True,
    )
    edit = next(
        e
        for e in edits
        if w.GetClassName(w.GetParent(e)) == "ComboBox" or w.GetDlgCtrlID(e) == 1148
    )
    w.SendMessage(edit, c.WM_SETTEXT, 0, str(doc))
    time.sleep(0.18)
    w.PostMessage(dlg, c.WM_COMMAND, 1, 0)
    wait_until(lambda: not find_dialog())
    wait_until(lambda: w.GetWindowText(h) == f"{doc.name} - LexoraPDF")
    time.sleep(0.9)
    print(
        "title",
        w.GetWindowText(h),
        "PDF handle",
        any(Path(f.path) == doc for f in proc.open_files()),
        flush=True,
    )
    path = next(
        Path(m.path)
        for m in proc.memory_maps()
        if m.path.lower().endswith("pdfium.dll")
    )
    assert path.samefile(exe.with_name("pdfium.dll"))
    assert any(
        Path(f.path) == doc for f in proc.open_files()
    ) or doc.name in w.GetWindowText(h)
    print("packaged PDFium confirmed, PDF opened via system dialog", flush=True)
    # Verify persistence without relying on screen visibility. Only click
    # delete after confirming this process saved the sample in its test profile.
    db_path = app_data / "LexoraPDF" / "history.sqlite3"
    wait_until(db_path.exists)
    with closing(sqlite3.connect(db_path.as_uri() + "?mode=ro", uri=True)) as db:

        def history_paths():
            return [
                Path(path)
                for (path,) in db.execute(
                    "SELECT path FROM recent_files ORDER BY id DESC"
                )
            ]

        wait_until(lambda: history_paths() == [doc])
        width, height = [n / scale for n in w.GetClientRect(h)[2:]]
        history_x = 166 if width >= 1020 else 149 if width >= 810 else 109
        click(history_x, 58)
        time.sleep(0.65)
        top = 84 + max(18, (height - 113 - 498) / 2)
        right = min(width - 18, width / 2 + 355)
        click(right - 36, top + 93)
        wait_until(lambda: not history_paths())
        click(right - 36, top + 30)
        time.sleep(0.25)
        print("Release history saved and removed the PDF record", flush=True)
    click(130, 106)  # reveal bookmarks
    time.sleep(0.55)
    first = row_colors()
    click(34, 150)  # collapse the first chapter
    click(34, 150)  # expand
    click(110, 218)  # third bookmark
    w.PostMessage(h, c.WM_MOUSEMOVE, 0, a.MAKELONG(int(440 * scale), int(310 * scale)))
    time.sleep(0.5)
    third = row_colors()
    if first and third:
        print("bookmark rows before/after", first, third, flush=True)
        assert first[0] != first[1] and first == third[::-1]
    else:
        print(
            "SKIP release bookmark colors (no readable surface). Use window_smoke.py --bookmarks.",
            flush=True,
        )
    click(60, 106)  # thumbnails
    time.sleep(0.25)
    w.PostMessage(h, c.WM_KEYDOWN, c.VK_HOME, 1)
    w.PostMessage(h, c.WM_KEYUP, c.VK_HOME, 0xC0000001)
    time.sleep(0.25)
    # Exercise the shipped build as well. The driver builds assert the
    # individual result indices, rotations and selection rectangles.
    if width >= 1020:
        click(240, 58)  # search
        time.sleep(0.25)
        for ch in "screen":
            w.PostMessage(h, c.WM_CHAR, ord(ch), 1)
            time.sleep(0.035)
        time.sleep(1.8)
        click(width - 122, 101)  # previous result
        time.sleep(0.35)
        click(width - 321, 58)  # turn right
        time.sleep(0.35)
        click(width - 359, 58)  # turn left
        time.sleep(0.35)
        click(width - 82, 101)  # next result
        time.sleep(0.35)
        click(width - 29, 101)  # close find bar
        time.sleep(0.25)
        assert process.poll() is None and not user.IsHungAppWindow(h)
        print("Release window responsive after search/rotation inputs", flush=True)
    for key in [c.VK_NEXT] * 36 + [c.VK_END, c.VK_HOME]:
        w.PostMessage(h, c.WM_KEYDOWN, key, 1)
        w.PostMessage(h, c.WM_KEYUP, key, 0xC0000001)
        time.sleep(0.055)
    time.sleep(0.45)
    width = w.GetClientRect(h)[2] / scale
    for j in range(9):
        click(width - 178, 58)
    time.sleep(0.42)
    click(width - 223, 58)
    time.sleep(0.3)
    pos = w.ClientToScreen(h, (int(450 * scale), int(425 * scale)))
    for j in range(32):
        w.PostMessage(
            h,
            c.WM_MOUSEWHEEL,
            a.MAKELONG(0, (-1200) & 65535),
            a.MAKELONG(pos[0] & 65535, pos[1] & 65535),
        )
        time.sleep(0.055)
    time.sleep(0.6)
    print(
        "working set peak MiB",
        round(proc.memory_info().peak_wset / 1024**2, 2),
        flush=True,
    )
    assert (
        doc.stat().st_mtime_ns == before.st_mtime_ns
        and doc.stat().st_size == before.st_size
    )
finally:
    for dialog in owned():
        if w.GetClassName(dialog) == "#32770":
            w.PostMessage(dialog, c.WM_CLOSE, 0, 0)
    if h and w.IsWindow(h):
        w.PostMessage(h, c.WM_CLOSE, 0, 0)
    try:
        rc = process.wait(5)
        print("exit code", rc)
        assert rc == 0
    except subprocess.TimeoutExpired:
        process.kill()
        raise
