"""Exercise the portable build with Win32 messages and read its own UIA tree."""

import os
import subprocess
import tempfile
import time

import win32api
import win32con as c
import win32gui

from windows_progress import EXE, PDF, ROOT, USER, window


def labels(hwnd):
    # Direct3D window pixels may be unavailable to PrintWindow. Read the
    # accessible names on this process's window, never the whole desktop.
    script = """
    $ErrorActionPreference = 'Stop'
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    Add-Type -AssemblyName UIAutomationClient
    $root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr][long]$env:READER_HWND)
    $nodes = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($node in $nodes) {
        $node.Current.Name
        if ($node.Current.Name -eq '划词翻译') {
            $toggle = $node.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
            $toggle.Current.ToggleState.ToString()
        }
    }
    """
    return subprocess.check_output(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
        encoding="utf-8-sig",
        env=dict(os.environ, READER_HWND=str(hwnd)),
        creationflags=subprocess.CREATE_NO_WINDOW,
        timeout=10,
    )


def check(profile):
    process = subprocess.Popen(
        [str(EXE), str(PDF)],
        cwd=EXE.parent,
        env=dict(os.environ, LOCALAPPDATA=profile),
    )
    hwnd = None
    try:
        hwnd = window(process.pid)
        time.sleep(1)
        scale = USER.GetDpiForWindow(hwnd) / 96
        width, height = [v / scale for v in win32gui.GetClientRect(hwnd)[2:]]
        assert width >= 1020 and height >= 620
        offset = (width - 1140) / 2

        def send(kind, x, y, buttons=0):
            point = win32api.MAKELONG(round((x + offset) * scale), round(y * scale))
            win32gui.PostMessage(hwnd, kind, buttons, point)
            time.sleep(0.05)

        def select_text():
            send(c.WM_MOUSEMOVE, 310, 371)
            send(c.WM_LBUTTONDOWN, 310, 371, c.MK_LBUTTON)
            send(c.WM_MOUSEMOVE, 700, 403, c.MK_LBUTTON)
            send(c.WM_LBUTTONUP, 700, 403)

        def toggle():
            # The toolbar is left-aligned, while the PDF is centered.
            x = 430 - offset
            send(c.WM_MOUSEMOVE, x, 58)
            send(c.WM_LBUTTONDOWN, x, 58, c.MK_LBUTTON)
            send(c.WM_LBUTTONUP, x, 58)

        labels(hwnd)  # activate the window's accessibility adapter
        select_text()
        time.sleep(0.35)
        selected = labels(hwnd).splitlines()
        assert "划词翻译" in selected and "Off" in selected, ascii(selected)
        assert not {"翻译", "复制", "模拟译文"}.intersection(selected)
        toggle()
        time.sleep(0.35)
        enabled = labels(hwnd).splitlines()
        assert "On" in enabled and "模拟译文" not in enabled, ascii(enabled)
        select_text()
        time.sleep(0.65)
        translated = labels(hwnd)
        for expected in (
            "模拟译文",
            "复制译文",
            "关闭译文",
            "一个页面由许多细小的设计决定构成。",
            "每行文字都为视线提供了落点。",
        ):
            assert expected in translated, ascii(translated)
        toggle()
        time.sleep(0.2)
        dismissed = labels(hwnd).splitlines()
        assert "Off" in dismissed and "模拟译文" not in dismissed, ascii(dismissed)
        select_text()
        time.sleep(0.4)
        assert "模拟译文" not in labels(hwnd)
        print(
            "Portable release: switch off/on/off, automatic popup, two translated lines OK, scale",
            scale,
        )
    finally:
        if hwnd and win32gui.IsWindow(hwnd):
            win32gui.PostMessage(hwnd, c.WM_CLOSE, 0, 0)
        try:
            assert process.wait(6) == 0
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            raise


if __name__ == "__main__":
    before = PDF.read_bytes(), PDF.stat().st_mtime_ns
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
        check(tmp)
    assert before == (PDF.read_bytes(), PDF.stat().st_mtime_ns)
