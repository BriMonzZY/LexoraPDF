# LexoraPDF 第二阶段验证记录

> 本文保留第二阶段的离线模拟实现与当时的测试结果。当前版本已接入真实模型，配置方式和复测命令见 [第三阶段](phase3.md)。

2026-12-29 在 Windows x64 上使用 Rust 1.101.0 MSVC、GPUI Kit 1.1.0 和随包 PDFium 151 进行编译、打包和窗口测试。工作区的 27 项 Rust 测试、格式检查和 Clippy 严格检查均通过。调试版与优化版分别跑通 6 组划词场景。另单独启动了不带驱动的正式版。

## 在便携版中试用

打开同目录的 `example.pdf`，在顶栏“搜索”旁打开“划词翻译”。从第一页的 “A page” 向右下方拖到第二行末尾的 “land.”，松开左键即可看到译文浮窗。浮窗先显示正在生成的提示，再显示两行中文。第二页左栏可以试用中译英。也可以双击第一页的 `page`，译文为“页面”。

| 关闭划词翻译 | 开启划词翻译 |
| --- | --- |
| ![开关关闭，选中的两行文字只显示高亮](phase2/translation-off.png) | ![开关开启，自动显示原文摘要、两行译文和复制按钮](phase2/translation.png) |

[第二页左栏中译英](phase2/translation-chinese.png) · [650 × 430 窗口中的紧凑浮窗](phase2/translation-small.png)

划词翻译启动时默认关闭，开启后只翻译新选中的文字。关闭开关时收起浮窗并保留选区。单独按 Esc 或点击浮窗右上角的关闭按钮可收起本次译文，下一次划词仍会自动翻译。点击“复制译文”复制结果，Ctrl + C 复制原文。选区完全滚出视口时浮窗隐藏，滚回原处后恢复。

## 测试覆盖

| 项目 | 实测结果 |
| --- | --- |
| 触发和复制 | 关闭时拖选、在已有选区上开启、按住左键拖动均未弹窗。松开左键后提交 1 次模拟请求，关闭浮窗后重选同一段命中缓存。依次复制原文、译文、原文和收起浮窗后的原文，得到 82、32、82、82 个字符。测试在 GPUI 交给系统剪贴板前检查复制对象，未读写系统剪贴板。 |
| 方向与分页 | 反向选择与旋转后重选得到相同的 53 个字符、2 个行框。跨页正反向均为 40 个字符、5 个框，浮窗随拖动终点改变位置。纯图片页和从页面空白处开始拖动均未触发翻译。 |
| 双栏顺序 | [双栏样本](../tests/fixtures/columns.pdf) 交替写入每一行的左右两栏。左右栏各选两行分别得到 45 和 43 个字符。跨两栏选中 6 行时，先读完左栏 3 行，再读右栏 3 行。滚动长译文时，仅译文内容移动。 |
| 中文与字符索引 | 第二页中文选区包含 20 个字符、2 个框。PDFium 测试用字符范围和 UTF-8 字节范围分别核对中文原句，双击可选中单字“沿”。 |
| 窗口与缩放 | Windows 实际显示缩放为 175%。另在真实 Direct3D 窗口内将 GPUI 缩放分别设为 100% 和 150%，核对首页位图宽度为 816 和 1224 像素，放大至 120% 后为 979 和 1468 像素。未更改 Windows 显示设置，也未测试跨物理显示器拖动。 |
| 定位 | PDFium 用已知坐标覆盖 70%、100%、180% 文档倍率及旋转页。窗口测试覆盖滚动、缩放、旋转 90° 后重新选取、翻页返回，以及缩至 650 × 430 后浮窗仍留在阅读区。 |
| 迟到的回复 | 让 A 等待 1800 ms，随后双击 `page` 触发 B，B 等待 260 ms。先收到 B，后收到 A，浮窗始终保留“页面”。第三次请求发出后关闭开关，迟到的结果被丢弃，原文仍可复制。重新开启后选词并立即关闭文档，没有重新弹出浮窗。Rust 测试还覆盖失败重试和缓存键。 |
| 正式版及回归 | 用 Win32 消息操作正式版，通过 Windows UI Automation 核对开关由关到开再到关、两行译文、复制和关闭按钮，关掉开关后重新划词没有浮窗。窗口正常退出，样本字节和修改时间未变。ZIP 内 22 项与便携目录逐一比对一致。 |
| 顶栏布局 | 优化版窗口驱动复测翻页、搜索、旋转和历史记录。正式版通过系统对话框打开 600 页样本，在独立测试目录中核实历史记录保存和删除，搜索和旋转后程序仍可操作。 |

