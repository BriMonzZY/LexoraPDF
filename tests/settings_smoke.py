"""Exercise the real settings, TLS client, SQLite, DPAPI, and popup via the GPUI driver."""

import json
import re
import sqlite3
import tempfile
import tomllib
from contextlib import closing
from pathlib import Path

from chat_fixture import MODEL, TOKEN, assert_request, local_chat
from window_smoke import BOOKMARKS, ROOT, TARGET, run

DRAW = "drag 310 371 to 700 403"
OPEN = ["click id:settings", "click id:translation-settings"]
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
            options={
                "LEXORA_TEST_CLIPBOARD": "1",
                "LEXORA_TEST_UPDATE_PORT": str(service.server_port),
                **service.env,
            },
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
                "SELECT base_url,model,source,target,credential_ref,prompt,font_size FROM profiles"
            ).fetchone()

    def theme():
        with closing(sqlite3.connect(database)) as db:
            return db.execute("SELECT value FROM preferences WHERE name='theme'").fetchone()[0]

    # The main entrance and keyboard shortcut open general settings without any credentials.
    _, found = scenario("settings-general", [
        "find id:settings", "click id:settings", "find id:settings-panel",
        "find id:general-settings", "find id:theme-system", "find id:api-key",
        "click id:theme-light", "find id:theme-light", WAIT,
        "screenshot target/settings-light.png", "click id:close-settings",
        "screenshot target/reader-light.png", "key ctrl-,", "find id:general-settings",
        "click id:translation-settings", *fill("model", "unsaved-model"),
        "click id:general-settings", "click id:theme-dark", "find id:theme-dark",
        "find id:check-updates", "find id:update-status",
        WAIT, "screenshot target/settings-dark.png", "click id:translation-settings",
        "find id:model", "screenshot target/settings-translation-dark.png",
        "click id:cancel-settings", WAIT, "screenshot target/reader-dark.png",
    ])
    assert found[0][0]["label"] == found[1][0]["label"] == "软件设置"
    assert found[2][0]["selected"] and found[3][0]["checked"] and not found[4]
    assert found[5][0]["checked"] and found[6][0]["selected"] and found[7][0]["checked"]
    assert found[8][0]["disabled"] and "保存或取消" in found[9][0]["label"]
    assert found[10][0]["value"] == "unsaved-model"
    assert theme() == "dark" and not stored() and not directory.exists()
    assert not service.calls and not service.update_calls

    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf8"))["workspace"]["package"]["version"]
    release = {"tag_name": "v" + version, "draft": False, "prerelease": False}
    service.package = b"bad download"
    service.package_delay = 1.2
    asset = {
        "id": 42, "name": "LexoraPDF_99.10.0_x64.zip", "size": len(service.package),
        "digest": "sha256:" + "0" * 64,
    }
    service.releases = [
        (200, release), (429, {"message": "private-diagnostic"}),
        (200, {**release, "tag_name": "v99.10.0", "assets": [asset]}),
    ]
    update, status = "click id:check-updates", "find id:update-status"
    _, found = scenario("settings-updates", [
        "screenshot target/welcome-dark.png",
        "click id:settings", "find id:theme-dark", "resize 650 430", WAIT,
        update, "find id:check-updates", status, "wait 950", status, "find id:open-release",
        update, "wait 950", status, update, "click id:translation-settings",
        "wait 900", "click id:general-settings", status, "find id:check-updates",
        "screenshot target/settings-update-narrow.png",
        "wait 1200", status, "find id:open-release", "find id:check-updates",
        "screenshot target/settings-update-error.png",
        "click id:theme-light", "click id:theme-dark", "click id:theme-system",
        "find id:theme-system", "key escape", "find id:settings-panel",
    ], doc=None)
    assert found[0][0]["checked"] and found[1][0]["disabled"]
    assert "正在检查" in found[2][0]["label"] and "已是最新" in found[3][0]["label"]
    assert not found[4] and "限制" in found[5][0]["label"]
    assert "99.10.0" in found[6][0]["label"] and "50%" in found[6][0]["label"]
    assert found[7][0]["disabled"] and "校验失败" in found[8][0]["label"]
    assert found[9][0]["visible"] and not found[10][0]["disabled"]
    assert found[11][0]["checked"] and not found[12]
    assert theme() == "system" and not stored() and not service.calls
    assert service.update_calls == [
        ("/releases/latest", False, f"LexoraPDF/{version}", "application/vnd.github+json")
    ] * 3 + [("/releases/assets/42", False, f"LexoraPDF/{version}", "application/octet-stream")]
    print("PASS: general settings, theme persistence, draft navigation, update states and retry")

    trace, found = scenario("settings-offline", [
        DRAW, "key ctrl-c", "click id:auto-translate", "wait 200",
        "find id:api-key", "find id:remember-key", "find id:font-size-value", NOTICE,
        "screenshot target/settings.png",
        TEST, NOTICE, "resize 650 430", "wait 250", PROMPT, NOTICE,
        "screenshot target/settings-narrow.png",
        "key escape", "wait 200", "find id:auto-translate", "key pagedown",
    ])
    assert not service.calls and not stored() and not directory.exists()
    assert "clipboard_chars=82" in trace and "current_page=2" in trace
    assert found[0][0]["role"] == "passwordinput" and found[0][0]["value"] is None
    assert found[1][0]["label"] == "记住密钥"
    assert not found[1][0]["checked"] and found[2][0]["label"] == "16 px" and not found[3]
    assert "输入 API Key" in found[4][0]["label"]
    editor = found[5][0]
    assert editor["role"] == "multilinetextinput"
    assert editor["bounds"]["y"] + editor["bounds"]["height"] <= found[6][0]["bounds"]["y"]
    default = editor["value"]
    assert "{源语言}" in default and "{目标语言}" in default
    assert not found[7][0]["checked"]

    # Both drop-downs stay on one line, even at the minimum window size.
    fields = "find role:combobox"
    source, target = "click id:source-language", "click id:target-language"
    _, found = scenario("settings-languages", [
        *OPEN, fields, "resize 650 430", "wait 250", fields,
        source, "find role:listitem", "key down", "key escape", fields,
        target, "find role:listitem", "key down", "key enter", fields,
        "click id:cancel-settings", *OPEN, fields,
    ], doc=None)
    wide, narrow, sources, dismissed, targets, changed, reopened = found
    for left, right in (wide, narrow):
        assert (left["label"], right["label"]) == ("源语言", "目标语言")
        assert left["bounds"]["y"] == right["bounds"]["y"]
        assert left["bounds"]["x"] + left["bounds"]["width"] < right["bounds"]["x"]
    languages = ["简体中文", "繁体中文", "英语", "日语", "韩语"]
    assert [item["label"] for item in sources] == ["自动识别", *languages]
    assert [item["label"] for item in targets] == languages
    for pair in (wide, narrow, dismissed, reopened):
        assert [item["value"] for item in pair] == ["自动识别", "简体中文"]
    assert [item["value"] for item in changed] == ["自动识别", "繁体中文"]

    # A connection test works from the welcome page without a PDF.
    trace, found = scenario("settings-test", [
        *OPEN, *fill("base-url", service.base_url + "/chat/completions/"),
        *fill("model", MODEL), *fill("api-key", TOKEN),
        source, "click label:英语", target, "click label:日语", TEST, "wait 800",
        NOTICE, "find id:api-key", "find id:key-status",
        SAVE, WAIT, "find id:settings-panel",
    ], doc=None)
    assert_latency(found[0][0]["label"])
    assert found[1][0]["value"] is None and "待保存" in found[2][0]["label"] and not found[3]
    assert len(service.calls) == 1 and assert_request(service.calls[0]) == "Hello, world!"
    prompt = service.calls[0][2]["messages"][0]["content"]
    assert prompt == default.replace("{源语言}", "英语").replace("{目标语言}", "日语")
    assert stored() == (service.base_url, MODEL, "en", "ja", None, default, 16)
    assert not directory.exists()

    trace, found = scenario("settings-auth", [
        "key home", WAIT, "click id:auto-translate", fields, "find id:key-status",
        *fill("api-key", "incorrect-fixture-token"), SAVE, WAIT, DRAW, WAIT, POPUP,
        "screenshot target/settings-auth.png", "key ctrl-c", "click id:retry-translation", WAIT,
        POPUP, "key pagedown", "wait 200", "key home", WAIT,
        "click id:fix-translation", *fill("model", "redirect"), *fill("api-key", TOKEN), TEST, WAIT, NOTICE,
        *fill("model", MODEL), source, "click label:自动识别", target, "click label:简体中文",
        "click id:remember-key", SAVE, WAIT, DRAW, WAIT, POPUP,
    ])
    restored, *found = found
    assert [item["value"] for item in restored] == ["英语", "日语"]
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
        "find id:auto-translate", DRAW, WAIT, POPUP, "find id:translation-popup",
        *OPEN, "click label:系统提示词", "key ctrl-a", "key backspace", TEST, NOTICE,
        *edit, TEST, "wait 800", NOTICE, "click id:cancel-settings",
        *OPEN, PROMPT, *edit, SAVE, WAIT, DRAW, WAIT, POPUP,
        "screenshot target/translation-prompt.png",
    ])
    assert found[0][0]["checked"]
    text, popup = found[1][0], found[2][0]
    # Only the header and padding separate the popup top from the translated text.
    assert 45 < text["bounds"]["y"] - popup["bounds"]["y"] < 65
    assert "提示词" in found[3][0]["label"]
    assert_latency(found[4][0]["label"])
    assert found[5][0]["value"] == default and stored()[5] == custom
    assert "一个页面" in text["label"] == found[6][0]["label"]
    assert len(service.calls) == 8 and trace.count("translation_request=") == 2
    original, draft, saved = service.calls[-3:]
    assert assert_request(original) == assert_request(saved)
    assert assert_request(draft) == "Hello, world!"
    rendered = custom.replace("{源语言}", "自动识别").replace("{目标语言}", "简体中文")
    assert original[2]["messages"][0]["content"] != rendered
    for call in (draft, saved):
        assert call[2]["messages"][0]["content"] == rendered

    _, found = scenario("settings-prompt-restart", [
        *OPEN, PROMPT, "click id:reset-prompt", PROMPT, NOTICE, SAVE, WAIT,
    ], doc=None)
    assert found[0][0]["value"] == custom and found[1][0]["value"] == default
    assert not found[2]
    assert stored()[5] == default and stored()[6] == 16 and not sealed.exists()
    sealed = directory / stored()[4]
    assert sealed.is_file()

    # Changing only font size updates the open popup and keeps the session cache.
    inc = "click id:font-size-inc"
    dec = "click id:font-size-dec"
    trace, found = scenario("settings-font-size", [
        DRAW, WAIT, POPUP, "find id:translation-popup",
        *OPEN, inc, inc, "find id:font-size-value",
        dec, "find id:font-size-value",
        "click id:cancel-settings", POPUP, "find id:translation-popup",
        *OPEN, "find id:font-size-value", *([inc] * 8), "find id:font-size-value", SAVE, WAIT,
        POPUP, "find id:translation-popup",
        "screenshot target/translation-font-24.png",
        "click id:dismiss-translation", DRAW, "wait 250", POPUP,
        *OPEN, *([dec] * 13), "find id:font-size-value",
        SAVE, WAIT, POPUP, "find id:translation-popup",
        *OPEN, *([inc] * 8), SAVE, WAIT,
    ])
    text_16, popup_16 = found[0][0]["bounds"], found[1][0]["bounds"]
    assert [m[0]["label"] for m in found[2:4]] == ["18 px", "17 px"]
    assert found[4][0]["bounds"] == text_16 and found[5][0]["bounds"] == popup_16
    assert found[6][0]["label"] == "16 px" and found[7][0]["label"] == "24 px"
    text_24, popup_24 = found[8][0]["bounds"], found[9][0]["bounds"]
    assert text_24["height"] > text_16["height"] and popup_24["height"] > popup_16["height"]
    assert found[10][0]["bounds"] == text_24
    assert found[11][0]["label"] == "12 px"
    text_12, popup_12 = found[12][0]["bounds"], found[13][0]["bounds"]
    assert text_12["height"] < text_16["height"] and popup_12["height"] < popup_16["height"]
    assert trace.count("translation_request=") == 1 and "translation_cache_hit" in trace
    assert len(service.calls) == 9 and stored()[6] == 20
    assert not sealed.exists()
    sealed = directory / stored()[4]
    assert sealed.is_file()

    trace, found = scenario("settings-resume", [
        DRAW, WAIT, POPUP,
        *OPEN, "find id:key-status", "find id:remember-key",
        "find id:api-key", "find id:font-size-value", "screenshot target/settings-saved.png",
        TEST, "wait 800", NOTICE, "screenshot target/settings-connected.png",
        *fill("base-url", service.base_url + "/other"), TEST, NOTICE,
        "screenshot target/settings-changed-address.png",
        "key escape", *OPEN, "click id:forget-key", NOTICE, "click id:forget-key", WAIT,
        "find id:auto-translate", DRAW, "key ctrl-c", WAIT, POPUP,
        *OPEN, "find id:key-status", "find id:font-size-value",
        "screenshot target/settings-forgotten.png",
    ])
    assert "一个页面" in found[0][0]["label"] and found[1][0]["label"] == "已配置"
    assert found[2][0]["checked"] and found[2][0]["label"] == "记住密钥"
    assert found[3][0]["role"] == "passwordinput" and found[3][0]["value"] is None
    assert found[4][0]["label"] == "20 px"
    assert_latency(found[5][0]["label"])
    assert "重新输入" in found[6][0]["label"]
    assert "确认删除" in found[7][0]["label"]
    assert not found[8][0]["checked"] and not found[9]
    assert found[10][0]["label"] == "未配置密钥" and found[11][0]["label"] == "20 px"
    assert len(service.calls) == 11 and "clipboard_chars=82" in trace
    assert_request(service.calls[-2])
    assert assert_request(service.calls[-1]) == "Hello, world!"
    assert stored()[4] is None and stored()[6] == 20
    assert not sealed.exists() and not list(directory.iterdir())
    print("PASS: offline, masking, language menus, test, prompt edit/cancel/save/reset, font size, popup, 401/retry, redirect, DPAPI restart, endpoint binding, removal")


if __name__ == "__main__":
    before = BOOKMARKS.read_bytes(), BOOKMARKS.stat().st_mtime_ns
    with tempfile.TemporaryDirectory() as temp, local_chat() as mock:
        check(Path(temp), mock)
    assert before == (BOOKMARKS.read_bytes(), BOOKMARKS.stat().st_mtime_ns)
