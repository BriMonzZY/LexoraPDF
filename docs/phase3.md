# LexoraPDF 第三阶段验证记录

2026 年 12 月 29 日在 Windows x64 上用 Rust 1.101.0 MSVC、GPUI Kit 1.1.0 和随包 PDFium 151 编译并运行。工作区 41 项 Rust 测试、格式检查和 Clippy 严格检查全部通过。正式版使用真实 HTTPS 客户端，测试用的固定回复只存在于独立的 Python 测试服务中。

## 真实调用

在独立的临时用户目录启动不带测试驱动的便携版，打开随包的 `example.pdf`。先关闭划词翻译选择文字，再通过顶栏开关进入设置。核对服务地址、模型、密钥输入框的遮罩和会话模式后，将运行时读取的密钥交给此窗口。未使用系统剪贴板，未勾选“记住密钥”。

| 项目 | 实测 |
| --- | --- |
| 服务 | 按 [DeepSeek 的 OpenAI 兼容接口](https://api-docs.deepseek.com/zh-cn/) 配置 `https://api.deepseek.com` 和 `deepseek-flash`。针对该官方端点使用[非思考模式](https://api-docs.deepseek.com/zh-cn/api/create-chat-completion/)。 |
| 选区 | 第一页从 “A page” 到 “land.” 的两行英文。目标语言为简体中文。只触发一次真实划词，连接测试和错误场景使用本机服务。 |
| 结果 | Windows UI Automation 读取到中文译文、复制译文和关闭译文按钮。从开始拖选到观察到中文约 1.12 秒，包含选择、渲染、等待及 UI 检查时间。单次结果仅用于验证整条路径。 |
| 本地数据 | 检查临时 SQLite 配置，其凭据引用为空，未创建 `credentials` 目录。临时应用数据中未发现测试密钥的 UTF-8 或 UTF-16LE 明文。样本字节和修改时间不变。 |

真实调用后又修正了完整接口路径的设置状态提示，并让已取消的排队连接测试停止发送。重新编译和打包后，用本机 HTTPS 服务及正式版离线检查复验，未重复调用真实账户。最终 ZIP 内 22 个文件与便携目录逐一比对一致。

## 本机验证

[测试服务](../tests/chat_fixture.py) 只监听 `127.0.0.1`，动态选择端口并临时签发测试证书。仅测试子进程信任此证书，不改系统证书库。窗口使用和发布版相同的请求、解析、密钥管理与缓存代码。所有异常场景均使用虚构凭据。

| 场景 | 观察结果 |
| --- | --- |
| 请求与隐私 | 服务端核对 `POST /v1/chat/completions`、Bearer 鉴权、模型、非流式参数、两条消息及选文。根地址含尾斜杠或完整接口路径均只追加一次。测试连接的用户消息固定为 `Hello, world!`。 |
| 连接延迟 | 本机 HTTPS 测试服务在回复前等待 200 毫秒。首次输入密钥和重启后使用已保存密钥时，“测试连接”按钮旁分别显示 220 ms 和 208 ms。计时包含模型服务处理及完整响应校验，不包含本地排队和界面刷新。 |
| 系统提示词 | 在实际窗口编辑两行提示词，核对测试连接与划词请求的系统消息和语言替换。取消时保留原配置，保存后重选同一段会发出新请求。重启后模板保留，可恢复默认。旧版配置迁移测试验证模型、语言和密钥引用保持不变。 |
| 浮窗与布局 | 浮窗标题下直接显示译文。保留 PDF 原文高亮、Ctrl + C 复制原文和浮窗复制译文。650 × 430 窗口内可见提示词编辑框和保存按钮。 |
| 长译文 | 在 1140 × 800 窗口中，6 行分栏译文和 295 个字符的三段译文均能直接读完。主窗口缩至 650 × 430 后，三段译文重新换行，可滚动到完整末行。放大窗口后恢复全文显示，复制结果长度与原始回复一致。 |
| 手动调整 | 单元测试覆盖四条边、四个角和尺寸限制。实际窗口中拖动右下角缩短浮窗并滚动到底，双击恢复，再拖动左上角和右边缘。重新划选同一段时恢复自动大小并命中缓存，整组操作只请求一次翻译。 |
| 标题栏拖动 | 将浮窗从选区下方拖到右侧，松手后移开指针并复制译文，浮窗位置和大小保持不变。调整大小后拖向阅读区外，浮窗停在边界内。双击角落可恢复原位置和大小。关闭后仍能复制原文，重新划词时自动定位。 |
| 便携版复验 | 在 175% 系统缩放下，用临时配置将正式版连接到本机测试服务。Windows UI Automation 读取到 439 个字符的完整译文，8 行正文全部落在浮窗内。拖动右下角后正文重新排为 9 行。按住标题栏的语言名称向右拖动 45、向上拖动 290 个逻辑像素，浮窗移到选区上方，尺寸保持约 840 × 198。服务只收到一次请求。 |
| 离线、复制和缓存 | 顶栏关闭、拖选未松手、已有选区上开启和普通复制均不触发翻译。开启后选择两行，复制原文和译文，再选同一段，只产生一次请求和一次缓存命中。 |
| 设置与持久化 | 验证无文档时也可测试服务。未勾选记住时重启保留模型、地址与语言，密钥为空。用虚构凭据勾选记住，重启后密钥框显示固定的 12 个圆点，直接测试连接通过鉴权。更换地址未重填密钥时阻止请求。确认删除后密钥框恢复输入提示，密文文件与引用都已清除，开关关闭。 |
| 异常与脱敏 | 返回 401 后仍可复制、翻页和重试。错误正文中的诊断字符串未出现在界面和日志。307 未被跟随。Rust 测试还覆盖余额和限流区分、截断、拒答、空响应、返回凭据和无效 JSON。 |
| 迟到结果 | 两次划选让 A 等待 1.8 秒，B 等待 0.2 秒，B 先显示且未被 A 覆盖。关开关或关闭文档后迟到的结果不会重新弹窗。尚未发送的失效选区会被跳过。 |
| 原有功能 | 六组划词场景共收到 12 次本机请求、4 次缓存命中，覆盖双栏、跨页、旋转、100% 和 150% GPUI 缩放。实际 Windows 缩放为 175%。阅读、搜索、历史记录、进度恢复和第 599 页恢复回归均通过。 |

[翻译设置](phase3/settings.png) · [650 × 430 窗口](phase3/settings-narrow.png) · [本机连接测试](phase3/settings-connected.png) · [译文浮窗](phase3/translation-prompt.png) · [长译文自动展开](phase3/translation-paragraph.png) · [将译文移到原文右侧](phase3/translation-move.png)

## 复测

在项目根目录运行。桌面窗口测试需要 Python 3.11 以上、`psutil`、`pywin32`、`cryptography`。构建环境见 [README](../README.md#编译和打包)。

```powershell
if (Test-Path -LiteralPath .cargo-cache/registry) {
    $env:CARGO_HOME = Join-Path $PWD '.cargo-cache'
}
cargo fmt --all --check
cargo clippy --locked --offline --workspace --all-targets --all-features -- -D warnings
cargo test --locked --offline --workspace
cargo build --locked --offline --features ui-test
python tests/settings_smoke.py
python tests/window_smoke.py --translation
python tests/window_smoke.py
python tests/window_smoke.py --search
python tests/window_smoke.py --history
python tests/window_smoke.py --progress
.\packaging\windows\build.ps1 -Offline
python tests/windows_translation.py
```

上面的命令不调用远程模型。若要主动复测 DeepSeek，在交互终端单独运行 `python tests/windows_translation.py --live`，在隐藏输入提示中输入密钥。该操作会发送包内示例选文并可能计费。脚本需要能显示完整工具栏的桌面。请勿把真实密钥放进窗口驱动的 `type` 命令、脚本、命令行参数或示例配置。

本阶段只覆盖用户主动开启的划词翻译。其他供应商的实际账户、全文翻译、断点续译和 OCR 未在本次验证范围内。
