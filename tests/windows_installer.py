"""Exercise the shipped NSIS windows and installed reader using a disposable profile."""

import os
import shutil
import sqlite3
import subprocess
import tempfile
import time
import winreg
import zipfile
from contextlib import closing
from pathlib import Path

import psutil
import win32con as c
import win32gui as w
import win32process
from win32com.shell import shell, shellcon

ROOT = Path(__file__).resolve().parents[1]
SETUP = ROOT / "dist/LexoraPDF-x64-Setup.exe"
KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LexoraPDF"
MENU = (
    Path(shell.SHGetFolderPath(0, shellcon.CSIDL_PROGRAMS, None, 0)) / "LexoraPDF.lnk"
)


def registration():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, KEY) as key:
            return dict(
                winreg.EnumValue(key, i)[:2] for i in range(winreg.QueryInfoKey(key)[1])
            )
    except FileNotFoundError:
        return None


def wait_for(check, timeout=15):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        result = check()
        if result:
            return result
        time.sleep(0.1)
    raise TimeoutError(check)


def windows():
    handles = []
    w.EnumWindows(
        lambda h, _: handles.append(h) if w.IsWindowVisible(h) else None, None
    )
    return handles


def controls(dialog):
    items = {}

    def add(h, _):
        if w.IsWindowVisible(h) and w.GetWindowText(h):
            items[w.GetWindowText(h)] = h

    w.EnumChildWindows(dialog, add, None)
    return items


def click(dialog, button=c.IDOK):
    handle = w.GetDlgItem(dialog, button)
    assert w.IsWindowEnabled(handle)
    # Dispatch BN_CLICKED without changing the foreground window.
    w.PostMessage(dialog, c.WM_COMMAND, button, handle)


def install_interactively(folder, env):
    proc = subprocess.Popen(f'"{SETUP}" /D={folder}', env=env)
    try:
        dialog = wait_for(
            lambda: next(
                (
                    h
                    for h in windows()
                    if win32process.GetWindowThreadProcessId(h)[1] == proc.pid
                    and "选择安装位置" in controls(h)
                ),
                None,
            )
        )
        click(dialog)
        run = wait_for(
            lambda: next(
                (
                    h
                    for text, h in controls(dialog).items()
                    if text.startswith("运行 LexoraPDF")
                ),
                None,
            )
        )
        w.SendMessage(run, c.BM_SETCHECK, c.BST_UNCHECKED)
        click(dialog)
        assert proc.wait(10) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


def run_reader(app, env, pdf=None):
    title = f"{pdf.name} - LexoraPDF" if pdf else "LexoraPDF"
    proc = subprocess.Popen([app] + ([pdf] if pdf else []), env=env)
    try:
        window = wait_for(
            lambda: next(
                (
                    h
                    for h in windows()
                    if win32process.GetWindowThreadProcessId(h)[1] == proc.pid
                    and w.GetWindowText(h) == title
                ),
                None,
            )
        )
        time.sleep(0.6)
        if pdf:
            assert any(
                Path(m.path) == app.with_name("pdfium.dll")
                for m in psutil.Process(proc.pid).memory_maps()
            )
            busy = subprocess.run(f'"{SETUP}" /S /D={app.parent}', env=env, timeout=20)
            assert busy.returncode == 2 and proc.poll() is None
            print("In-use upgrade blocked without closing the reader", flush=True)
        w.PostMessage(window, c.WM_CLOSE, 0, 0)
        assert proc.wait(10) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


def uninstall(exe, env, clear):
    # NSIS runs a temporary copy of the uninstaller. Only touch the dialog
    # showing BOTH the test install location and the redirected profile.
    subprocess.Popen([exe], env=env).wait(15)
    data = Path(env["LOCALAPPDATA"]) / "LexoraPDF"

    def find_dialog():
        for h in windows():
            if "LexoraPDF" not in w.GetWindowText(h):
                continue
            items = controls(h)
            if str(data) in items and str(exe.parent) in items:
                return h

    dialog = wait_for(find_dialog)
    worker = psutil.Process(win32process.GetWindowThreadProcessId(dialog)[1])
    if not Path(worker.exe()).is_relative_to(env["TEMP"]):
        raise RuntimeError("卸载窗口不属于测试进程。")
    try:
        confirm(dialog, exe, data, clear)
        worker.wait(10)
    finally:
        if worker.is_running():
            worker.terminate()
            worker.wait(10)


