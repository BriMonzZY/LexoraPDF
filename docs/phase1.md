# LexoraPDF 第一阶段验证记录

本机使用 Windows x64、Rust 1.101.0 MSVC、GPUI Kit 1.1.0、GPUI 0.3.0 和 PDFium 151.0.7891.0。窗口测试使用实际 Direct3D 窗口，系统显示缩放为 175%。初始客户区为 1140 × 800 逻辑像素，对应 1995 × 1400 物理像素。

## 验收结果

| 测试项 | 操作与结果 |
| --- | --- |
| 工作区 | `cargo fmt --all --check` 与 Clippy 严格检查通过，23 项 Rust 测试全部通过。Release 构建和离线打包成功。 |
| 应用名称 | 便携版进程名为 `LexoraPDF.exe`，文件属性中的产品名称、文件说明和内部名称均为 `LexoraPDF`。未打开文档时系统窗口标题为 `LexoraPDF`，打开文件后为 `长文档 600.pdf - LexoraPDF`。核对了 21 张实测截图左上角的名称和图标。 |
| 旧版历史迁移 | 在独立目录中模拟升级，新版首次读取旧库后恢复第 2 页的阅读进度，旧库字节保持一致。Rust 测试另覆盖未合并到主库的 WAL 数据、从新库删除记录后不重复导入、导入失败不留下空库。 |
| 阅读进度 | 在四页样本中将各页分别旋转 180°、90°、90°、90°，停在第 2 页，放大至 144% 并横纵滚动。重启后首张正文位图即为第 2 页，滚动坐标仍为 (233.20, 1793.74) 逻辑像素。重启前后正文截图逐像素一致。 |
| 关闭与切换 | 调整第 3 页旋转角度后立即退出，从历史记录重开。切换到适合宽度，滚动后立即按 Ctrl + W，再次重开。两次均恢复最后一次操作。切换两份文件分别恢复各自的位置。600 页样本直接回到第 599 页，保留适合宽度及 90° 旋转。 |
| 进度与历史 | 内容完全相同的副本沿用进度，同一路径换成另一份同页数 PDF 后从首页开始。删除当前文档的最后一条历史后继续翻页并退出，记录和进度均未复现。无法创建数据库时仍可打开并翻页。 |
| 便携版续读 | 用同一临时用户目录两次启动正式版。第二次仅按一次 ↓ 并在定时保存前关闭窗口。两次退出后均为第 2 页、144%、顺时针 90°，横向位置相同，纵向恰好增加 48 个逻辑像素。PDF 字节及修改时间未变。 |
| 页面旋转 | 在窗口中顺时针旋转整份文档，再单独逆时针转回首页。转动后的拖选和原方向拖选都选中 53 个字符、两行文字，选区随页面复位，书签可跳至仍然旋转的第 3 页。检查了文档字节和修改时间，均未改变。引擎测试另核对 90°、180°、270° 下的位图、文字和坐标。 |
| 搜索 | 在四页样本中搜索“阅读”命中两处。翻到第二处再旋转，文字与高亮仍然重合。搜索“PAGE”命中四处，可跨页向前、向后循环。开启大小写匹配后结果为零。检查了快捷键、按钮和 650 × 430 窗口。 |
| 长文档搜索 | 将正在搜索的“e”替换为“screen”，600 页各命中一处。Shift + Enter 从首条回到第 600 条，Enter 返回第一条。再次更换查询后按 Esc 取消，未再收到结果跳转，按 Page Down 正常翻到第 2 页。 |
| 打开 | 调试版通过命令行打开英文路径。发布版通过 Windows 文件对话框打开中文路径的 600 页 PDF。核对了文档句柄、窗口标题和进程映射的 DLL 路径。文件长度与修改时间保持不变。 |
| 历史记录 | 分别启动阅读器打开三个 PDF 和一个无效文件，数据库中只有三个成功打开的路径。从欢迎页重开第二个文件后，记录置顶且没有重复。便携版另经系统文件对话框打开长文档，通过独立只读连接验证写入并点击垃圾桶删除。 |
| 删除记录 | 删除中间一条、取消批量清空、重启后检查余下的两条，再确认清空，数据库中记录数变为零。比对三个 PDF 的原始字节和修改时间，均未改变。 |
| 失效路径 | 在 19 条记录中滚动到末尾，点击无法访问的路径，当前文档保持打开。删除失效记录后数据库剩余 18 条，正文仍可翻页。 |
| 翻页和滚动 | 在四种尺寸间通过按钮、快捷键、页码框和缩略图跳转，连续滚动可同时看到相邻两页。长文档可快速翻页和跳到第 600 页。 |
| 目录滚动条 | 将目录滑块拖到第 600 页，正文仍在第 1 页。点击轨道中部、用滚轮滚动一行，再点击第 301 页缩略图，正文跳至第 301 页。四页样本的缩略图能全部显示时，滚动条自动隐藏。 |
| 目录树 | 四页样本含 10 条书签，分为三级。展开子级后折叠再展开父级，可见条数从 10 变为 7 再恢复到 10。无目标分组可点标题折叠。切换到缩略图再切回，子级状态保留。无书签文档有明确提示，切回缩略图后可正常跳页。 |
| 书签定位 | 用直接目标、文档内 GoTo、命名目标跳转，当前页依次为 1、2、3、4、1。第一页“段落与留白”和“短行、中行与长行”的纵向锚点分别为该页高度的 64.65% 和 37.25%。另测了旋转页、改变窗口大小和迟到的定位结果。 |
| 长目录 | 将 600 条书签的列表拖到底部，切换两次视图后仍能看到末行，正文仍在首页。滚轮向上移一行，点击最后可见的书签，正文与高亮均定位到第 599 页。 |
| 缩放 | Ctrl + 滚轮将首页的渲染宽度从 1428 增至 1709 像素，选区仍覆盖原文。测试了加减按钮、重置、适合宽度、收起侧栏及缩小窗口。 |
| 文字选择 | 调试驱动跨行选中英文 53 个字符和中文 20 个字符，分别得到两个行框，中文未混入右栏。引擎测试核对了原文、正反向、跨页、页边空白、旋转页和无文字页。 |
| 打包与异常 | 已验证密码文档的输入与解锁、无效文件错误、缺少 DLL 时的修复提示。便携目录中的 EXE 退出码为 0，ZIP 内 22 项内容与目录逐项一致。 |

