"""Drive a GPUI/D3D window built with ui-test. No global input injection."""

import argparse
import hashlib
import json
import os
import re
import sqlite3
import subprocess
import sys
import tempfile
import time
from contextlib import closing
from pathlib import Path

import psutil

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target"
EXE = TARGET / "debug" / "LexoraPDF.exe"
FIXTURE = ROOT / "tests" / "fixtures" / "reader.pdf"
BOOKMARKS = FIXTURE.with_name("bookmarks.pdf")


def run(name, doc, commands, *, user_dir=None, expect_pdf=True, options=None):
    # Only scenarios that explicitly share a profile should resume an earlier run.
    if user_dir is None:
        with tempfile.TemporaryDirectory(dir=TARGET) as tmp:
            return run(
                name,
                doc,
                commands,
                user_dir=Path(tmp),
                expect_pdf=expect_pdf,
                options=options,
            )
    env = dict(
        os.environ,
        GPUI_KIT_DRIVER="stdin",
        GPUI_KIT_DRIVER_SIZE="1140x800",
        LOCALAPPDATA=str(user_dir),
    )
    env.update(options or {})
    script = ["wait 850", "windows", *commands, "wait 200", "quit"]
    log = TARGET / (name + ".log")
    with (
        log.with_suffix(".jsonl").open("w+b") as output,
        log.open("wb") as err,
        subprocess.Popen(
            [str(EXE)] + ([str(doc)] if doc else []),
            cwd=ROOT,
            stdin=subprocess.PIPE,
            stdout=output,
            stderr=err,
            env=env,
        ) as proc,
    ):
        task = psutil.Process(proc.pid)
        proc.stdin.write(("\n".join(script) + "\n").encode())
        proc.stdin.close()
        peak = 0
        deadline = time.monotonic() + 50
        while proc.poll() is None:
            try:
                peak = max(peak, task.memory_info().peak_wset)
            except psutil.NoSuchProcess:
                break
            if time.monotonic() > deadline:
                proc.kill()
                raise TimeoutError(name)
            time.sleep(0.04)
        output.seek(0)
        replies = [json.loads(row) for row in output if row.strip()]
        exit_code = proc.wait()
        assert all(r["ok"] for r in replies), [r for r in replies if not r["ok"]]
        assert exit_code == 0, log.read_text(encoding="utf8")[-1200:]
        assert len(replies) == len(script), (len(replies), len(script))
    trace = log.read_text(encoding="utf8")
    if not expect_pdf:
        assert "first_bitmap_ms=" not in trace
        return trace
    assert "first_bitmap_ms=" in trace, trace[-700:]
    results = [int(x) for x in re.findall(r"peak=(\d+)", trace)]
    drops = [int(x) for x in re.findall(r"released=(\d+)", trace)]
    assert max(results) <= 128 * 1024**2
    print(
        f"{name}   first bitmap {re.search(r'first_bitmap_ms=([0-9]+)', trace)[1]} ms   "
        f"bitmap cache peak {max(results) / 1024**2:.2f} MiB   "
        f"process peak {peak / 1024**2:.2f} MiB   released {max(drops)} images"
    )
    return trace


