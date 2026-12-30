# LexoraPDF · Windows x64

安装版可从开始菜单启动，默认安装目录为 `%LOCALAPPDATA%\Programs\LexoraPDF`。便携版请将压缩包整体解压，保留同目录下的 `LexoraPDF.exe` 和 `pdfium.dll`。启动后按 Ctrl + O，或将 `example.pdf` 拖入窗口。阅读支持离线使用，原 PDF 始终只读。运行环境需要 Windows x64、Direct3D 11 和 Microsoft Visual C++ x64 运行库。

## 卸载与清除数据

关闭所有 LexoraPDF 窗口后，双击安装目录中的 `Uninstall.exe`，也可以从 Windows 设置的「已安装的应用」卸载。默认保留用户数据。

勾选「同时清除当前账户的所有 LexoraPDF 用户数据」并再次确认，会永久清除阅读历史、进度、主题、翻译设置和保存的 API 密钥。安装版与便携版共用这些数据。清除操作保留你的 PDF 文档、其他 Windows 账户的数据和旧版 `PDFReader` 的原始数据库。清除后再次启动不会重新导入旧版历史。

## 软件设置

点击工具栏齿轮或按 Ctrl + 逗号打开“软件设置”。在“通用设置”中选择“跟随系统”（默认）、“浅色”或“深色”。主题立即生效并自动保存，PDF 页面和缩略图保留原色。

点击“检查更新”查询 GitHub 上的最新正式版。检查时不会发送文档内容或翻译密钥。发现新版后，点击“前往下载”在浏览器中打开发布页。安装版请退出阅读器后运行新版安装包，沿用原目录更新。便携版请下载并解压新版 ZIP。

## 划词翻译

在“软件设置”的左侧选择“翻译设置”。填写兼容 OpenAI Chat Completions 的 HTTPS 根地址、模型和自己的 API Key，选择语言后保存。默认预填 DeepSeek 的地址与模型，不含密钥。“测试连接”只发送固定短句，可能计费，成功后显示完整请求的延迟（毫秒）。

划词翻译默认关闭。开启后，拖选或双击文字，在松开左键时将选文发送给所配置的服务商，可能产生费用。敏感文档请保持关闭。在浮窗内拖选文字后按 Ctrl + C 复制所选译文。未选中译文时，Ctrl + C 复制原文。点击“复制译文”可复制完整译文。按 Esc 可关闭浮窗。

API Key 默认仅在当前进程中使用。勾选“记住密钥”并保存后，Windows DPAPI 为当前用户加密密钥，密文存放在 `%LOCALAPPDATA%\LexoraPDF\credentials`。更换服务地址需重新输入密钥。要清除密钥，请在翻译设置里点击“删除密钥”并确认。清空阅读历史不会删除翻译设置。

## 阅读操作

用 Page Up / Page Down 翻页，Ctrl + G 输入页码，回车跳转。滚轮连续滚动，Ctrl + 滚轮缩放，Ctrl + 2 适合宽度，Ctrl + 0 恢复 100%。左键拖选，Ctrl + C 复制，Esc 清除选区。没有文字层的页面无法选中文字。

点击“打开文件”右侧的打印机图标或按 Ctrl + P，在 Windows 11 打印窗口右侧翻页预览。调整纸张大小或方向后，预览会更新。按住 Shift 点击或按 Ctrl + Shift + P 可直接预览并选中当前页。确认打印机、份数和页码范围后点击“打印”。逐页输出时按 Esc 取消。

打印保留页面旋转，按比例居中适应纸张，不包含选区、搜索高亮和译文浮窗。系统不支持原生预览接口时，阅读器会使用原有打印对话框。

按 Ctrl + R 将当前页顺时针旋转 90°，Ctrl + Shift + R 逆时针旋转 90°。按住 Shift 点击任一旋转箭头可旋转所有页面。

再次打开同一份 PDF 时，阅读器会自动恢复页码、横向和纵向滚动位置、缩放比例以及各页旋转角度。选择“适合宽度”后，会按当前窗口宽度重新排版。进度自动保存在本机，原文件保持不变。

按 Ctrl + F 搜索 PDF 文字，点击 Aa 区分大小写。按 Enter 或 F3 前往下一处，Shift + Enter 或 Shift + F3 返回上一处，Esc 关闭搜索。橙色标出当前结果，黄色标出其余结果。每次最多显示前 50,000 处匹配。可在随附样本中搜索“阅读”试用。

点击“目录”显示或隐藏侧栏。点击“缩略图”按页浏览，点击“目录树”查看 PDF 内嵌书签。用箭头展开或折叠分支，点击标题或页码跳转。随附样本包含三级书签，可以在“屏幕阅读”下展开“行长对比”试用。书签仅在当前 PDF 内跳转。

点击“历史记录”或按 Ctrl + H 查看文件及上次阅读页码。点击文件名继续阅读，点击行末的垃圾桶删除单条记录。内容完全相同的文件共享阅读进度，删除最后一条相关记录会清除这份进度。点击“清空记录”并确认可清除全部历史和进度。数据库位于 `%LOCALAPPDATA%\LexoraPDF\history.sqlite3`，保存文件路径、最近打开时间、内容指纹和阅读进度。删除记录会保留原 PDF。

LexoraPDF 首次创建数据库时会自动导入旧版的打开历史和已有进度。旧数据库保留原样。新版内的删除或清空操作只影响新数据库。

## 引擎与第三方组件

- PDFium 151.0.7891.0，Windows x64，无 V8 或 XFA 扩展。来源为 [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F7891)，本项目取自 [pypdfium2 5.10.1](https://pypi.org/project/pypdfium2/5.10.1/) Windows x64 包的 `pypdfium2_raw`，保留原始 `version.json` 和对应的许可文件。SHA-256 为 `E66BD5AEFC2829F12EF41227F83A6EC6D60673EC77EF64153A05E7FFBAE9072E`。
- [pdfium-render 0.9.8](https://docs.rs/pdfium-render/0.9.8/pdfium_render/) 通过 `pdfium_7881` 接口动态加载上述 DLL。DLL 的构建号和 Rust 绑定的接口基线分别固定。
- 使用 [GPUI Kit 1.1.0](https://github.com/longbridge/gpui-kit/tree/v1.1.0)、GPUI 0.3.0 及 GPUI Kit Assets 提供的 Lucide 图标。阅读器的版式参考 [Argus 的浅色界面](https://github.com/Ray-lea/Argus/blob/8224a9afe3974e3826903db49c4b320aaf525386/docs/images/screenshot-light.png)，应用代码与书页标志独立实现。
- `LICENSE` 为 LexoraPDF 项目许可，`licenses/pdfium` 含 PDFium 和相关第三方库声明，`licenses/LICENSE-LUCIDE` 为工具栏图标许可，`licenses/rust.txt` 记录本次构建解析到的 Rust 包、声明的许可和包内附带的许可文本。
