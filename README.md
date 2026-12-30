<p align="center">
  <img src="resources/LexoraPDF.svg" width="112" height="112" alt="LexoraPDF 标志" />
</p>

<h1 align="center">LexoraPDF</h1>

<p align="center"><strong>现代、轻量的 PDF 阅读器</strong></p>

LexoraPDF 是一款用 Rust 开发的 Windows 原生 PDF 阅读器。

<p align="center">
  <a href="https://github.com/BriMonzZY/LexoraPDF/releases/latest"><img alt="最新版本" src="https://img.shields.io/github/v/release/BriMonzZY/LexoraPDF?style=flat&amp;label=release&amp;color=blue" /></a>
  <a href="./LICENSE"><img alt="MIT 许可证" src="https://img.shields.io/badge/license-MIT-green?style=flat" /></a>
  <a href="https://github.com/BriMonzZY/LexoraPDF/releases"><img alt="累计下载量" src="https://img.shields.io/github/downloads/BriMonzZY/LexoraPDF/total?style=flat&amp;label=downloads&amp;color=orange" /></a>
  <a href="#直接运行"><img alt="支持 Windows x64" src="https://img.shields.io/badge/desktop-Windows%20x64-blueviolet?style=flat" /></a>
</p>

<p align="center">
  <a href="https://github.com/BriMonzZY/LexoraPDF/releases/latest">下载 LexoraPDF</a> ·
  <a href="#直接运行">使用指南</a> ·
  <a href="#配置和试用划词翻译">划词翻译</a> ·
  <a href="#编译和打包">编译和打包</a> ·
  <a href="./ARCHITECTURE.md">架构设计</a>
</p>

<p align="center">
  <a href="docs/phase1/bookmark-jump.png"><img src="docs/phase1/bookmark-jump.png" width="1200" alt="LexoraPDF 阅读界面，左侧展开三级书签，右侧显示第二页的双栏正文" /></a>
</p>

## 直接运行