def smoke():
    page_menu()
    trace = run(
        "pointer",
        FIXTURE,
        [
            "move 310 371", "wait 100",  # first A
            "move 310 389", "wait 100",  # between two lines
            "move 323 371", "wait 100",  # space between A and page
            "move 310 371", "wait 100",
            "scroll 310 371 0 -18", "wait 100",  # same pointer, paper moved
            "key home", "wait 120",
            "down 840 371", "wait 100",  # right margin
            "move 310 251", "wait 120",  # pan 120 px, now over the A
            "up 310 251", "wait 100",
            "down 310 251 middle", "wait 100",  # pan from selectable text
            "move 840 251", "wait 100",
            "up 840 251 middle", "wait 100",
            "click 364 239 count=2", "wait 150",  # above the e in page
            "drag 302 251 to 820 251 duration=200",  # just left of A into the margin
            "wait 200",
        ],
        options={"LEXORA_TEST_CURSOR": "1"},
    )
    assert "paper_cursor=IBeam at=310,371 scroll_y=0" in trace
    assert "paper_cursor=Arrow at=310,389 scroll_y=0" in trace
    assert "paper_cursor=IBeam at=323,371 scroll_y=0" in trace
    assert "paper_cursor=Arrow at=310,371 scroll_y=18" in trace
    pan, released, rest = trace.partition("paper_cursor=IBeam at=310,251 scroll_y=120")
    assert "paper_cursor=ClosedHand at=840,371 scroll_y=0" in pan
    assert released and "paper_cursor=ClosedHand at=310,251 scroll_y=120" in pan
    middle, released, selection = rest.partition("paper_cursor=Arrow at=840,251 scroll_y=120")
    assert "paper_cursor=ClosedHand at=310,251 scroll_y=120" in middle
    assert released and "paper_cursor=ClosedHand at=840,251 scroll_y=120" in middle
    assert "selected=" not in pan + middle
    assert "selected=4 rects=1" in selection and "selected=40 rects=1" in selection
    assert "ClosedHand" not in selection
    assert "paper_cursor=Arrow at=820,251 scroll_y=120" in selection
    if sys.platform == "win32":
        assert re.findall(r"native_cursor=(\w+)", trace) == [
            "ClosedHand", "IBeam", "ClosedHand", "Arrow"
        ]

    trace = run(
        "drag-preview",
        FIXTURE,
        [
            "down 310 371",
            "move 364 371", "wait 100",
            "move 365 371", "wait 100",  # still on the same e
            "move 398 403", "wait 100",
            "move 820 403", "wait 100",  # margin
            "up 820 403", "key ctrl-c", "wait 200",
        ],
        options={"LEXORA_TEST_SELECTION": "1", "LEXORA_TEST_CLIPBOARD": "1"},
    )
    previews, dispatched, rest = trace.partition("selection_dispatch=")
    inputs = re.findall(r"selection_input=(\d+)", previews)
    painted = re.findall(r"selection_paint=(\d+) elapsed_us=\d+", previews)
    assert len(inputs) == 3 and list(dict.fromkeys(painted)) == inputs, trace
    assert dispatched and rest.splitlines()[0] == inputs[-1] and dispatched not in rest
    assert "selected=82 rects=2" in rest and "clipboard_chars=82" in rest

    trace = run(
        "drag-copy",
        FIXTURE,
        [
            "down 310 371", "move 820 371", "wait 100",
            "key ctrl-c", "wait 150",  # request exact text while still dragging
            "move 398 403", "wait 100", "up 398 403", "key ctrl-c", "wait 150",
            "down 310 371", "move 820 403", "wait 100",
            "key escape", "up 820 403", "key ctrl-c", "wait 150",
        ],
        options={"LEXORA_TEST_SELECTION": "1", "LEXORA_TEST_CLIPBOARD": "1"},
    )
    assert re.findall(r"clipboard_chars=(\d+)", trace) == ["40", "53"], trace
    assert trace.count("selection_dispatch=") == 2, trace

    trace = run(
        "interaction",
        FIXTURE,
        [
            "find id:reader-status",
            "drag 310 371 to 398 403 duration=220",
            "wait 350",
            "find id:reader-status",
            "find id:open", "find id:print", "find id:pages",
            "screenshot target/selection.png",
            # Keep Ctrl down across the wheel event in the in-process driver.
            "down 410 370 right mods=ctrl",
            "scroll 410 370 0 90",
            "up 410 370 right",
            "wait 400",
            "screenshot target/wheel.png",
            "key ctrl-0",
            "key home",
            "wait 250",
            "key escape",
            "click id:next",
            "wait 180",
            "drag 355 337 to 492 379 duration=160",
            "wait 250",
            "screenshot target/chinese.png",
            "click 962 58",
            "wait 300",
            "screenshot target/zoom.png",
            "scroll 700 490 0 -460",
            "wait 250",
            "screenshot target/scroll.png",
            "key ctrl-g",
            "wait 150",
            "type 3",
            "key enter",
            "wait 220",
            "click 1031 58",
            "wait 250",
            "click id:pages",  # toggle the sidebar
            "resize 750 560",
            "wait 400",
            "find id:open", "find id:print", "find id:pages",
            "screenshot target/narrow.png",
            "key ctrl-w",
            "wait 200",
            "find id:print",
            "find id:title-bar", "find id:title-icon",
            "find id:minimize", "find id:maximize", "find id:close",
            "find id:reader-status",
            "screenshot target/welcome.png",
        ],
    )
    assert "selected=53 rects=2" in trace and "selected=20 rects=2" in trace
    widths = [int(x) for x in re.findall(r"page=1 width=(\d+)", trace)]
    assert any(1.18 < w / widths[0] < 1.21 for w in widths)
    assert "page=4 " in trace
    replies = (TARGET / "interaction.jsonl").read_text(encoding="utf8").splitlines()
    reading, selected, *controls, minimize, maximize, close, welcome = [
        r["elements"] for r in map(json.loads, replies) if "elements" in r
    ]
    assert reading[0]["label"] == "第 1 页，共 4 页" and not reading[0]["value"]
    assert selected[0]["value"] == "已选择 53 个字符"
    assert not welcome
    elements = [match[0] for match in controls]
    for left, printer, right in (elements[:3], elements[3:6]):
        assert printer["visible"] and printer["label"] == "打印"
        assert bool(printer["disabled"]) == (sys.platform != "win32")
        a, b, c = (item["bounds"] for item in (left, printer, right))
        assert a["y"] == b["y"] == c["y"]
        assert a["x"] + a["width"] <= b["x"] < b["x"] + b["width"] <= c["x"]
    assert elements[6]["disabled"]  # no document on the welcome screen
    title, mark = (item["bounds"] for item in elements[7:])
    # The 24 px icon slot starts 16 px from the left, centered in the title bar.
    assert abs(title["height"] - 48) < 1
    assert abs(mark["x"] + mark["width"] / 2 - 28) < 1
    assert abs(mark["y"] + mark["height"] / 2 - title["height"] / 2) < 1
    assert title["height"] <= elements[6]["bounds"]["y"]
    if sys.platform == "win32":
        right = title["x"] + title["width"]
        for (button,) in (close, maximize, minimize):
            bounds = button["bounds"]
            assert button["visible"] and button["role"] == "button"
            assert abs(bounds["y"] - title["y"]) < 1
            assert abs(bounds["width"] - 34) < 1
            assert abs(bounds["height"] - 32) < 1
            assert abs(bounds["x"] + bounds["width"] - right) < 1
            right = bounds["x"]


def page_menu():
    menu = "find role:menu"
    open_menu = "click 580 365 right"
    items = "find role:menuitem"
    trace = run(
        "page-menu",
        FIXTURE,
        [
            "click 90 220 right", menu,  # thumbnail
            "click 220 320 right", menu,  # canvas beside the paper
            "click 600 65 right", menu,  # toolbar
            open_menu, items, "key escape",
            "drag 310 371 to 398 403 duration=220", "wait 200",
            "click 310 371 right", menu, "key escape", menu,
            "click 1050 740 right", menu,  # near the bottom right corner
            "click 540 440", menu,
            open_menu, items, "screenshot target/page-menu.png",
            "click label:放大", "wait 650", "find id:reader-status",
            open_menu, "click label:复制", menu, "find id:reader-status",
            "key escape", open_menu, items, "key escape",
            open_menu, "click label:缩小", "wait 650",
            open_menu, "click label:适应页面高度", "wait 300",
            open_menu, "find label:适应页面高度", "key escape",
            "scroll 600 400 0 -200", "click 600 560 right", menu,  # page gap
            "click 600 650 right", "click label:适应页面高度", "wait 300",
            "find id:reader-status",  # the second page was only partially visible
            open_menu, "click label:适应页面宽度", "wait 300",
            open_menu, "find label:适应页面宽度", "key escape",
        ],
        options={"LEXORA_TEST_CLIPBOARD": "1"},
    )
    replies = (TARGET / "page-menu.jsonl").read_text(encoding="utf8").splitlines()
    (
        thumbnail, margin, toolbar, plain, opened, escaped, corner, dismissed,
        selection_items, selected, closed, copied, cleared, height, gap, second, width,
    ) = [
        r["elements"] for r in map(json.loads, replies) if "elements" in r
    ]
    assert not any((thumbnail, margin, toolbar, escaped, dismissed, closed, gap))
    assert len(opened) == len(corner) == 1
    edge = corner[0]["bounds"]
    assert edge["x"] + edge["width"] <= 1140 and edge["y"] + edge["height"] <= 800
    zoom_items = ["放大", "缩小", "适应页面高度", "适应页面宽度"]
    assert [item["label"] for item in plain] == [item["label"] for item in cleared] == zoom_items
    assert [item["label"] for item in selection_items] == ["复制", *zoom_items]
    assert selected[0]["value"] == "已选择 53 个字符"
    assert copied[0]["value"] == "已复制到剪贴板"
    assert re.findall(r"clipboard_chars=(\d+)", trace) == ["53"]
    assert "zoom=Scale(1.2)" in trace and "zoom=Scale(1.0)" in trace
    assert height[0]["checked"] and width[0]["checked"]
    assert second[0]["label"] == "第 2 页，共 4 页"