## 运行数据

| 场景 | 首张位图到达 | 位图缓存峰值 | 进程峰值工作集 | 释放图像数 |
| --- | ---: | ---: | ---: | ---: |
| GPUI 调试驱动，4 页交互 | 149 ms | 39.59 MiB | 371.34 MiB | 15 |
| GPUI 调试驱动，4 页三级书签 | 114 ms | 26.74 MiB | 232.27 MiB | 0 |
| GPUI 调试驱动，历史记录重开和单条删除 | 47 ms | 23.40 MiB | 217.02 MiB | 0 |
| GPUI 调试驱动，600 页压力测试 | 76 ms | 69.69 MiB | 343.05 MiB | 76 |
| GPUI 调试驱动，600 页缩略图滚动及跳转 | 69 ms | 44.59 MiB | 233.35 MiB | 2 |
| GPUI 调试驱动，600 条书签滚动及跳转 | 109 ms | 31.00 MiB | 204.75 MiB | 2 |
| GPUI 调试驱动，中英文搜索和单页旋转 | 135 ms | 26.74 MiB | 236.76 MiB | 4 |
| GPUI 调试驱动，整份旋转和拖选 | 111 ms | 26.77 MiB | 233.62 MiB | 8 |
| GPUI 调试驱动，600 页搜索 | 99 ms | 31.53 MiB | 215.80 MiB | 4 |
| GPUI 调试驱动，重开后恢复第 2 页 | 111 ms | 54.99 MiB | 277.99 MiB | 2 |
| GPUI 调试驱动，重开后恢复第 599 页 | 100 ms | 33.54 MiB | 218.65 MiB | 0 |
| Release 测试驱动，重开后恢复第 2 页 | 67 ms | 54.99 MiB | 308.62 MiB | 2 |
| Release 测试驱动，重开后恢复第 599 页 | 65 ms | 33.54 MiB | 201.29 MiB | 0 |
| Release 测试驱动，中英文搜索和单页旋转 | 33 ms | 26.74 MiB | 218.71 MiB | 4 |
| Release 测试驱动，整份旋转和拖选 | 36 ms | 26.77 MiB | 215.62 MiB | 8 |
| Release 测试驱动，600 页搜索 | 36 ms | 31.53 MiB | 199.98 MiB | 4 |
| 便携 Release，原生文件对话框及窗口消息 | 未埋点 | 未埋点 | 527.14 MiB | 未埋点 |

表中为各场景最近一次本机实测数据。独立 Release 测试驱动的数据沿用改名前的记录。调试驱动和发布版的输入速度、操作序列和截图开销不同，不宜据此比较两种构建的性能。600 页样本由同一页版式重复生成，页号不同，便于复现快速翻页和缓存淘汰，不能代表大型扫描件或复杂工程图纸。

首张位图耗时从发起打开请求算到窗口接收第一张正文位图，未计入进程启动和最终屏幕呈现。缓存只统计保留的 BGRA 字节数。进程工作集由 Windows 统计，包含渲染中的临时缓冲和框架等开销。释放计数为缓存移除旧图并向 GPUI 请求释放的次数，不代表显存已同步归还。

## 窗口截图

[重开后的位置](phase1/resume-after.png) · [历史记录中的页码](phase1/resume-list.png) · [第 599 页续读](phase1/resume-599.png)

[中文搜索](phase1/search.png) · [旋转后高亮](phase1/rotate.png) · [旋转后拖选](phase1/rotated-selection.png) · [第 600 条匹配](phase1/search-600.png)

[历史记录](phase1/history.png) · [确认清空](phase1/history-confirm.png) · [长列表和失效路径](phase1/history-missing.png)

