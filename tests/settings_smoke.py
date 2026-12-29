"""Exercise the real settings, TLS client, SQLite, DPAPI, and popup via the GPUI driver."""

import json
import re
import sqlite3
import tempfile
from contextlib import closing
from pathlib import Path

from chat_fixture import MODEL, TOKEN, assert_request, local_chat
from window_smoke import BOOKMARKS, TARGET, run

DRAW = "drag 310 371 to 700 403"
OPEN = "click id:translation-settings"
SAVE = "click id:save-settings"
TEST = "click id:test-connection"
NOTICE = "find id:settings-notice"
PROMPT = "find label:系统提示词"
POPUP = "find id:translation-text"
WAIT = "wait 450"


def fill(field, value):
    return [f"click id:{field}", "key ctrl-a", f"type {value}"]


def assert_latency(label):
    match = re.fullmatch(r"连接成功，延迟 (\d+) ms。", label)
    # The fixture waits 200 ms and also returns a token count.
    assert match and int(match[1]) >= 200, label
    print("Connection test latency:", match[1], "ms")


def check(profile, service):
    database = profile / "LexoraPDF" / "history.sqlite3"
    directory = database.parent / "credentials"

    def scenario(name, commands, *, doc=BOOKMARKS):
        trace = run(
            name,
            doc,
            commands,
            user_dir=profile,
            expect_pdf=bool(doc),
            options={"LEXORA_TEST_CLIPBOARD": "1", **service.env},
        )
        raw = (TARGET / f"{name}.jsonl").read_text(encoding="utf8")
        assert TOKEN not in trace + raw and "private-diagnostic" not in trace + raw
        assert "A page is a sequence" not in trace
        for path in profile.rglob("*"):
            if path.is_file():
                assert TOKEN.encode() not in path.read_bytes()
        records = [json.loads(row) for row in raw.splitlines()]
        return trace, [r["elements"] for r in records if "elements" in r]

    def stored():
        with closing(sqlite3.connect(database)) as db:
            return db.execute(
                "SELECT base_url,model,source,target,credential_ref,prompt FROM profiles"
            ).fetchone()

    trace, found = scenario("settings-offline", [
        DRAW, "key ctrl-c", "click id:auto-translate", "wait 200",
        "find id:api-key", "find id:remember-key", NOTICE, "screenshot target/settings.png",
        TEST, NOTICE, "resize 650 430", "wait 250", PROMPT, NOTICE,
        "screenshot target/settings-narrow.png",
        "key escape", "wait 200", "find id:auto-translate", "key pagedown",
    ])
    assert not service.calls and not stored() and not directory.exists()
    assert "clipboard_chars=82" in trace and "current_page=2" in trace
    assert found[0][0]["role"] == "passwordinput" and found[0][0]["value"] is None
    assert found[1][0]["label"] == "记住密钥"
    assert not found[1][0]["checked"] and not found[2]
    assert "输入 API Key" in found[3][0]["label"]
    editor = found[4][0]
    assert editor["role"] == "multilinetextinput"
    assert editor["bounds"]["y"] + editor["bounds"]["height"] <= found[5][0]["bounds"]["y"]
    default = editor["value"]
    assert "{源语言}" in default and "{目标语言}" in default
    assert not found[6][0]["checked"]

    # A connection test works from the welcome page without a PDF.
    trace, found = scenario("settings-test", [
        OPEN, *fill("base-url", service.base_url + "/chat/completions/"),
        *fill("model", MODEL), *fill("api-key", TOKEN),
        "click id:source-en", "click id:target-ja", TEST, "wait 800",
        NOTICE, "find id:api-key", "find id:key-status",
        SAVE, WAIT, "find id:settings-panel",
    ], doc=None)
    assert_latency(found[0][0]["label"])
    assert found[1][0]["value"] is None and "待保存" in found[2][0]["label"] and not found[3]
    assert len(service.calls) == 1 and assert_request(service.calls[0]) == "Hello, world!"
    prompt = service.calls[0][2]["messages"][0]["content"]
    assert prompt == default.replace("{源语言}", "英语").replace("{目标语言}", "日语")
    assert stored() == (service.base_url, MODEL, "en", "ja", None, default)
    assert not directory.exists()

    trace, found = scenario("settings-auth", [
        "key home", WAIT, "click id:auto-translate", "find id:key-status",
        *fill("api-key", "incorrect-fixture-token"), SAVE, WAIT, DRAW, WAIT, POPUP,
        "screenshot target/settings-auth.png", "key ctrl-c", "click id:retry-translation", WAIT,
        POPUP, "key pagedown", "wait 200", "key home", WAIT,
        OPEN, *fill("model", "redirect"), *fill("api-key", TOKEN), TEST, WAIT, NOTICE,
        *fill("model", MODEL), "click id:source-auto", "click id:target-zh-Hans",
        "click id:remember-key", SAVE, WAIT, DRAW, WAIT, POPUP,
    ])
    assert "未配置" in found[0][0]["label"]
    assert all("认证失败" in result[0]["label"] for result in found[1:3]), found
    assert "clipboard_chars=82" in trace and "current_page=2" in trace
    assert "阻止重定向" in found[3][0]["label"] and "一个页面" in found[4][0]["label"]
    assert len(service.calls) == 5
    for call in service.calls[1:3]:
        assert_request(call, authenticated=False)
    assert_request(service.calls[3], model="redirect")
    assert_request(service.calls[4])
    assert stored()[:4] == (service.base_url, MODEL, "auto", "zh-Hans")
    sealed = directory / stored()[4]
    assert sealed.is_file() and TOKEN.encode() not in sealed.read_bytes()

    # Test a draft, cancel it, then save the same edit and reselect the cached text.
    custom = "从{源语言}翻译成{目标语言}。\n保留 SNN 和 FPGA，只输出译文。"
    first, second = custom.splitlines()
    edit = ["click label:系统提示词", "key ctrl-a", f"type {first}", "key enter", f"type {second}"]
    trace, found = scenario("settings-prompt", [
        "click id:auto-translate", DRAW, WAIT, POPUP, "find id:translation-popup",
        OPEN, "click label:系统提示词", "key ctrl-a", "key backspace", TEST, NOTICE,
        *edit, TEST, "wait 800", NOTICE, "click id:cancel-settings",
        OPEN, PROMPT, *edit, SAVE, WAIT, DRAW, WAIT, POPUP,
        "screenshot target/translation-prompt.png",
    ])
    text, popup = found[0][0], found[1][0]
    # Only the header and padding separate the popup top from the translated text.
    assert 45 < text["bounds"]["y"] - popup["bounds"]["y"] < 65
    assert "提示词" in found[2][0]["label"]
    assert_latency(found[3][0]["label"])
    assert found[4][0]["value"] == default and stored()[5] == custom
    assert "一个页面" in text["label"] == found[5][0]["label"]
    assert len(service.calls) == 8 and trace.count("translation_request=") == 2
    original, draft, saved = service.calls[-3:]
    assert assert_request(original) == assert_request(saved)
    assert assert_request(draft) == "Hello, world!"
    rendered = custom.replace("{源语言}", "自动识别").replace("{目标语言}", "简体中文")
    assert original[2]["messages"][0]["content"] != rendered
    for call in (draft, saved):
        assert call[2]["messages"][0]["content"] == rendered

    _, found = scenario("settings-prompt-restart", [
        OPEN, PROMPT, "click id:reset-prompt", PROMPT, NOTICE, SAVE, WAIT,
    ], doc=None)
    assert found[0][0]["value"] == custom and found[1][0]["value"] == default
    assert not found[2]
    assert stored()[5] == default and not sealed.exists()
    sealed = directory / stored()[4]
    assert sealed.is_file()

    trace, found = scenario("settings-resume", [
        "click id:auto-translate", DRAW, WAIT, POPUP,
        OPEN, "find id:key-status", "find id:remember-key",
        "find id:api-key", "screenshot target/settings-saved.png",
        TEST, "wait 800", NOTICE, "screenshot target/settings-connected.png",
        *fill("base-url", service.base_url + "/other"), TEST, NOTICE,
        "screenshot target/settings-changed-address.png",
        "key escape", OPEN, "click id:forget-key", NOTICE, "click id:forget-key", WAIT,
        "find id:auto-translate", DRAW, "key ctrl-c", WAIT, POPUP,
        OPEN, "find id:key-status", "screenshot target/settings-forgotten.png",
    ])
    assert "一个页面" in found[0][0]["label"] and found[1][0]["label"] == "已配置"
    assert found[2][0]["checked"] and found[2][0]["label"] == "记住密钥"
    assert found[3][0]["role"] == "passwordinput" and found[3][0]["value"] is None
    assert_latency(found[4][0]["label"])
    assert "重新输入" in found[5][0]["label"]
    assert "确认删除" in found[6][0]["label"]
    assert not found[7][0]["checked"] and not found[8]
    assert found[9][0]["label"] == "未配置密钥"
    assert len(service.calls) == 10 and "clipboard_chars=82" in trace
    assert_request(service.calls[-2])
    assert assert_request(service.calls[-1]) == "Hello, world!"
    assert stored()[4] is None and not sealed.exists() and not list(directory.iterdir())
    print("PASS: offline, masking, test, prompt edit/cancel/save/reset, popup, 401/retry, redirect, DPAPI restart, endpoint binding, removal")


if __name__ == "__main__":
    before = BOOKMARKS.read_bytes(), BOOKMARKS.stat().st_mtime_ns
    with tempfile.TemporaryDirectory() as temp, local_chat() as mock:
        check(Path(temp), mock)
    assert before == (BOOKMARKS.read_bytes(), BOOKMARKS.stat().st_mtime_ns)