def translation():
    from chat_fixture import MODEL, TOKEN, assert_request, local_chat

    def scenario(name, doc, commands, *, slow_first=False, reply=None, **options):
        before = doc.read_bytes(), doc.stat().st_mtime_ns
        with local_chat(slow_first=slow_first, reply=reply) as server:
            trace = run(
                name, doc,
                [
                    "click id:settings", "click id:translation-settings",
                    "click id:base-url", "key ctrl-a", f"type {server.base_url}/",
                    "click id:model", "key ctrl-a", f"type {MODEL}",
                    "click id:api-key", f"type {TOKEN}",
                    "click id:save-settings", "wait 250",
                    *commands,
                ],
                options={"LEXORA_TEST_CLIPBOARD": "1", **server.env, **options},
            )
            assert len(server.calls) == trace.count("translation_request="), name
            for request in server.calls:
                assert_request(request)
            if name == "translation":
                assert len(server.calls) == 1
                assert assert_request(server.calls[0]).splitlines() == [
                    "A page is a sequence of small decisions.",
                    "Each line gives the eye a place to land.",
                ]
        assert before == (doc.read_bytes(), doc.stat().st_mtime_ns)
        replies = [
            json.loads(line)
            for line in (TARGET / f"{name}.jsonl")
            .read_text(encoding="utf8")
            .splitlines()
        ]
        if "LEXORA_TEST_SCALE" in options:
            assert {r["scale"] for r in replies if "scale" in r} == {
                float(options["LEXORA_TEST_SCALE"])
            }
        return trace, [r["elements"] for r in replies if "elements" in r]

    trace, found = scenario(
        "translation",
        BOOKMARKS,
        [
            "find id:auto-translate",
            "click id:auto-translate",
            "find id:auto-translate",
            "drag 310 371 to 700 403",
            "wait 400",
            "find id:translation-popup",
            "find id:translate",
            "screenshot target/translation-off.png",
            "key ctrl-c",
            "click id:auto-translate",
            "wait 350",
            "find id:translation-popup",
            "down 310 371",
            "move 700 403",
            "wait 350",
            "find id:translation-popup",
            "up 700 403",
            "wait 500",
            "find id:translation-text",
            "screenshot target/translation.png",
            # Select the first four characters, then drag backwards across
            # the newline from after 每行文字 to after 一.
            "drag 485 489 to 548 489", "key ctrl-c",
            # Copy from the PDF menu while the translation has its own selection.
            "click 320 371 right", "click label:复制",
            "drag 548 513 to 500 489", "key ctrl-c",
            "click id:copy-translation",
            "find id:copy-translation",
            "key ctrl-c",
            "click id:dismiss-translation",
            "wait 300",
            "find id:translation-popup",
            "drag 310 371 to 700 403",
            "wait 180",
            "find id:translation-text",
            "drag 485 489 to 548 489",
            "key escape",
            "find id:translation-popup",
            "key ctrl-c",
            "key escape",
            "drag 310 520 to 520 520",
            "wait 350",
            "find id:translation-popup",
            "find id:auto-translate",
        ],
    )
    assert [len(m) for m in found] == [1, 1, 0, 0, 0, 0, 1, 1, 0, 1, 0, 0, 1], found
    assert found[0][0]["label"] == "划词翻译"
    assert found[0][0]["checked"] is True
    assert found[1][0]["checked"] is False and found[-1][0]["checked"] is True
    assert (
        found[6][0]["label"]
        == found[9][0]["label"]
        == "一个页面由许多细小的设计决定构成。\n每行文字都为视线提供了落点。"
    )
    assert found[7][0]["label"] == "已复制"
    assert (
        trace.count("translation_request=") == trace.count("translation_cache_hit") == 1
    )
    assert re.findall(r"clipboard_chars=(\d+)", trace) == [
        "82", "4", "82", "21", "32", "82", "82"
    ]

    trace, found = scenario(
        "translation-order",
        FIXTURE,
        [
            "drag 310 371 to 700 403",
            "wait 150",
            "find id:translation-text",
            "click 345 371 count=2",
            "wait 480",
            "find id:translation-text",
            "wait 1500",
            "find id:translation-text",
            "screenshot target/translation-latest.png",
            "click 865 320",
            "find id:translation-popup",
            "drag 310 371 to 700 403",
            "wait 80",
            "find id:translation-text",
            "click id:auto-translate",
            "wait 400",
            "find id:translation-popup",
            "key ctrl-c",
            "click id:auto-translate",
            "wait 350",
            "find id:translation-popup",
            "drag 310 371 to 700 403",
            "wait 80",
            "key ctrl-w",
            "wait 450",
            "find id:translation-popup",
        ],
        slow_first=True,
    )
    assert [len(m) for m in found] == [1, 1, 1, 0, 1, 0, 0, 0], found
    assert "正在" in found[0][0]["label"] and "正在" in found[4][0]["label"]
    assert found[1][0]["label"] == found[2][0]["label"] == "页面"
    assert re.findall(r"translation_reply=(\d+) accepted=(\w+)", trace) == [
        ("2", "true"),
        ("1", "false"),
        ("3", "false"),
    ], trace
    assert trace.count("translation_request=") == 4
    assert "clipboard_chars=82" in trace

    for scale in ("1", "1.5"):
        name = "translation-scale-" + scale.replace(".", "")
        trace, found = scenario(
            name,
            FIXTURE,
            [
                "key home",
                "wait 180",
                "drag 398 403 to 310 371",
                "wait 520",
                "find id:translation-popup",
                f"screenshot target/{name}.png",
                "key down",
                "wait 150",
                "find id:translation-popup",
                "key ctrl-=",
                "wait 300",
                "find id:translation-popup",
                "key pagedown",
                "wait 200",
                "find id:translation-popup",
                "key pageup",
                "wait 200",
                "find id:translation-popup",
                "key ctrl-0",
                "key home",
                "key escape",
                "key escape",
                "key ctrl-r",
                "wait 450",
                "drag 906 169 to 874 257",
                "wait 420",
                "find id:translation-popup",
                "screenshot target/translation-rotated.png",
            ],
            LEXORA_TEST_SCALE=scale,
        )
        assert [len(m) for m in found] == [1, 1, 1, 0, 1, 1], found
        assert found[0][0]["bounds"]["y"] < 370
        assert abs(found[0][0]["bounds"]["y"] - found[1][0]["bounds"]["y"] - 48) < 1
        assert found[2][0]["bounds"] != found[1][0]["bounds"]
        assert f"page=1 width={int(816 * float(scale))} " in trace, trace
        assert "selected=53 rects=2" in trace
        assert "translation_cache_hit" in trace

    trace, found = scenario(
        "translation-columns",
        FIXTURE.with_name("columns.pdf"),
        [
            "drag 352 331 to 580 376",
            "wait 450",
            "find id:translation-text",
            "screenshot target/translation-columns.png",
            "key escape",
            "key escape",
            "drag 352 331 to 883 415",
            "wait 450",
            "find id:translation-popup",
            "find id:translation-text",
            "scroll 820 563 0 -90",
            "wait 300",
            "find id:translation-popup",
            "find id:translation-text",
            "key escape",
            "key escape",
            "drag 675 331 to 883 376",
            "wait 450",
            "find id:translation-text",
            "resize 650 430",
            "wait 250",
            "key ctrl-2",
            "key home",
            "wait 350",
            "find id:translation-popup",
            "screenshot target/translation-small.png",
            "click id:auto-translate",
            "find id:translation-popup",
        ],
    )
    assert found[0][0]["label"] == "仅限左栏。\n请将这几行保留在一起。", found
    assert found[2][0]["label"].splitlines() == [
        "仅限左栏。",
        "请将这几行保留在一起。",
        "从上到下阅读。",
        "仅限右栏。",
        "本栏有独立的阅读顺序。",
        "另起一段。",
    ], found
    assert found[1][0]["bounds"] == found[3][0]["bounds"], found
    assert found[2][0]["bounds"] == found[4][0]["bounds"], found
    assert found[1][0]["bounds"]["height"] >= 6 * 24 + 64
    assert found[5][0]["label"] == "仅限右栏。\n本栏有独立的阅读顺序。", found
    r = found[6][0]["bounds"]
    assert r["x"] >= 170 and r["x"] + r["width"] <= 638
    assert r["y"] >= 84 and r["y"] + r["height"] <= 401
    assert not found[7]

    def bottom(rect):
        return rect["y"] + rect["height"]

    inspect = ["find id:translation-popup", "find id:translation-text"]
    popup = "find id:translation-popup"
    trace, found = scenario(
        "translation-move",
        BOOKMARKS,
        [
            "drag 310 371 to 700 403", "wait 550",
            popup, "find id:translation-title",
            "drag id:translation-title to 805 356 duration=300", popup,
            "move 350 530", "wait 200", popup,
            "screenshot target/translation-move.png",
            "click id:copy-translation", "find id:copy-translation", popup,
            "drag id:resize-bottom-right to 1090 511 duration=240", popup,
            "drag id:translation-title to 50 45 duration=250", popup,
            "click id:resize-bottom-right count=2", "wait 150", popup,
            "drag id:translation-title to 540 240 duration=200", popup,
            "click id:dismiss-translation", popup, "key ctrl-c",
            "drag 310 371 to 700 403", "wait 250", popup,
        ],
    )
    assert found[4][0]["label"] == "已复制" and not found[10]
    (
        auto, title, moved, released, _, copied, resized, corner, reset, above, _, reopened,
    ) = [m[0]["bounds"] if m else None for m in found]
    assert abs(moved["x"] - auto["x"] - (805 - title["x"] - title["width"] / 2)) < 1
    assert abs(moved["y"] - auto["y"] - (356 - title["y"] - title["height"] / 2)) < 1
    assert moved == released == copied and auto == reset == reopened
    assert moved["x"] > 670 and bottom(above) < 355
    assert resized["width"] > moved["width"] and resized["height"] > moved["height"]
    assert abs(corner["x"] - 184) < 2 and abs(corner["y"] - 98) < 2
    for axis in ("width", "height"):
        assert abs(moved[axis] - auto[axis]) < 1 and abs(corner[axis] - resized[axis]) < 1
    assert trace.count("translation_request=") == trace.count("translation_cache_hit") == 1
    assert re.findall(r"clipboard_chars=(\d+)", trace) == ["32", "82"]

    trace, found = scenario(
        "translation-resize",
        FIXTURE.with_name("columns.pdf"),
        [
            "drag 352 331 to 883 415", "wait 550", *inspect,
            "drag id:resize-bottom-right to 1095 576 duration=300", *inspect,
            "scroll 820 543 0 -200", "wait 300", *inspect,
            "drag 706 563 to 753 563", "key ctrl-c",  # 另起一 on the scrolled last line
            "click id:resize-bottom-right count=2", "wait 200", *inspect,
            "drag id:resize-top-left to 590 370 duration=240",
            "find id:translation-popup",
            "drag id:resize-right to 1088 519 duration=200",
            "find id:translation-popup",
            "key escape", "key escape",
            "drag 352 331 to 883 415", "wait 250", *inspect,
        ],
    )
    (
        auto, full, shrunk, clipped, fixed, scrolled, restored, reset_text,
        expanded, wider, reselected, new_text,
    ) = [m[0]["bounds"] for m in found]
    assert shrunk["width"] > auto["width"] and shrunk["height"] < auto["height"]
    assert bottom(clipped) > bottom(shrunk) and shrunk == fixed
    assert scrolled["y"] < clipped["y"] and bottom(scrolled) <= bottom(fixed) - 9
    assert auto == restored == reselected and full == reset_text == new_text
    assert expanded["x"] < auto["x"] and expanded["y"] < auto["y"]
    assert abs(bottom(expanded) - bottom(auto)) < 1
    assert abs(expanded["x"] + expanded["width"] - auto["x"] - auto["width"]) < 1
    assert wider["width"] > expanded["width"] and wider["height"] == expanded["height"]
    assert trace.count("translation_request=") == trace.count("translation_cache_hit") == 1
    assert re.findall(r"clipboard_chars=(\d+)", trace) == ["3"]

    paragraph = (
        "一个页面由许多细小的设计决定构成。读者在屏幕上阅读长文时，每读完一行，"
        "视线都需要回到下一行的开头。行长、字距和段落之间的留白会影响这个过程。"
        "如果一行容纳的文字过多，读者换行时就容易跳过一行，或是回到刚刚读过的地方。"
        "如果一行过短，频繁的换行又会打断句子原本的节奏。\n"
        "每行文字都为视线提供了落点。比较两种排版时，可以先把同一篇文章放在不同宽度的页面上，"
        "保持字体和字号一致，再观察标题、正文与插图之间的关系。缩小窗口后，文字应随可用宽度重新排列，"
        "同时保留原来的段落结构，让读者能从上一段的末尾顺利过渡到下一段的开头。\n"
        "最后，回到实际阅读距离，连续读完几段文字，检查每一行的开头和末尾是否都能看清。"
    )
    trace, found = scenario(
        "translation-paragraph",
        BOOKMARKS,
        [
            "drag 310 371 to 700 403", "wait 550", *inspect,
            "screenshot target/translation-paragraph.png",
            "scroll 700 568 0 -280", "wait 250", *inspect,
            "resize 650 430", "wait 250", "key ctrl-2", "key home", "wait 350", *inspect,
            "scroll 455 310 0 -2200", "wait 300", *inspect,
            "resize 1140 800", "wait 250", "key ctrl-0", "key home", "wait 350", *inspect,
            "click id:copy-translation",
        ],
        reply=paragraph,
    )
    assert all(m[0]["label"] == paragraph for m in found[1::2])
    wide, body, still, unchanged, small, wrapped, fixed, end, large, start = [
        m[0]["bounds"] for m in found
    ]
    assert wide["width"] > 366 and body["height"] > 5 * 24
    assert wide["y"] >= 415 or bottom(wide) <= 355  # Keep the two selected lines in view.
    assert body["y"] > wide["y"] + 50 and bottom(body) <= bottom(wide) - 9
    assert wide == still == large and body == unchanged == start
    assert small == fixed and small["x"] >= 170 and small["x"] + small["width"] <= 638
    assert small["y"] >= 84 and bottom(small) <= 401
    assert wrapped["height"] > body["height"] and bottom(wrapped) > bottom(small)
    assert end["y"] < wrapped["y"] and bottom(end) <= bottom(small) - 9
    assert trace.count("translation_request=") == 1 and f"clipboard_chars={len(paragraph)}" in trace

    trace, found = scenario(
        "translation-pages",
        BOOKMARKS,
        [
            "scroll 740 420 0 -780",
            "wait 350",
            "drag 309 308 to 355 629",
            "wait 450",
            "find id:translation-popup",
            "screenshot target/translation-pages.png",
            "key escape",
            "key escape",
            "drag 355 629 to 309 308",
            "wait 250",
            "find id:translation-popup",
            "key escape",
            "key escape",
            "click id:settings", "click id:translation-settings",
            "click id:target-language",
            "click label:英语",
            "click id:save-settings",
            "wait 250",
            "key pagedown",
            "wait 300",
            "drag 355 337 to 492 379",
            "wait 450",
            "find id:translation-text",
            "screenshot target/translation-chinese.png",
            "click 355 465 count=2", "key ctrl-c",  # Read
            "key end",
            "wait 250",
            "drag 522 461 to 720 500",
            "wait 180",
            "find id:translation-popup",
        ],
    )
    assert [len(m) for m in found] == [1, 1, 1, 0], found
    assert found[0][0]["bounds"]["y"] > found[1][0]["bounds"]["y"]
    assert trace.count("selected=40 rects=5") >= 2
    assert "translation_cache_hit" in trace and "selected=20 rects=2" in trace
    assert re.findall(r"clipboard_chars=(\d+)", trace) == ["4"]
    assert found[2][0]["label"].startswith("Read the first line in the left column."), (
        found
    )