[无文档状态](phase1/welcome.png) · [中文双栏拖选](phase1/chinese.png) · [Ctrl + 滚轮后保留选区](phase1/wheel.png) · [窄窗口适合宽度](phase1/narrow.png) · [目录独立滚动](phase1/directory.png) · [600 页文档末页](phase1/last.png)

[折叠分支](phase1/collapsed.png) · [三级书签跳转](phase1/bookmark-jump.png) · [页内段落定位](phase1/paragraph.png) · [第 599 页书签](phase1/outline-599.png) · [无书签状态](phase1/unmarked.png)

![三级书签与第 2 页双栏正文](phase1/bookmark-jump.png)

## 复现方法

使用 Python 3.11 及以上版本。调试驱动测试需要 `psutil`，生成长文档需要 `reportlab`，发布版文件对话框测试还需要 `pywin32`。随附的[无书签样本](../tests/fixtures/reader.pdf)和[多级书签样本](../tests/fixtures/bookmarks.pdf)可直接用于 Rust 测试。需要重新制作后者时，使用 `pypdf` 6 运行 `python tests/fixtures/make_bookmarks.py`。这些包只用于开发验证。

```powershell
if (Test-Path -LiteralPath .cargo-cache/registry) {
    $env:CARGO_HOME = Join-Path $PWD '.cargo-cache'
}
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace
cargo build --locked --features ui-test
python tests/window_smoke.py
python tests/window_smoke.py --history
python tests/window_smoke.py --progress
python tests/window_smoke.py --bookmarks
python tests/window_smoke.py --search
python tests/window_smoke.py --long-search
python tests/window_smoke.py --stress
.\packaging\windows\build.ps1 -Offline
python tests/windows_release.py
python tests/windows_progress.py
```

[调试驱动脚本](../tests/window_smoke.py) 通过标准输入操作本次测试启动的应用，日志和截图写入 `target`。压力测试自动生成 `target/长文档 600.pdf`。[发布版脚本](../tests/windows_release.py) 只向本次启动的进程窗口和文件对话框发送消息，退出后检查进程返回值。[便携版续读测试](../tests/windows_progress.py) 使用 `pywin32` 操作打包后的阅读器，再通过只读连接核对两次退出后的进度。运行这些脚本需要可用的图形桌面。

所有窗口测试仅为本次启动的进程设置独立的 `LOCALAPPDATA`。调试驱动及便携版续读测试使用 `target` 下的临时目录，文件对话框测试使用 `target/release-user`，不改动真实用户的历史记录。

在同一台机器上使用带测试驱动的独立 Release 构建，重复验证阅读进度、旋转、搜索和长文档。下面的命令把测试程序留在 `target/optimized-test`，再恢复普通 Release 构建。便携包不包含测试驱动。

```powershell
cargo build --release --locked --bin LexoraPDF --features ui-test,gpui-kit/driver-in-release
New-Item -ItemType Directory -Force -Path target/optimized-test | Out-Null
Copy-Item -LiteralPath 'target/release/LexoraPDF.exe','target/release/pdfium.dll' -Destination target/optimized-test
cargo build --release --locked --bin LexoraPDF
python tests/window_smoke.py --exe target/optimized-test/LexoraPDF.exe --search
python tests/window_smoke.py --exe target/optimized-test/LexoraPDF.exe --long-search
python tests/window_smoke.py --exe target/optimized-test/LexoraPDF.exe --history
python tests/window_smoke.py --exe target/optimized-test/LexoraPDF.exe --progress
python tests/window_smoke.py --exe target/optimized-test/LexoraPDF.exe --bookmarks
python tests/window_smoke.py --exe target/optimized-test/LexoraPDF.exe --stress
```

## 验证边界

便携版通过系统对话框打开 600 页文档，验证历史记录写入和单条删除。向该窗口发送目录、搜索、旋转、翻页和缩放操作后，窗口保持响应，退出码为 0。数据库从版本 1 到版本 2 的升级由 Rust 测试覆盖。退出后复查，历史和进度记录均为 0，SQLite 完整性检查通过。系统接口无法读取窗口像素，脚本跳过了便携版的书签行背景色断言。

搜索结果、旋转方向、选区和跳转通过带驱动的实际窗口日志和截图核验。改名前保存的调试版与独立 Release 测试版的 10 组截图中，中文搜索、旋转高亮、跨页跳转、大小写匹配、窄窗口、关闭搜索、旋转后的书签跳转和第 600 条匹配共 8 张逐字节一致。另两张拖选和转回原方向的截图经逐像素比较，差异仅在左侧缩略图区域，各颜色通道的最大差值为 2（范围 0 至 255）。正文和选区像素完全一致。

实际窗口测试使用 175% 显示缩放。100% 和 150% 的坐标换算由自动化测试覆盖，尚未在这两档系统缩放下重新运行桌面窗口。选区原文和高亮经过断言和截图核对，未对系统剪贴板进行回读。未在无开发环境的干净机器上验证安装，也未对 GPU 显存或长期运行作专项测试。
