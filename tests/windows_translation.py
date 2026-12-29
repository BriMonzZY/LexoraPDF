"""Exercise the portable build with Win32 messages and read its own UIA tree."""

import argparse
from contextlib import closing
from getpass import getpass
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time

import win32api
import win32con as c
import win32gui

from windows_progress import EXE, PDF, USER, window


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
        if ($node.Current.Name -eq 'API Key' -and $node.Current.IsPassword) {
            'masked-password'
        }
        if ($node.Current.Name -in @('服务地址','模型名称')) {
            $value = $node.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
            $value.Current.Value
        }
        if ($node.Current.Name -eq '划词翻译') {
            $toggle = $node.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
            $toggle.Current.ToggleState.ToString()
        }
        if ($node.Current.Name -eq '记住密钥') {
            $remember = $node.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
            'remember-key ' + $remember.Current.ToggleState.ToString()
        }
        if ($node.Current.Name -eq '保存并开启') {
            $rect = $node.Current.BoundingRectangle
            'save-center ' + [int]($rect.X + $rect.Width / 2) + ' ' + [int]($rect.Y + $rect.Height / 2)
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


def check(profile, live):
    # Finish console input before launching the window so the terminal cannot
    # steal keyboard focus from its password field.
    key = getpass("DeepSeek API Key (one sample selection): ") if live else "local-dry-run"
    assert key and key.isascii() and key.isprintable()
    process = subprocess.Popen(
        [str(EXE), str(PDF)],
        cwd=EXE.parent,
        env=dict(os.environ, LOCALAPPDATA=profile),
        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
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
        assert "AI 翻译" not in selected
        toggle()
        time.sleep(0.35)
        for _ in range(4):
            dialog = labels(hwnd).splitlines()
            if "masked-password" in dialog:
                break
            time.sleep(0.3)
        for expected in ("翻译设置", "记住密钥", "16 px", "减小译文字号", "增大译文字号", "系统提示词", "恢复默认提示词", "保存并开启", "https://api.deepseek.com",
                         "deepseek-flash", "masked-password", "未配置密钥"):
            assert expected in dialog, (expected, ascii(dialog))

        # The default run tests the portable build without making any requests.
        # Live mode reads only from a non-echoing console. Never pass a key in
        # command-line arguments, clipboard, environment, test logs, or a file.
        # UIA HasKeyboardFocus also depends on whether some other application
        # is in front. Probe the actual target with a harmless character and
        # verify only the password field's state changes before entering a key.
        win32gui.PostMessage(hwnd, c.WM_CHAR, ord("x"), 1)
        time.sleep(0.2)
        probe = labels(hwnd).splitlines()
        assert "已输入 · 待提交" in probe and "https://api.deepseek.com" in probe and "deepseek-flash" in probe
        flags = 1 | (win32api.MapVirtualKey(c.VK_BACK, 0) << 16)
        win32gui.PostMessage(hwnd, c.WM_KEYDOWN, c.VK_BACK, flags)
        win32gui.PostMessage(hwnd, c.WM_KEYUP, c.VK_BACK, 0xC0000000 | flags)
        time.sleep(0.2)
        assert "未配置密钥" in labels(hwnd)
        for ch in key:
            win32gui.PostMessage(hwnd, c.WM_CHAR, ord(ch), 1)
        time.sleep(0.3)
        status = labels(hwnd)
        assert key not in status and "已输入" in status and "remember-key Off" in status
        # Follow the actual button bounds even if the settings dialog changes height.
        center = next(line for line in status.splitlines() if line.startswith("save-center "))
        x, y = win32gui.ScreenToClient(hwnd, tuple(map(int, center.split()[1:])))
        x, y = x / scale - offset, y / scale
        send(c.WM_MOUSEMOVE, x, y)
        send(c.WM_LBUTTONDOWN, x, y, c.MK_LBUTTON)
        send(c.WM_LBUTTONUP, x, y)
        time.sleep(0.5)
        enabled = labels(hwnd).splitlines()
        assert "On" in enabled and "AI 翻译" not in enabled and "保存并开启" not in enabled
        if live:
            start = time.monotonic()
            select_text()
            for _ in range(48):
                time.sleep(0.45)
                translated = labels(hwnd)
                if "复制译文" in translated or "重试" in translated:
                    break
            assert key not in translated
            if "复制译文" not in translated:
                # Only show fixed application messages, never raw provider errors.
                failure = [line for line in translated.splitlines() if line.endswith("。")]
                raise RuntimeError(ascii(failure))
            assert "AI 翻译" in translated and "关闭译文" in translated
            chinese = [s for s in translated.splitlines() if sum("\u4e00" <= ch <= "\u9fff" for ch in s) >= 8]
            assert chinese and "模拟译文" not in translated
            print("Live DeepSeek selection OK, UI observed in", round(time.monotonic() - start, 2),
                  "s, Chinese characters:", sum(map(len, chinese)))
        toggle()
        time.sleep(0.2)
        dismissed = labels(hwnd).splitlines()
        assert "Off" in dismissed and "AI 翻译" not in dismissed
        select_text()
        time.sleep(0.4)
        assert "AI 翻译" not in labels(hwnd)
        directory = Path(profile) / "LexoraPDF"
        with closing(sqlite3.connect(directory / "history.sqlite3")) as db:
            assert db.execute("SELECT base_url,model,credential_ref FROM profiles").fetchone() == (
                "https://api.deepseek.com", "deepseek-flash", None
            )
        assert not (directory / "credentials").exists()
        for path in directory.rglob("*"):
            if path.is_file():
                data = path.read_bytes()
                assert key.encode() not in data and key.encode("utf-16-le") not in data
        print("Portable release: settings, masked session key, switch off/on/off OK, scale", scale)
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
    parser = argparse.ArgumentParser()
    parser.add_argument("--live", action="store_true", help="send the example selection to DeepSeek (may incur fees)")
    args = parser.parse_args()
    before = PDF.read_bytes(), PDF.stat().st_mtime_ns
    with tempfile.TemporaryDirectory() as tmp:
        check(tmp, args.live)
    assert before == (PDF.read_bytes(), PDF.stat().st_mtime_ns)