def progress():
    with tempfile.TemporaryDirectory(dir=TARGET) as tmp:
        profile = Path(tmp)
        database = profile / "LexoraPDF" / "history.sqlite3"
        sample = profile / "双栏 阅读.pdf"
        sample.write_bytes(BOOKMARKS.read_bytes())
        original = (sample.read_bytes(), sample.stat().st_mtime_ns)

        def start(name, doc, commands):
            return run("resume-" + name, doc, commands, user_dir=profile)

        def saved(doc):
            with closing(
                sqlite3.connect(database.as_uri() + "?mode=ro", uri=True)
            ) as db:
                assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
                return db.execute(
                    "SELECT page, center_x, top_offset, zoom, rotations FROM documents "
                    "WHERE doc_hash = ?",
                    (hashlib.sha256(doc.read_bytes()).digest(),),
                ).fetchone()

        first = start(
            "save",
            sample,
            [
                "click id:turn-right",
                "click id:turn-right mods=shift",
                "key pagedown",
                "wait 220",
                "click 962 58",
                "click 962 58",
                "wait 300",
                "scroll 658 373 -95 -113",
                "wait 850",
                "screenshot target/resume-before.png",
            ],
        )
        page, x, y, zoom, turns = saved(sample)
        assert page == 1 and x > 0.5 and 0 < y < 1
        assert abs(zoom - 1.44) < 1e-7 and turns == bytes([2, 1, 1, 1])
        checkpoint = re.findall(r"checkpoint (page=.*)", first)[-1]
        # Simulate an upgrade with the last version's profile layout.
        legacy = profile / "PDFReader"
        database.parent.rename(legacy)
        original_db = (legacy / database.name).read_bytes()
        second = start(
            "reopen",
            sample,
            [
                "screenshot target/resume-after.png",
                "key pagedown",
                "key ctrl-shift-r",  # quit before the periodic save
            ],
        )
        assert "restored " + checkpoint in second, second
        assert (legacy / database.name).read_bytes() == original_db
        assert re.findall(r"current_page=(\d+)", second) == ["2", "3"]
        assert "final_save page=3" in second
        assert saved(sample)[0] == 2 and saved(sample)[4] == bytes([2, 1, 0, 1])

        via_history = start(
            "history",
            None,
            [
                "click 150 178",  # first row in the welcome sidebar
                "wait 600",
                "key ctrl-2",
                "key down",
                "key down",
                "key ctrl-w",  # close document without waiting for a timer
                "wait 300",
                "click 150 178",
                "wait 600",
                "screenshot target/resume-fit.png",
            ],
        )
        restored = re.findall(r"restored (page=.*)", via_history)
        assert len(restored) == 2 and restored[0].startswith("page=3 "), via_history
        assert (
            "zoom=Width" in restored[1] and "final_save " + restored[1] in via_history
        )
        assert saved(sample)[3] is None
        assert (sample.read_bytes(), sample.stat().st_mtime_ns) == original

        # A different path with identical bytes can resume. Replacing that
        # file in place with another four-page document must start fresh.
        other = profile / "副本.pdf"
        other.write_bytes(sample.read_bytes())
        copy = start("copy", other, [])
        assert "restored " + restored[1] in copy
        other.write_bytes(FIXTURE.read_bytes())
        replaced = start("replaced", other, ["key pagedown"])
        assert "restored " not in replaced and "current_page=1" in replaced
        assert saved(other)[0] == 1 and saved(sample)[0] == 2

        switched = start(
            "switch",
            other,
            [
                "key down",
                "key ctrl-h",
                "wait 250",
                "screenshot target/resume-list.png",
                "click 340 336",
                "wait 650",
                "key ctrl-h",
                "wait 250",
                "click 340 336",
                "wait 650",
                "key ctrl-h",
                "wait 250",
                "click 889 271",
                "wait 250",
                "key escape",
                "key pagedown",  # deleted record stays forgotten
            ],
        )
        positions = re.findall(r"restored (page=.*)", switched)
        assert [p.split()[0] for p in positions] == ["page=2", "page=3", "page=2"]
        assert positions[0] != positions[2] and "zoom=Width" in positions[1]
        assert saved(other) is None and saved(sample)[0] == 2

        long = stress_file()
        start(
            "long",
            long,
            [
                "key ctrl-g",
                "wait 150",
                "type 599",
                "key enter",
                "key ctrl-r",
                "key ctrl-2",
                "wait 250",
                "key down",
                "key down",
            ],
        )
        assert saved(long)[0] == 598 and saved(long)[4][598] == 1
        trace = start("long-reopen", long, ["screenshot target/resume-599.png"])
        assert re.findall(r"current_page=(\d+)", trace) == ["599"]
        assert "zoom=Width angle=90" in trace
        # The viewer must remain usable even if no database can be created.
        blocked = profile / "unavailable"
        blocked.mkdir()
        (blocked / "LexoraPDF").write_bytes(b"test")
        offline = run("resume-unavailable", sample, ["key pagedown"], user_dir=blocked)
        assert "restored " not in offline and "current_page=2" in offline
        print(
            "Resume by content, history, immediate quit, mixed rotations and page 599 OK"
        )


