"""Run a complete self-update and restart against local TLS, using only temporary copies."""

import hashlib
import io
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import zipfile

import win32api

from chat_fixture import local_chat
from window_smoke import BOOKMARKS, EXE, ROOT, TARGET


def test_package(current, newer):
    # Keep the GPUI driver in both copies. Change only the ProductVersion string
    # in the test ZIP, leaving the build output and the published version alone.
    image = EXE.read_bytes()
    old = f"ProductVersion\0{current}\0".encode("utf-16-le")
    new = f"ProductVersion\0{newer}\0".encode("utf-16-le")
    assert len(old) == len(new) and image.count(old) == 1
    image = image.replace(old, new)
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as archive:
        archive.writestr("LexoraPDF-x64/LexoraPDF.exe", image)
        archive.write(EXE.with_name("pdfium.dll"), "LexoraPDF-x64/pdfium.dll")
        archive.writestr("LexoraPDF-x64/example.pdf", b"must not replace the open PDF")
        archive.writestr("../outside.txt", b"must not be extracted")
    return data.getvalue(), hashlib.sha256(image).digest()


def check(folder, service):
    install = folder / "临时 阅读器"
    install.mkdir()
    exe = install / EXE.name
    dll = install / "pdfium.dll"
    doc = install / "example.pdf"
    shutil.copyfile(EXE, exe)
    shutil.copyfile(EXE.with_name(dll.name), dll)
    shutil.copyfile(BOOKMARKS, doc)
    original_dll = dll.stat().st_ino
    version = win32api.GetFileVersionInfo(str(exe), r"\StringFileInfo\040904B0\ProductVersion")
    newer = str(int(version[0]) + 1) + version[1:]
    service.package, expected = test_package(version, newer)
    asset = {
        "id": 42, "name": f"LexoraPDF_{newer}_x64.zip", "size": len(service.package),
        "digest": "sha256:" + hashlib.sha256(service.package).hexdigest(),
    }
    release = {"tag_name": "v" + newer, "draft": False, "prerelease": False, "assets": [asset]}
    service.releases = [
        (200, {**release, "tag_name": "v99.99.99", "assets": [{**asset, "name": "LexoraPDF-x64.zip"}]}),
        (200, release),
    ]
    env = dict(
        os.environ, GPUI_KIT_DRIVER="stdin", LOCALAPPDATA=str(folder / "profile"),
        LEXORA_TEST_UPDATE_PORT=str(service.server_port), **service.env,
    )
    trace = TARGET / "update-restart.log"
    with (
        trace.open("wb") as log,
        subprocess.Popen(
            [exe, doc], cwd=ROOT, env=env, stdin=subprocess.PIPE, stdout=log, stderr=log,
        ) as proc,
    ):
        try:
            proc.stdin.write(
                b"wait 1000\nkey pagedown\nwait 350\nclick id:settings\nclick id:check-updates\n"
            )
            # Even a ZIP with the right digest must match the release's version.
            deadline = time.monotonic() + 30
            while "版本不匹配" not in trace.read_text(encoding="utf8"):
                if time.monotonic() > deadline or proc.poll() is not None:
                    raise AssertionError(trace.read_text(encoding="utf8")[-1500:])
                proc.stdin.write(b"find id:update-status\n")
                proc.stdin.flush()
                time.sleep(0.25)
            assert exe.stat().st_size == EXE.stat().st_size and dll.stat().st_ino == original_dll
            assert not list(install.glob(".lexora-update*"))
            proc.stdin.write(b"click id:check-updates\n")
            proc.stdin.flush()
            assert proc.wait(timeout=30) == 0
            # The relaunched driver inherits the same input pipe.
            proc.stdin.write(b"wait 1200\nwindows\nquit\n")
            proc.stdin.close()
        except subprocess.TimeoutExpired:
            proc.stdin.write(b"find id:update-status\nquit\n")
            proc.stdin.close()
            proc.wait(timeout=10)
            raise AssertionError(trace.read_text(encoding="utf8")[-1500:]) from None

    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        text = trace.read_text(encoding="utf8")
        if text.count("first_bitmap_ms=") >= 2 and not list(install.glob(".lexora-update*")):
            break
        time.sleep(0.1)
    assert text.count("first_bitmap_ms=") >= 2 and "restored page=2 " in text, text[-1500:]
    assert not list(install.glob(".lexora-update*"))
    assert hashlib.sha256(exe.read_bytes()).digest() == expected
    assert dll.stat().st_ino != original_dll and dll.read_bytes() == EXE.with_name(dll.name).read_bytes()
    assert doc.read_bytes() == BOOKMARKS.read_bytes() and not (install / "outside.txt").exists()
    assert len(service.update_calls) == 4 and not any(call[1] for call in service.update_calls)
    # Wait for the restarted reader to consume quit and release its image.
    while time.monotonic() < deadline:
        try:
            with exe.open("r+b"):
                break
        except PermissionError:
            time.sleep(0.1)
    print("PASS: verified ZIP, in-place EXE/DLL replacement, restart, page restore and cleanup")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=TARGET) as temp, local_chat() as mock:
        check(Path(temp), mock)