从 [发布页](https://github.com/BriMonzZY/LexoraPDF/releases/latest) 选择安装版或便携版。两者都需要 Windows x64、Direct3D 11 和 Microsoft Visual C++ x64 运行库，都附带 `example.pdf` 供试读。

- 使用**安装版**时，运行文件名以 `Setup.exe` 结尾的安装包，按提示安装到当前账户。默认目录为 `%LOCALAPPDATA%\Programs\LexoraPDF`，安装后可以从开始菜单启动。手动升级时请先退出阅读器，再运行新版安装包并沿用原目录。
- 使用**便携版**时，将 x64 ZIP 整体解压，双击 `LexoraPDF.exe`。保留程序同目录下的 `pdfium.dll`。

### 卸载与清除数据

先关闭阅读器，在 Windows「设置 → 应用 → 已安装的应用」中卸载 LexoraPDF，或双击安装目录里的 `Uninstall.exe`。

**默认保留用户数据。** 如需清除，勾选「同时清除当前账户的所有 LexoraPDF 用户数据」并再次确认。此操作会清除阅读历史、进度、主题、翻译设置和已保存的 API 密钥。**安装版与便携版共用这些数据**，清除后两者都会受到影响。你的 PDF 文档、其他 Windows 账户的数据和旧版 `PDFReader` 数据库会保留。主动清除后，重装不会自动导回旧版历史。

### 常用操作

| 目的 | 操作 |
| --- | --- |
| 打开、关闭 | 点击工具栏的文件夹图标、按 Ctrl + O 或将 PDF 拖入窗口。Ctrl + W 关闭文档。 |
| 打印与预览 | 点击文件夹右侧的打印机图标或按 Ctrl + P。在 Windows 11 打印窗口右侧翻页预览，调整纸张大小或方向后可查看更新的布局。按住 Shift 点击或按 Ctrl + Shift + P 可直接预览并选中当前页。确认打印机、份数和页码范围后点击“打印”。逐页输出时按 Esc 取消。 |
| 继续阅读 | 再次打开 PDF 即可恢复上次的页码、横纵滚动位置、缩放和逐页旋转角度。 |
| 历史记录 | 初始页左侧直接显示最近打开的 PDF 和上次读到的页码，点击文件名继续阅读。阅读时可点击工具栏“历史”或按 Ctrl + H 查看记录，按 Esc 返回文档。 |
| 删除记录 | 点击对应行右侧的垃圾桶可直接删除单条。“清空记录”需要再确认，按 Esc 可取消。两种操作都会保留原 PDF 文件。 |
| 定位页码 | 上一页、下一页、左右方向键、Page Up / Page Down 或侧栏缩略图。Ctrl + G 或点击页码框，输入页码后回车。 |
| 浏览 | 在空白处或图片上按住左键可拖动页面，在文字上也可按住中键平移。拖动时光标变为抓握的手，松开后恢复为箭头或 I 形。可用滚轮、上下键、空格、Shift + 空格、Home / End 浏览，Shift + 滚轮横向移动。 |
| 页面右键菜单 | 在 PDF 页面上单击右键，可围绕点击位置放大、缩小，或选择“适应页面高度”“适应页面宽度”。按 Esc 或点击菜单外可关闭菜单。 |
| 改变倍率 | Ctrl + 滚轮以鼠标位置为中心，或使用加减按钮和 Ctrl + 加减号。点击百分比或按 Ctrl + 0 恢复 100%，Ctrl + 2 适合宽度。 |
| 旋转页面 | 点击工具栏的旋转箭头，或按 Ctrl + R 顺时针旋转当前页 90°，Ctrl + Shift + R 逆时针旋转 90°。按住 Shift 点击箭头，可对全部页面做同方向旋转。 |
| 搜索文字 | 点击“搜索”或按 Ctrl + F，输入文字后自动搜索。点击 Aa 切换“区分大小写”，点击 Aa 右侧的按钮切换“整词匹配”。按 Enter 或 F3 跳到下一处，按 Shift + Enter 或 Shift + F3 回到上一处。Esc 关闭搜索。 |
| 选择文字 | 鼠标移到可选文字上时显示 I 形光标。按住左键正向或反向拖选，可跨行和跨页。双击可选英文单词或单个汉字。选中文字后，可在页面上右击并选择菜单首项“复制”，或按 Ctrl + C 复制原文。 |
| 软件设置 | 点击工具栏齿轮或按 Ctrl + 逗号，左侧可切换“通用设置”和“翻译设置”。按 Esc 关闭。 |
| 主题 | 在“通用设置”中选择“跟随系统”（默认）、“浅色”或“深色”。切换后立即生效并自动保存，PDF 页面和缩略图保留原色。 |
| 检查更新 | 在“通用设置”中点击“检查更新”。发现更新的正式版后，阅读器会显示下载进度，校验通过后自动覆盖当前版本并重启。 |
| 划词翻译 | 已配置 API Key 时默认开启。点击顶栏“划词翻译”按钮可切换开关，深蓝色表示已开启。拖选或双击文字，松开左键即可查看译文。在浮窗内拖选文字后按 Ctrl + C 复制所选译文。点击“复制译文”可复制全文。按 Esc 关闭浮窗，再按一次清除选区。 |
| 调整译文浮窗 | 按住顶部标题栏拖动浮窗，拖动边缘或角落调整大小。双击边缘或角落可恢复自动位置和大小。下次划词时重新适配。 |
| 切换目录 | 点击打印按钮右侧的侧栏图标显示或隐藏目录。在侧栏顶部切换“缩略图”和“目录树”。两个列表都支持滚轮、拖动滑块和点击轨道，滚动列表时正文保持原位。 |
| 调整目录宽度 | 左右拖动目录栏右侧的分隔线，双击分隔线恢复默认宽度。“缩略图”和“目录树”在当前窗口中分别记住各自的宽度。 |
| 浏览书签 | 点击箭头展开或折叠分支，点击标题或页码跳到对应页或页内位置。没有跳转目标的分组可以点击标题展开。切换视图会保留展开状态和各自的滚动位置。 |

随包的 `example.pdf` 包含三级书签。在“目录树”中展开“行长对比”，或点击“段落与留白”试用页内定位。未嵌入书签的 PDF 会显示“此 PDF 没有书签”，可切回缩略图浏览。

主题可离线切换。只有点击“检查更新”时，阅读器才会向 GitHub 查询版本。更新请求不会发送 PDF 内容、阅读历史或翻译密钥。

**安装版和便携版都支持原地更新。** 更新前请完成打印、保存或取消翻译设置草稿，并确保程序目录可写。阅读器会校验下载包的大小、SHA-256、架构和版本号，只替换 `LexoraPDF.exe` 和 `pdfium.dll`，保留文档和用户数据。重启后会重新打开当前 PDF，加密文档需要重新输入密码。更新失败时可重试或点击“手动下载”前往发布页。

![软件设置中的主题与更新](docs/settings/general.png)

### 配置和试用划词翻译

1. 打开“软件设置”，在左侧选择“翻译设置”。未配置密钥时，点击“划词翻译”也可直接进入此页。默认填入 [DeepSeek](https://api-docs.deepseek.com/zh-cn/) 的 `https://api.deepseek.com` 和 `deepseek-flash`。也可改用其他兼容服务，地址需使用 HTTPS，并保留服务商要求的路径，例如 `https://api.openai.com/v1`。程序会补齐 `/chat/completions`。
2. 输入自己的 API Key。源语言默认自动识别，目标语言默认简体中文。可选简体中文、繁体中文、英语、日语或韩语。译文字号默认 16 px，支持 12–32 px 步进调节，仅修改字号会立即更新已打开的译文浮窗且不重复请求模型。测试后或重新打开已配置的设置页时，密钥框显示固定数量的圆点。直接保存会沿用密钥，输入新密钥再保存即可替换。
3. 可在“系统提示词”中编辑翻译要求，例如增加“保留 SNN 和 FPGA 等缩写”。发送时，`{源语言}` 和 `{目标语言}` 会替换成所选语言，省略的语言会自动补在末尾。点击“恢复默认”可还原提示词。提示词随配置以明文保存在本机，请勿在其中填写密钥。
4. 点击“测试连接”会将当前提示词和固定短句 `Hello, world!` 发给模型，可能产生费用。成功后显示收到完整回复的延迟（毫秒）。切换设置页会保留翻译草稿。点击“保存”应用翻译设置，点击“取消”或关闭窗口会放弃未保存的翻译编辑。
5. 打开随包的 `example.pdf`。保存 API Key 后顶栏“划词翻译”已默认开启，从第一页的 “A page” 拖选到第二行末尾的 “land.”，松开鼠标即可查看中文译文。浮窗只显示译文，原文在 PDF 中保持高亮。要翻译第二页的中文，可将目标语言改为英语。

**开启后，新选中的文字会发送给所配置的服务商，可能消耗 API 额度。** 已保存密钥时启动即默认开启，未配置密钥时保持关闭；开关跨文档沿用，可随时在顶栏关闭。阅读敏感文档前请核对开关。普通复制、仅浏览文档和缓存命中不会请求模型。已发出的请求即使关闭浮窗也可能计费。服务出错时可继续阅读和复制原文，也可在浮窗中修改设置或手动重试。

API Key 默认只在当前进程中保留。勾选“记住密钥”并保存后，Windows DPAPI 按当前用户加密密钥，密文保存至 `%LOCALAPPDATA%\LexoraPDF\credentials`。同一服务可留空沿用密钥，换地址需要重新输入。点击“删除密钥”并确认会清除当前配置的密钥并关闭划词翻译。清空阅读历史会保留翻译设置。

浮窗按译文长度自动展开。拖动标题栏可将译文移到原文旁边，滚动页面时浮窗仍跟随选区。选区离开视口后，浮窗暂时隐藏。只有译文超出阅读区或手动缩小后放不下时，才需要在浮窗内滚动。移动或调整大小不会重新请求翻译。“复制译文”始终复制全文。

成功的小段译文仅缓存在当前文档的内存中，切换或关闭文档、保存设置时清空。详见 [第三阶段验证记录](docs/phase3.md)。

![翻译设置窗口，可在语言选项下编辑系统提示词](docs/settings/translation.png)

### 旋转与搜索

在随包样本中搜索“阅读”可找到第二页的两处文字。橙色标出当前结果，黄色标出其余结果。可点击搜索框旁的上下箭头循环跳转。旋转后，缩略图、选区和搜索标记会一起更新。关闭文档后保留旋转角度，清除搜索内容，原文件保持不变。

“整词匹配”默认关闭，可与“区分大小写”一起使用。例如，在随包样本中搜索 `read`，开启整词匹配后只会找到 `read` 和 `Read`，再开启区分大小写则只会找到 `read`。

搜索按页读取 PDF 文字层，扫描期间可以继续阅读。每次最多保留前 50,000 处匹配，达到上限会提示。图片中的文字需要文档已有可搜索的文字层。

![在第二页搜索中文并高亮两处结果](docs/phase1/search.png)

### 阅读进度与本地历史记录

阅读器在浏览时自动保存进度，切换文件、关闭文档和退出窗口时补存最后一次操作。再次打开时，固定倍率会原样恢复，适应页面高度或宽度时会按新窗口重新计算倍率。若窗口尺寸变化，阅读器会尽量保持原来的页内位置，超出滚动范围时停在边界。

阅读进度按 PDF 文件内容识别。文件改名或移动后，从新路径打开仍可续读。内容完全相同的副本共享进度。原路径换成另一份文件时，新文件不会套用旧进度。

对至少 16 MiB 的 PDF，阅读器会检查文件版本。没有可能匹配的进度时先显示首页，首次保存进度时再在后台读取完整文件。文件未变时，再次打开可直接复用已核验的内容指纹。升级后第一次恢复旧进度、从新路径打开副本时，可能需要先读完整份 PDF 才能确认阅读位置。

成功打开的 PDF 按最近打开顺序排列。重复打开同一路径会将其移到首位，位于不同文件夹的同名文件分别列出。若文件已移动或无法访问，阅读器会保留当前文档并提示重新选择文件。历史记录中的失效条目仍可删除。

数据库位于 `%LOCALAPPDATA%\LexoraPDF\history.sqlite3`，保存历史条目、绝对路径、打开时间、内容指纹、阅读进度、主题偏好以及翻译服务地址、模型、语言、译文字号、系统提示词和可选凭据引用。密码、API Key、PDF 正文、选区、译文和搜索词不会写入数据库。首次创建数据库时，LexoraPDF 会自动导入旧版的历史和已有进度。旧数据库保留原样，之后的修改和清空操作只影响新库。

删除同一内容的最后一条历史记录时会一并清除进度。清空历史记录会清除全部进度。若希望从头阅读，可以按 Home 回到首页。

![历史记录显示两份 PDF 的上次阅读页码](docs/phase1/resume-list.png)

## 编译和打包

需要 Rust stable MSVC、Visual Studio C++ x64 工具链和 Windows SDK。项目的 `rust-toolchain.toml` 只为此目录选用 MSVC。工作区包含依赖锁文件和配套 PDFium，构建脚本会把 DLL 复制到可执行文件旁。

在项目根目录用 PowerShell 运行。首次获取依赖需要网络。本机已在项目目录缓存依赖，可以复用。

```powershell
if (Test-Path -LiteralPath .cargo-cache/registry) {
    $env:CARGO_HOME = Join-Path $PWD '.cargo-cache'
}
cargo run --locked -- tests/fixtures/bookmarks.pdf
cargo test --locked --workspace
.\packaging\windows\build.ps1
```

发布新版本前，将根目录 `Cargo.toml` 中的 `workspace.package.version` 与发布标签对应（例如 `0.3.1` 对应 `v0.3.1`），同步更新 `Cargo.lock`。程序文件属性、安装包和更新检查均使用该版本号。打包脚本校验 DLL 的 SHA-256，构建不带测试驱动的 Release，并输出 `dist/LexoraPDF-x64` 与同名 ZIP。

请在 GitHub 正式版中上传一份脚本生成的 ZIP，可保留文件名 `LexoraPDF-x64.zip` 或改为 `LexoraPDF_<版本号>_x64.zip`（如 `LexoraPDF_0.3.1_x64.zip`）。应用内更新依赖 GitHub 为该文件提供的 `sha256:` 摘要。仅发布安装程序时，用户需要手动下载。

要同时生成 `dist/LexoraPDF-x64-Setup.exe`，运行以下命令。

```powershell
.\packaging\windows\build.ps1 -Installer
```

脚本优先使用本机的 [NSIS](https://nsis.sourceforge.io/Download) 编译器，也可以通过 `-MakeNsis 'D:\NSIS\makensis.exe'` 指定路径。未找到时，脚本下载 NSIS 3.13 便携版到 `target/installer-tools`，校验 SHA-256 后解压。依赖和编译器已齐备时可加 `-Offline`。引擎版本和许可来源见 [随包说明](packaging/windows/NOTICE.md)。

在尚未安装 LexoraPDF 的 Windows 测试账户中运行 `python tests/windows_installer.py`，验证安装、覆盖更新、阅读样例、卸载和数据清除。测试临时注册当前账户的卸载项及开始菜单快捷方式，阅读和清除操作使用独立的临时数据目录。窗口测试所用的 Python 与开发依赖见 [验证记录](docs/phase1.md)。

在 Windows 桌面上，先执行 `cargo build --locked --features ui-test`，再运行 `python tests/settings_smoke.py` 和 `python tests/update_smoke.py`。测试使用临时配置和本地 HTTPS 服务验证主题保存、更新进度、校验失败和翻译设置，无需真实 API 密钥。完整更新测试只替换临时目录中的程序副本，并检查重启后能否恢复阅读位置。

在带有打印机的 Windows 11 桌面上，使用同一测试构建运行 `python tests/windows_print_preview.py` 可验证系统预览、翻页、取消和再次打开。测试不会提交打印任务。

## 当前实现

| 模块 | 职责 |
| --- | --- |
| [reader-core](crates/reader-core/src/lib.rs) | 页面尺寸、位图上限、命中点和选区数据。 |
| [reader-view-logic](crates/reader-view-logic/src/lib.rs) | 连续布局、可见页、定点缩放、页面旋转、书签层级和页内定位。 |
| [reader-app](crates/reader-app/src/lib.rs) | 文档接口、Tokio 调度、逐页搜索、翻译请求校验和会话缓存。 |
| [reader-ai](crates/reader-ai/src/lib.rs) | 通过 HTTPS 调用 Chat Completions，校验译文、分类错误，使用 Windows DPAPI 保护可选的本机凭据。通过独立客户端查询 GitHub 正式版、下载并校验更新包。 |
| [reader-store](crates/reader-store/src/lib.rs) | 在专用线程中迁移 SQLite 数据库，管理阅读历史、进度、主题和翻译配置。 |
| [reader-pdf](crates/reader-pdf/src/lib.rs) | 文档线程独占 PDFium，通过绝对路径加载 DLL，渲染 BGRA，读取书签、页内目标、文字和行框。 |
| [LexoraPDF](crates/reader-desktop/src/reader) | GPUI Kit 组件、窗口事件、缩略图与目录树、缓存、选区和搜索高亮。 |

- 固定倍率范围为 20% 到 600%。位图缓存上限为 128 MiB，每幅位图上限为 32 MiB，单边最多 4096 像素。高倍率下可能限制清晰度，状态栏会提示。
- 目录树按原文顺序显示嵌入的 PDF 书签。仅支持本文档内的跳转，保留当前缩放设置。不会打开书签中的外部地址或文件。书签超过 10 万条或标题合计超过 16 MiB 时会在侧栏提示，缩略图和正文仍可使用。
- 单次选择最多跨 64 页。对按行交错的规则双栏，按连续多行的栏间空隙判断阅读顺序。复杂表格、不规则多栏仍可能需要分段选取。
- 纯图片页可正常显示。当前支持划词翻译，单次选文上限为 64 KiB（UTF-8）。全文翻译和 OCR 尚未接入。