def history():
    # Every process shares an isolated profile, never the user's history.
    with tempfile.TemporaryDirectory(dir=TARGET) as tmp:
        profile = Path(tmp)
        database = profile / "LexoraPDF" / "history.sqlite3"

        def records():
            with closing(sqlite3.connect(database)) as db:
                return {
                    Path(path): row_id
                    for row_id, path in db.execute(
                        "SELECT id, path FROM recent_files ORDER BY id DESC"
                    )
                }

        def found(name):
            replies = (TARGET / f"history-{name}.jsonl").read_text(encoding="utf8")
            return [
                r["elements"]
                for r in map(json.loads, replies.splitlines())
                if "elements" in r
            ]

        def start(name, source, steps, expect_pdf=True):
            return run(
                "history-" + name,
                source,
                steps,
                user_dir=profile,
                expect_pdf=expect_pdf,
            )

        chinese = profile / "阅读 笔记.pdf"
        chinese.write_bytes(FIXTURE.read_bytes())
        originals = {
            p: (p.read_bytes(), p.stat().st_mtime_ns)
            for p in [FIXTURE, BOOKMARKS, chinese]
        }
        start("first", FIXTURE, [])
        start("second", BOOKMARKS, [])
        start("third", chinese, [])
        start("invalid", ROOT / "Cargo.toml", [], False)
        entries = records()
        assert list(entries) == [chinese, BOOKMARKS, FIXTURE]
        # Open a history item from the welcome screen, remove the middle
        # entry while reading, cancel a bulk clear, and restart the app.
        trace = start(
            "remove",
            None,
            [
                "find id:history",
                f"find id:recent-file-{entries[BOOKMARKS]}",
                "screenshot target/history-start.png",
                f"click id:recent-file-{entries[BOOKMARKS]}",
                "wait 650",
                "click id:history",
                "wait 300",
                "screenshot target/history-list.png",
                "click 889 336",
                "wait 300",
                "screenshot target/history-one-removed.png",
                "click id:clear-history",
                "wait 200",
                "screenshot target/history-confirm.png",
                "key escape",
                "wait 200",
                "key escape",
                "key pagedown",
                "wait 250",
                "resize 650 430",
                "wait 300",
                "key ctrl-h",
                "wait 300",
                "screenshot target/history-narrow.png",
                "key escape",
                "key ctrl-w",
                "wait 300",
                "find id:history",
                f"find id:recent-file-{entries[FIXTURE]}",
                "screenshot target/history-home-narrow.png",
            ],
        )
        assert "current_page=2" in trace
        button, [wide], narrow_button, [narrow] = found("remove")
        assert not button and not narrow_button
        for item, doc, width in [(wide, BOOKMARKS, 1140), (narrow, FIXTURE, 650)]:
            assert item["label"] == doc.name
            assert item["bounds"]["x"] + item["bounds"]["width"] < width / 2
        entries = records()
        assert list(entries) == [BOOKMARKS, FIXTURE]
        start(
            "clear",
            None,
            [
                "resize 650 430",
                "wait 200",
                "key ctrl-h",
                "wait 300",
                "click id:clear-history",
                "wait 200",
                "screenshot target/history-home-confirm.png",
                "key escape",
                "wait 200",
                f"click id:remove-history-{entries[FIXTURE]}",
                "wait 300",
                f"find id:recent-file-{entries[FIXTURE]}",
                f"find id:recent-file-{entries[BOOKMARKS]}",
                "click id:clear-history",
                "wait 200",
                "click id:confirm-clear",
                "wait 300",
                "screenshot target/history-empty.png",
            ],
            False,
        )
        removed, [remaining] = found("clear")
        assert not removed and remaining["bounds"]["x"] < 50
        assert not records()
        # Simulate old files having been moved since the last session. Only the
        # isolated fixture database is populated, no real source is moved.
        moved = [profile / f"已移动的文件 {i:02}.pdf" for i in range(18)]
        with closing(sqlite3.connect(database)) as db:
            db.executemany(
                "INSERT INTO recent_files(path, opened_at) VALUES (?, unixepoch())",
                [(str(p),) for p in moved],
            )
            db.commit()
        oldest = records()[moved[0]]
        start(
            "home-scroll",
            None,
            [
                "resize 650 430",
                "wait 250",
                "scroll 145 300 0 -3000",
                "wait 300",
                f"click id:recent-file-{oldest}",
                "wait 250",
                "find id:history-error",
                "screenshot target/history-home-missing.png",
            ],
            False,
        )
        [error], = found("home-scroll")
        assert "找不到文件" in error["label"]
        assert error["bounds"]["height"] > 42  # two lines in the narrow sidebar
        trace = start(
            "scroll",
            FIXTURE,
            [
                "key ctrl-h",
                "wait 250",
                "scroll 455 365 0 -3000",
                "wait 300",
                "find id:history-error",
                "click 335 644",
                "wait 250",
                "find id:history-error",
                "scroll 455 365 0 -3000",
                "wait 200",
                "screenshot target/history-missing.png",
                "click 889 602",
                "wait 250",
                "key escape",
                "key pagedown",
                "wait 150",
            ],
        )
        assert "current_page=2" in trace
        idle, missing = found("scroll")
        assert not idle and "找不到文件" in missing[0]["label"]
        assert list(records()) == [FIXTURE, *reversed(moved[1:])]
        for path, before in originals.items():
            assert (path.read_bytes(), path.stat().st_mtime_ns) == before
        print(
            "History persistence, reopening, deletion, cancellation, and original files OK"
        )


