"""Windows 11 native preview smoke test. Requires a ui-test build. Never presses Print."""

import json
import os
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

import win32con
import win32gui
from window_smoke import EXE, FIXTURE, ROOT, TARGET


def wait_for(predicate):
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        if result := predicate():
            return result
        time.sleep(0.1)
    raise TimeoutError("Expected print preview state was not reached")


def preview_frame(doc):
    # The print UI belongs to Windows, not the reader process. Only target
    # the frame for the uniquely named copy of our own fixture.
    frames = []

    def visit(hwnd, _):
        if (
            win32gui.GetClassName(hwnd) == "ApplicationFrameWindow"
            and win32gui.IsWindowVisible(hwnd)
            and doc.name in win32gui.GetWindowText(hwnd)
        ):
            frames.append(hwnd)

    win32gui.EnumWindows(visit, None)
    return next(iter(frames), None)


def next_preview_page(frame):
    subprocess.run(
        [
            "powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
            """
            $ErrorActionPreference = 'Stop'
            Add-Type -AssemblyName UIAutomationClient
            $root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr][long]$env:PREVIEW_HWND)
            $nodes = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                [System.Windows.Automation.Condition]::TrueCondition)
            if (-not ($nodes | Where-Object { $_.Current.AutomationId -eq 'PreviewImage' -and -not $_.Current.IsOffscreen })) {
                throw 'Missing native preview image'
            }
            $next = $nodes | Where-Object { $_.Current.AutomationId -eq 'NextButton' } | Select-Object -First 1
            $next.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
            """,
        ],
        env=dict(os.environ, PREVIEW_HWND=str(frame)),
        creationflags=subprocess.CREATE_NO_WINDOW,
        check=True,
        timeout=15,
    )


def run(profile):
    doc = profile / f"{profile.name}.pdf"
    shutil.copyfile(FIXTURE, doc)
    log = profile / "print.log"
    env = dict(os.environ, LOCALAPPDATA=str(profile), GPUI_KIT_DRIVER="stdin")
    with log.open("wb") as out, subprocess.Popen(
        [str(EXE), str(doc)], cwd=ROOT, env=env, stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=out,
    ) as proc:
        def send(command):
            proc.stdin.write((command + "\n").encode())
            proc.stdin.flush()
            result = json.loads(proc.stdout.readline())
            assert result["ok"], result
            return result

        def trace():
            return log.read_text(encoding="utf8")

        def cancel():
            frame = preview_frame(doc)
            if frame:
                win32gui.PostMessage(frame, win32con.WM_CLOSE, 0, 0)

        try:
            wait_for(lambda: "first_bitmap_ms=" in trace())
            send("wait 300")
            send("click id:print")
            frame = wait_for(lambda: preview_frame(doc))
            wait_for(lambda: "preview_draw=1 Ok" in trace())
            next_preview_page(frame)
            wait_for(lambda: "preview_draw=2 Ok" in trace())
            cancel()
            wait_for(lambda: "print_result=cancelled" in trace())
            send("click id:next")
            send("key ctrl-r")
            send("wait 300")
            send("key ctrl-shift-p")
            wait_for(lambda: preview_frame(doc))
            wait_for(lambda: "preview_draw=2 Ok" in trace().split("print_result=cancelled")[1])
            cancel()
            wait_for(lambda: trace().count("print_result=cancelled") == 2)
            send("wait 300")
            assert not send("find id:print")["elements"][0]["disabled"]
            assert "print_pages=" not in trace()
        finally:
            cancel()
            try:
                proc.communicate(b"quit\n", timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                raise
        assert proc.returncode == 0


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="preview-", dir=TARGET) as temp:
        run(Path(temp))
    print("Native print preview, page navigation, cancel and reopen passed")
