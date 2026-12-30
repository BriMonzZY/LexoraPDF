# 仓库贡献指南

## 项目结构与模块划分

LexoraPDF 是一款基于 Rust 和 GPUI Kit 开发的 Windows x64 PDF 阅读器。工作区的七个 crate 均位于 `crates/` 目录下。

- `reader-desktop/src/reader/` 负责处理窗口事件、界面绘制和打印。
- `reader-core` 定义共享类型。将布局、缩放和选区计算放在 `reader-view-logic` 中，避免依赖 GPUI。
- `reader-app` 协调文档处理、搜索和翻译。仅在 `reader-pdf` 的文档线程中使用 PDFium 句柄。
- `reader-ai` 负责 HTTPS 通信和凭据管理。`reader-store` 使用 SQLite 保存阅读历史、进度和设置。

`resources/` 存放图标和光标。`packaging/windows/` 包含 PDFium、许可证和发布脚本。`tests/` 存放 Python 冒烟测试脚本，其子目录 `fixtures/` 存放 PDF 样本。

## 构建、测试与开发命令

请先安装 Rust 稳定版 MSVC 工具链、Visual Studio C++ x64 构建工具和 Windows SDK，然后在仓库根目录下使用 PowerShell 运行以下命令。

| 命令 | 用途 |
| --- | --- |
| `cargo build --locked` | 构建桌面应用，并将 `pdfium.dll` 复制到可执行文件所在目录。 |
| `cargo run --locked -- tests/fixtures/bookmarks.pdf` | 打开带有多级书签的 PDF 样本。 |
| `cargo test --locked --workspace` | 运行全部七个 crate 的测试。 |
| `.\packaging\windows\build.ps1` | 校验 PDFium，并将便携版打包到 `dist/` 目录。 |

## 代码风格与命名规范

Rust 和 Python 代码均使用 4 个空格缩进。模块和函数使用 `snake_case`，Rust 类型使用 `UpperCamelCase`，常量使用 `SCREAMING_SNAKE_CASE`。面向用户的提示信息统一使用中文。

使用 `cargo fmt --all --check` 检查代码格式。运行 `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` 进行静态检查。

## 测试指南

在相关代码旁的 `#[cfg(test)]` 模块或 `src/tests.rs` 中添加回归测试。每个 `#[test]` 函数的名称应描述预期行为，例如 `hidden_when_all_rows_fit`。项目未设置最低测试覆盖率。

修改界面后，请在可交互的 Windows 桌面环境中测试，并确保已安装 Python 3.11 及以上版本、`psutil`、`pywin32` 和 `cryptography`。先运行 `cargo build --locked --features ui-test`，再运行 `python tests/window_smoke.py`。可在后一条命令末尾添加 `--search`、`--history` 或 `--translation`，单独运行对应的测试套件。翻译测试使用本地 HTTPS 测试服务。请勿将真实 API 密钥写入脚本或日志。

## 提交与拉取请求指南

### Git 提交流程

1. 按用户指定的范围操作。仅要求撰写提交信息时，只提供草稿，不暂存、提交或推送。要求提交时创建本地提交，明确要求推送时再执行 `git push`。
2. 使用 `git status -sb`、`git diff` 和 `git diff --cached` 核对改动。用 `git add -- <文件路径>` 逐项暂存本次任务相关的文件，保留其他改动及其暂存状态。提交前检查 `git diff --cached --check` 和 `git diff --cached --stat`，确保提交范围正确。
3. 使用以动词开头的简短中文标题，必要时在正文中分条说明改动和测试结果。保留 Git 原有作者信息，**每次提交都将 [Codex](https://github.com/codex) 列为联合贡献者**。在标题或正文后空一行，将下面的署名单独放在提交信息末尾，且只写一次。

   ```text
   Co-authored-by: Codex <267193182+codex@users.noreply.github.com>
   ```

4. 创建提交后，使用 `git log -1 --format='%h %s%n%(trailers:key=Co-authored-by)'` 核对提交号、标题和联合署名。
5. 推送前用 `git branch -vv` 核对上游分支。当前本地 `master` 跟踪 `origin/main`，该映射下使用 `git push origin HEAD:refs/heads/main`。推送后比对 `git rev-parse HEAD` 与 `git ls-remote origin refs/heads/main` 的提交号，再用 `git status -sb` 检查工作区，向用户报告提交链接、目标分支和联合署名。

### 拉取请求

在拉取请求中说明行为变化，附上相关议题的链接，并列出已执行的检查。若界面有可见变化，请附上修改前后的对比截图。