def bookmarks():
    divider = "find id:directory-divider"
    trace = run(
        "directory-resize",
        BOOKMARKS,
        [
            divider,
            # Grab off-centre, leave the canvas, release, then move without dragging.
            "down 172 360", "move 252 42", "wait 120", divider,
            "up 252 42", "move 580 375", "wait 120", divider,
            # Widening the sidebar by 80 px moved the centred page by 40 px.
            "drag 350 371 to 438 403 duration=220", "wait 300",
            "click 196 106", "wait 300", divider,
            "drag id:directory-divider to 400 385 duration=220", divider,
            "key ctrl-c", "key escape", "key ctrl-2", "wait 350",
            "screenshot target/directory-wide.png",
            "click id:pages", divider, "click id:pages", divider,
            "resize 650 430", "wait 300", divider,
            "resize 1140 800", "wait 300", divider,
            "drag id:directory-divider to 36 385 duration=220", divider,
            "click id:directory-divider count=2", divider,
            "click 55 106", divider, "click id:directory-divider count=2", divider,
        ],
        options={"LEXORA_TEST_CLIPBOARD": "1"},
    )
    replies = (TARGET / "directory-resize.jsonl").read_text(encoding="utf8").splitlines()
    bars = [r["elements"] for r in map(json.loads, replies) if "elements" in r]
    expected = [170, 250, 250, 266, 400, None, 400, 278, 400, 156, 266, 250, 170]
    for matches, x in zip(bars, expected, strict=True):
        if x is None:
            assert not matches
        else:
            bounds = matches[0]["bounds"]
            assert abs(bounds["x"] + bounds["width"] / 2 - x) < 1, (bounds, x)
    assert "clipboard_chars=53" in trace
    assert re.findall(r"current_page=(\d+)", trace) == ["1"]

    trace = run(
        "bookmarks",
        BOOKMARKS,
        [
            "click 130 106",  # thumbnails -> outline
            "wait 300",
            "click 49 185",  # expose the third level
            "wait 150",
            "screenshot target/outline.png",
            "click 34 150",  # collapse, reopen, keep nested state
            "wait 150",
            "screenshot target/collapsed.png",
            "click 34 150",
            "wait 150",
            "click 116 252",  # a specific paragraph on the first page
            "wait 300",
            "screenshot target/paragraph.png",
            "click 107 286",  # direct /Dest to the second page
            "wait 300",
            "screenshot target/bookmark-jump.png",
            "click 100 388",  # parent with no target
            "wait 150",
            "click 100 388",
            "wait 150",
            "click 110 422",  # named destination on a rotated page
            "wait 250",
            "click 115 457",
            "wait 250",
            "click 65 106",  # back to thumbnails
            "wait 250",
            "screenshot target/back-to-thumbnails.png",
            "click 132 106",
            "wait 250",
            "click 110 218",  # third level should still be open
            "wait 300",
            "resize 690 485",
            "wait 350",
            "screenshot target/outline-narrow.png",
        ],
    )
    assert re.findall(r"tab=(\w+)", trace) == ["outline", "thumbnails", "outline"]
    assert re.findall(r"bookmarks=(\d+)", trace) == ["10"]
    assert re.findall(r"toggle=(\d+) rows=(\d+)", trace) == [
        ("1", "10"),
        ("0", "7"),
        ("0", "10"),
        ("7", "8"),
        ("7", "10"),
    ]
    assert re.findall(r"bookmark=(\d+) target=(\d+)", trace) == [
        ("3", "1"),
        ("4", "2"),
        ("8", "3"),
        ("9", "4"),
        ("2", "1"),
    ]
    assert re.findall(r"current_page=(\d+)", trace) == ["1", "2", "3", "4", "1"]
    assert re.findall(r"located=1 top=([\d.]+)", trace) == ["0.6465", "0.3725"]
    trace = run(
        "unmarked",
        FIXTURE,
        [
            "click 132 106",
            "wait 300",
            "screenshot target/unmarked.png",
            "click 60 106",
            "wait 200",
            "click 90 360",
        ],
    )
    assert "bookmarks=0" in trace and "current_page=2" in trace