def confirm(dialog, exe, data, clear):
    checkbox = next(h for text, h in controls(dialog).items() if "同时清除" in text)
    assert w.SendMessage(checkbox, c.BM_GETCHECK) == 0
    if clear:
        w.SendMessage(checkbox, c.BM_SETCHECK, c.BST_CHECKED)
        for answer in (c.IDNO, c.IDYES):
            click(dialog)
            prompt = wait_for(
                lambda: next(
                    (h for h in windows() if w.GetWindow(h, c.GW_OWNER) == dialog),
                    None,
                )
            )
            assert "永久清除" in " ".join(controls(prompt))
            click(prompt, answer)
            wait_for(lambda: not w.IsWindow(prompt))
            if answer == c.IDNO:
                assert exe.exists() and (data / "history.sqlite3").exists()
    else:
        click(dialog)
    wait_for(lambda: registration() is None and not exe.exists())
    wait_for(lambda: w.IsWindowEnabled(w.GetDlgItem(dialog, c.IDOK)))
    click(dialog)


def exercise(tmp):
    profile = tmp / "用户数据"
    profile.mkdir()
    env = dict(os.environ, LOCALAPPDATA=str(profile), TEMP=str(tmp), TMP=str(tmp))
    folder = tmp / "安装 目录"
    app = folder / "LexoraPDF.exe"
    remove = folder / "Uninstall.exe"
    data = profile / "LexoraPDF"
    db = data / "history.sqlite3"
    key = data / "credentials/key-0123456789abcdefghij.dpapi"

    def install(interactive=False):
        # NSIS requires an unquoted /D= path as the last parameter.
        if interactive:
            install_interactively(folder, env)
        else:
            subprocess.run(f'"{SETUP}" /S /D={folder}', check=True, env=env, timeout=30)
        info = registration()
        assert info["InstallLocation"] == str(folder)
        assert info["UninstallString"] == f'"{remove}"'
        assert MENU.is_file() and remove.is_file()
        with zipfile.ZipFile(ROOT / "dist/LexoraPDF-x64.zip") as package:
            for name in package.namelist():
                target = folder / Path(name).relative_to("LexoraPDF-x64")
                assert package.read(name) == target.read_bytes(), target
        print(
            "Installed", info["DisplayVersion"], "and verified ZIP payload", flush=True
        )

    if registration() is not None or MENU.exists():
        raise RuntimeError(
            "请使用未安装 LexoraPDF 且无同名开始菜单快捷方式的测试账户。"
        )
    try:
        install(interactive=True)
        run_reader(app, env, folder / "example.pdf")
        with closing(sqlite3.connect(db)) as conn:
            assert conn.execute("SELECT count(*) FROM recent_files").fetchone() == (1,)
        key.parent.mkdir(exist_ok=True)
        key.write_bytes(b"test-only")
        before = db.read_bytes()
        mine = folder / "我的文档.pdf"
        shutil.copyfile(folder / "example.pdf", mine)
        install()
        uninstall(remove, env, clear=False)
        assert db.read_bytes() == before and key.read_bytes() == b"test-only"
        assert list(folder.iterdir()) == [mine] and not MENU.exists()
        print(
            "Upgrade and default uninstall preserved data and personal PDF", flush=True
        )

        install()
        legacy = profile / "PDFReader/history.sqlite3"
        legacy.parent.mkdir()
        legacy.write_bytes(before)
        for suffix in ("-wal", "-shm", "-journal"):
            db.with_name(db.name + suffix).touch()
        uninstall(remove, env, clear=True)
        assert list(data.iterdir()) == [data / ".skip-legacy-import"]
        assert legacy.read_bytes() == before and not MENU.exists()
        assert list(folder.iterdir()) == [mine]
        assert mine.read_bytes() == (ROOT / "tests/fixtures/bookmarks.pdf").read_bytes()
        mine.unlink()
        install()
        run_reader(app, env)
        with closing(sqlite3.connect(db)) as conn:
            assert conn.execute("SELECT count(*) FROM recent_files").fetchone() == (0,)
        assert not (data / ".skip-legacy-import").exists()
        legacy.unlink()
        uninstall(remove, env, clear=True)
        assert not data.exists() and not MENU.exists() and not folder.exists()
        print("Confirmed cleanup, legacy isolation, clean restart and complete removal")
    finally:
        location = (registration() or {}).get("InstallLocation")
        if location == str(folder) and remove.exists():
            subprocess.run([remove, "/S"], env=env, timeout=15, check=True)
            wait_for(lambda: not remove.exists() and registration() is None)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
        exercise(Path(tmp))