## 测量结果与范围

以下为本机最近一轮优化版测试驱动的记录。位图到达时间从打开文档计至界面收到第一张正文位图。请求数只统计提交给本地模拟服务的任务，包含随后关闭文档的请求。

| 场景 | 首张位图 | 位图缓存峰值 | 模拟请求 | 缓存命中 |
| --- | ---: | ---: | ---: | ---: |
| 开关、选择、复制、重选 | 112 ms | 17.47 MiB | 1 | 1 |
| 回复乱序、关闭开关和文档 | 57 ms | 17.47 MiB | 4 | 0 |
| GPUI 100% | 32 ms | 10.94 MiB | 1 | 1 |
| GPUI 150% | 71 ms | 24.61 MiB | 1 | 1 |
| 双栏、长译文、小窗口 | 58 ms | 4.58 MiB | 3 | 0 |
| 跨页、中文、图片页 | 40 ms | 26.74 MiB | 2 | 1 |

17 次非空选区从请求变更到界面收到文字和高亮框均小于 4 ms，日志按整毫秒向下取整。该时间未包含下一帧呈现和显示器延迟。样本只有 1 至 4 页，复杂排版和大型文档需要另测。

[模拟服务](../crates/reader-ai/src/lib.rs) 在本机异步返回少量预设中英文对照。未匹配的行只展示选文摘录和占位文本，最多处理 8 行。默认将前 128 个字符内含常用汉字的选区译向英语，其余译向简体中文。未接入网络模型、OCR 或全文翻译。

[会话缓存](../crates/reader-app/src/translation.rs) 使用选文、语言与配置匹配，最多保存 32 条，每条原文与译文合计不超过 32 KiB。关闭或切换文档清空缓存。选区与译文不写入阅读历史。[选区算法](../crates/reader-pdf/src/selection.rs) 通过连续多行的宽间隔识别规则双栏，复杂表格和不规则分栏仍可能需要分段选取。

## 复测

在项目根目录运行以下 PowerShell 命令。需要已缓存的 Cargo 依赖和 [Windows 构建环境](../README.md#编译和打包)。窗口测试需要 Python 3.11 以上、`psutil` 和 `pywin32`。脚本用独立的临时用户目录，窗口日志和截图写到 `target`。如需重新生成双栏样本，安装 `reportlab` 后运行 `python tests/fixtures/make_columns.py`。

```powershell
if (Test-Path -LiteralPath .cargo-cache/registry) {
    $env:CARGO_HOME = Join-Path $PWD '.cargo-cache'
}
cargo fmt --all --check
cargo clippy --locked --offline --workspace --all-targets --all-features -- -D warnings
cargo test --locked --offline --workspace
cargo build --locked --offline --features ui-test
python tests/window_smoke.py --translation

cargo build --locked --offline --release --bin LexoraPDF --features ui-test,gpui-kit/driver-in-release
New-Item -ItemType Directory -Force target/phase2-release | Out-Null
Copy-Item -LiteralPath 'target/release/LexoraPDF.exe','target/release/pdfium.dll' -Destination target/phase2-release
python tests/window_smoke.py --exe target/phase2-release/LexoraPDF.exe --translation
python tests/window_smoke.py --exe target/phase2-release/LexoraPDF.exe
python tests/window_smoke.py --exe target/phase2-release/LexoraPDF.exe --search
python tests/window_smoke.py --exe target/phase2-release/LexoraPDF.exe --history

.\packaging\windows\build.ps1 -Offline
python tests/windows_translation.py
```