def search():
    before = (BOOKMARKS.read_bytes(), BOOKMARKS.stat().st_mtime_ns)
    trace = run(
        "search",
        BOOKMARKS,
        [
            "find id:turn-right", "find id:find",
            "key ctrl-f",
            "wait 160",
            "type 阅读",
            "wait 600",
            "screenshot target/search.png",
            "key enter",
            "wait 200",
            "key ctrl-r",
            "wait 450",
            "screenshot target/rotate.png",
            "key enter",  # document focus after rotation
            "wait 180",
            "key shift-f3",
            "wait 160",
            "key f3",
            "wait 160",
            "key shift-enter",
            "wait 200",
            "key ctrl-shift-r",
            "wait 300",
            "key ctrl-f",
            "wait 150",
            "type PAGE",
            "wait 450",
            "key shift-enter",
            "wait 350",
            "screenshot target/search-last.png",
            "key f3",
            "wait 250",
            "click id:case",
            "wait 400",
            "screenshot target/search-case.png",
            "resize 650 430",
            "wait 350",
            "find id:turn-right", "find id:find",
            "screenshot target/search-narrow.png",
            "key escape",
            "wait 300",
            "screenshot target/search-closed.png",
        ],
    )
    replies = (TARGET / "search.jsonl").read_text(encoding="utf8").splitlines()
    elements = [r["elements"][0] for r in map(json.loads, replies) if "elements" in r]
    for rotate, find in (elements[:2], elements[2:]):
        assert find["visible"] and find["label"] == "搜索文档"
        a, b = rotate["bounds"], find["bounds"]
        assert a["y"] == b["y"] and 0 <= b["x"] - a["x"] - a["width"] <= 6
        assert abs(b["width"] - a["width"]) < 1
    assert "search_done=2 pages=4 errors=0 case=false" in trace
    assert "rotation=R90 page=2 all=false" in trace
    assert "rotation=R0 page=2 all=false" in trace
    assert "search_done=4 pages=4 errors=0 case=false" in trace
    assert "search_done=0 pages=4 errors=0 case=true" in trace
    assert re.findall(r"search_result=(\d+) page=(\d+)", trace) == [
        ("1", "2"),
        ("2", "2"),
        ("1", "2"),
        ("2", "2"),
        ("1", "2"),
        ("2", "2"),
        ("1", "1"),
        ("4", "3"),
        ("1", "1"),
    ]
    assert "search_closed" in trace

    trace = run(
        "search-whole-word",
        BOOKMARKS,
        [
            "key ctrl-f", "wait 150",
            "type read", "wait 400",
            "key shift-enter", "wait 200",
            "click id:whole-word", "wait 400",
            "key enter", "wait 200",
            "screenshot target/search-whole-word.png",
            "resize 650 430", "wait 350",
            "click id:case", "wait 400",
            "screenshot target/search-both-narrow.png",
            "click label:整词匹配", "wait 400",
        ],
    )
    assert re.findall(r"search_done=(\d+) pages=4 errors=0 case=(\w+) whole_word=(\w+)", trace) == [
        ("5", "false", "false"),
        ("2", "false", "true"),
        ("1", "true", "true"),
        ("3", "true", "false"),
    ]
    assert re.findall(r"search_result=(\d+) page=(\d+)", trace) == [
        ("1", "1"), ("5", "2"),
        ("1", "1"), ("2", "1"),
        ("1", "1"), ("1", "1"),
    ]

    trace = run(
        "turns",
        BOOKMARKS,
        [
            "click id:turn-right mods=shift",
            "wait 550",
            # The same two endpoints as smoke(), turned around the page centre.
            "drag 906 169 to 874 257 duration=240",
            "wait 300",
            "screenshot target/rotated-selection.png",
            "click id:turn-left",
            "wait 350",
            "screenshot target/turned-back.png",
            "click id:find",
            "wait 150",
            "type 阅读",
            "wait 550",
            "click 1058 101",
            "wait 220",
            "click 1018 101",
            "wait 220",
            "click 1111 101",
            "wait 200",
            "click 130 106",
            "wait 350",
            "click 110 388",
            "wait 350",
            "screenshot target/turned-bookmark.png",
        ],
    )
    assert "rotation=R90 page=1 all=true" in trace
    assert "selected=53 rects=2" in trace
    assert "rotation=R0 page=1 all=false" in trace
    assert re.findall(r"search_result=(\d+) page=2", trace) == ["1", "2", "1"]
    assert "search_closed" in trace and "current_page=3" in trace
    assert before == (BOOKMARKS.read_bytes(), BOOKMARKS.stat().st_mtime_ns)


def stress_file():
    doc = TARGET / "长文档 600.pdf"
    if not doc.exists() or b"/Outlines" not in doc.read_bytes():
        subprocess.run(
            [sys.executable, str(FIXTURE.with_name("make.py")), "--stress"], check=True
        )
    return doc


def long_search():
    trace = run(
        "long-search",
        stress_file(),
        [
            "key ctrl-f",
            "wait 200",
            "type e",
            "wait 230",
            "key ctrl-a",
            "type screen",
            "wait 4200",
            "key shift-enter",
            "wait 550",
            "screenshot target/search-600.png",
            "key enter",
            "wait 300",
            "key ctrl-a",
            "type missing-text",
            "wait 200",
            "key escape",
            "wait 350",
            "key pagedown",
            "wait 350",
        ],
    )
    assert "search_done=600 pages=600 errors=0" in trace
    assert "search_result=600 page=600" in trace
    assert re.findall(r"current_page=(\d+)", trace)[-3:] == ["600", "1", "2"]
    assert "search_closed" in trace
    assert "search_" not in trace.split("search_closed")[-1]


def stress():
    doc = stress_file()
    trace = run(
        "stress",
        doc,
        [
            *["key pagedown" for _ in range(36)],
            "wait 400",
            "key end",
            "wait 400",
            "screenshot target/last.png",
            "key home",
            "wait 300",
            *["key ctrl-=" for _ in range(9)],
            "wait 450",
            "screenshot target/large.png",
            *["key ctrl--" for _ in range(10)],
            "wait 300",
            "key ctrl-0",
            "wait 250",
            *["scroll 510 400 0 -1100" for _ in range(32)],
            "wait 500",
            "screenshot target/after.png",
        ],
    )
    assert re.search(r"page=600 width=\d{3,4} ", trace)
    assert max(int(x) for x in re.findall(r"released=(\d+)", trace)) > 0

    # Drag across the divider, click the track, and wheel back one row.
    # Only clicking a thumbnail should change the current document page.
    trace = run(
        "directory",
        doc,
        [
            "drag 162 147 to 210 755 duration=350",
            "wait 350",
            "screenshot target/directory-end.png",
            "click 162 449",
            "wait 300",
            "screenshot target/directory.png",
            "scroll 90 440 0 -158",
            "wait 300",
            "click 90 440",
            "wait 400",
            "screenshot target/directory-jump.png",
        ],
    )
    assert "page=600 width=" in trace
    assert re.findall(r"current_page=(\d+)", trace) == ["1", "301"]

    trace = run(
        "long-outline",
        doc,
        [
            "click 130 106",
            "wait 400",
            "drag 258 147 to 320 762 duration=350",
            "wait 250",
            "click 60 106",
            "wait 250",
            "click 130 106",
            "wait 250",
            "screenshot target/outline-end.png",
            "scroll 115 460 0 34",
            "wait 200",
            "click 115 747",
            "wait 500",
            "screenshot target/outline-599.png",
        ],
    )
    assert re.findall(r"bookmarks=(\d+)", trace) == ["600"]
    assert "bookmark=598 target=599" in trace
    assert re.findall(r"current_page=(\d+)", trace) == ["1", "599"]


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", type=Path, default=EXE, help="reader built with ui-test")
    suite = ap.add_mutually_exclusive_group()
    suite.add_argument("--stress", action="store_const", const=stress, dest="suite")
    suite.add_argument(
        "--bookmarks", action="store_const", const=bookmarks, dest="suite"
    )
    suite.add_argument("--history", action="store_const", const=history, dest="suite")
    suite.add_argument(
        "--translation", action="store_const", const=translation, dest="suite"
    )
    suite.add_argument("--progress", action="store_const", const=progress, dest="suite")
    suite.add_argument("--search", action="store_const", const=search, dest="suite")
    suite.add_argument(
        "--long-search", action="store_const", const=long_search, dest="suite"
    )
    args = ap.parse_args()
    EXE = args.exe.resolve()
    (args.suite or smoke)()
