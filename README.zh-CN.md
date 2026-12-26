# xclean

[English](README.md) | **简体中文**

[![CI](https://github.com/okayfine996/xclean/actions/workflows/ci.yml/badge.svg)](https://github.com/okayfine996/xclean/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/okayfine996/xclean)](https://github.com/okayfine996/xclean/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![MSRV](https://img.shields.io/badge/MSRV-1.89%2B-orange.svg)](Cargo.toml)

**xclean** 是一个快速、安全、带极简全屏 TUI 的多语言开发构建产物与全局缓存清理工具。*（原名 `rclean`。）*

![xclean demo](assets/demo.gif)

## 支持的语言生态

| 生态 | 项目标识文件 | 纯构建产物 (`--kind build`) | 依赖目录 (`--kind deps`) | 全局缓存 (`xclean cache`) |
| --- | --- | --- | --- | --- |
| **Rust** | `Cargo.toml` | `target`（支持自定义 `build.target-dir`） | — | `cargo/registry-cache`, `cargo/registry-src`, `cargo/git-checkouts`, `cargo/git-db`, `cargo/target-dir` |
| **Node / Web** | `package.json` | `.next`, `.nuxt`, `.turbo`, `.svelte-kit`, `.parcel-cache`, `.astro`, `.vite`, `.angular`, `.nx`, `.cache`, `.expo`, `coverage`, `.webpack`, `.rollup.cache`, `.docusaurus`, `storybook-static` | `node_modules` | `npm-cache`, `pnpm-store`, `yarn-cache`, `bun-cache` |
| **Python** | `pyproject.toml`, `setup.py`, `setup.cfg`, `requirements.txt`, `Pipfile`, `poetry.lock`, `uv.lock` | `__pycache__`（项目内递归收集）, `.pytest_cache`, `.mypy_cache`, `.ruff_cache`, `.tox` | `.venv`, `venv`（需含 `pyvenv.cfg` 或 `python` 可执行文件） | `pip-cache`, `uv-cache` |
| **Java / Kotlin / Android** | `pom.xml`, `build.gradle`, `build.gradle.kts`, `settings.gradle*` | `target`（Maven）, `.gradle`, `.cxx`（NDK）, `build`（需含 Gradle/Android 特征目录） | — | `gradle-cache`, `maven-repo` |
| **Swift / Xcode** | `Package.swift`, `Podfile`, `*.xcodeproj`, `*.xcworkspace` | `.build`（刻意跳过 `.swiftpm` 以保护 Xcode scheme 配置） | `Pods` | `xcode-derived-data`, `swiftpm-cache`, `cocoapods-cache` |
| **C / C++** | `CMakeLists.txt` | 任意含 `CMakeCache.txt` 的直接子目录，或 `cmake-build-*` | — | — |
| **Zig** | `build.zig` | `zig-out`, `.zig-cache`, `zig-cache` | — | `zig-cache` |
| **Flutter / Dart** | `pubspec.yaml` | `.dart_tool`, `build`（需存在 `.dart_tool` 或 Flutter 构建产物） | — | `pub-cache` |
| **.NET** | `*.csproj`, `*.fsproj`, `*.vbproj` | `obj`, `bin`（需存在 `obj/` 或 `bin/Debug` / `bin/Release`） | — | — |
| **Go** | — | — | — | `go-build-cache`, `go-mod-cache`（自动处理只读权限） |
| **System** | — | — | — | `homebrew-cache` |

## 核心特性

- **极简动态 TUI + 智能 CLI 双模式**：秒开界面，内置类 Mole 的交互动画（雷达状态点、扫描扫光条、缓动滚动数字、勾选高亮反馈、实时清理项目流、完成闪光提示），并将 `Projects`、`Caches` 与 `Apps` 集成到同一界面（`Tab` / `1` / `2` / `3` 切换，`l` 循环筛选语言，`c` 切换 `all`/`build`/`deps` 或软件分类）。传入 `-y`、`--dry-run`、`--json`、`--quiet`、`--no-tui` 或处于管道时自动切换为表格 CLI 模式。
- **专门的开发者软件清理（`xclean apps`）**：覆盖 6 大类共 36 款常用开发软件（IDE、Apple/Xcode、AI 工具、浏览器测试、容器/编译缓存、桌面开发工具），采用清晰的三级删除影响分级（`safe` / `re-dl` / `review!`），明确展示**精确目录路径、删除后会发生什么、哪些数据不会被碰**，并自动检测运行中的应用。绝不删除用户配置、插件、聊天记录、Docker/Colima 虚拟机磁盘、Android AVD、Xcode `Products` 与 Ollama 模型。
- **构建产物与依赖目录分离**：Node 和 Python 项目将纯构建缓存（`--kind build`）与下载依赖（`--kind deps`，标记 `[deps]`）拆开展示，可以放心只清 `.next` / `__pycache__`，保留 `node_modules` / `.venv`。
- **默认扫描用户主目录 + 当前目录**：不传参数直接运行 `xclean` 即扫描 `~` 与当前目录 `.`（若当前目录就是 `~` 则自动去重），自动跳过系统与媒体目录。
- **多语言 Monorepo 支持**：同一目录同时包含 `Cargo.toml` 与 `package.json` 时会分别识别；隐藏产物目录（`.venv`、`.next`、`.build`、`.gradle`、`.cxx`、`.dart_tool`）无需 `--include-hidden` 即可发现。
- **安全防误删**：
  - 严格校验项目标识文件与真实目录属性，**绝不跟随或删除符号链接**。
  - **绝不清理 `.swiftpm`**（避免误删提交到 Git 的 Xcode scheme 配置）。
  - 拒绝清理模糊目录（无 `pyvenv.cfg` 的 `venv`、无特征目录的 Gradle/Flutter `build/`、无 `CMakeCache.txt` 的 CMake 目录、无标识的 `target/`）。
  - 自动检测 Rust `.cargo-lock` 文件锁以及当前终端激活的 Python `$VIRTUAL_ENV`，**默认跳过正在使用的项目/虚拟环境**（`--include-locked` 可显式覆盖）。
  - 支持 `--trash` 移入系统废纸篓/回收站，并在删除前对每个路径做二次校验。
- **20 个全局缓存桶**：自动识别 `CARGO_HOME`、`CARGO_TARGET_DIR`、`PNPM_HOME`、`BUN_INSTALL_CACHE_DIR`、`UV_CACHE_DIR`、`GOCACHE`、`GOMODCACHE`、`GOPATH`、`PUB_CACHE`、`HOMEBREW_CACHE` 等环境变量。
- **工程化完备**：支持 `Ctrl+C` 优雅中断（退出码 `130`）、5 种 Shell 自动补全、结构化 JSON 输出。

## 安装

### Homebrew（macOS / Linux，推荐）

```sh
brew install okayfine996/tap/xclean
```

### 一键安装脚本（macOS / Linux）

```sh
curl -fsSL https://raw.githubusercontent.com/okayfine996/xclean/main/install.sh | sh
```

### Cargo 安装

```sh
cargo install --git https://github.com/okayfine996/xclean
```

### 从源码构建

```sh
git clone https://github.com/okayfine996/xclean.git
cd xclean
./install.sh --from-source
```

## 快速上手

```sh
# 在终端直接启动全屏 TUI（默认扫描 ~ 与 . 的全部主流语言项目）
xclean

# 仅扫描当前工作目录
xclean .

# 只清理纯构建产物（保留 node_modules、.venv、Pods）
xclean --kind build --dry-run ~/workspace

# 按语言筛选预览
xclean --lang rust,node --dry-run ~/workspace
xclean -l python,cpp ~/workspace

# 一键将 7 天前且大于 500MB 的产物移入废纸篓（保留最近 2 个项目）
xclean --trash --min-size 500MB --older-than 7 --keep-recent 2 -y ~/workspace

# 仅清理 Rust debug 缓存，保留 release 产物
xclean --lang rust --profile debug -y ~/workspace

# 查看或清理全局开发缓存
xclean cache --dry-run
xclean cache --lang node,python --dry-run
xclean cache --only cargo-registry-cache,npm-cache,uv-cache -y

# 查看或清理开发者软件缓存（IDE、AI 工具、Xcode、浏览器测试、容器、开发工具）
xclean apps --dry-run
xclean apps --dry-run -v                  # 展开每个精确目录、体积、影响与保留说明
xclean apps --category ide,ai --dry-run
xclean apps --only vscode,cursor,playwright -y
xclean apps --include-redownload --dry-run # 包含需重新下载的二进制/运行时
xclean apps --include-review --dry-run     # 包含 Xcode Archives（review!）

# 输出 JSON 报告（脚本/CI 集成）
xclean --dry-run --json ~/workspace
```

## 开发者软件清理（`xclean apps`）

`xclean apps` 面向 macOS / Linux / Windows 上 36 款常见开发者软件，只清理**边界清晰、无歧义**的缓存、日志、崩溃转储、自动更新包与可重建二进制文件。用户配置、扩展、数据库、对话记录、虚拟机磁盘（`Docker.raw`、`ext4.vhdx`、Colima Lima 磁盘）、Android AVD、Xcode `Products`、Claude 的 `downloads`/`paste-cache`/`shell-snapshots` 以及 Ollama 模型**绝不触碰**。

含有 ccache 配置（包括 `CCACHE_CONFIGPATH` 指定的配置文件）的编译缓存目录会被整体跳过，独立的缓存目录仍可清理。缓存与配置共用目录时，请使用 ccache 自带的缓存清理命令。

`Projects`、`Caches` 与 `Apps` 三个模块均采用统一的**三级删除影响模型**：
- **`safe`**：纯本地缓存或构建产物，下次启动/构建自动重建，无数据丢失、无需联网。
- **`re-dl`**：不丢失个人数据，但下次需要联网重新下载或执行安装命令（默认批量清理跳过，可通过 `--include-redownload` / `--only` 或 TUI 中按 `Space` 单独勾选）。
- **`review!`**：无法自动重建的产物（如 Xcode `.xcarchive` / dSYMs），默认批量清理跳过，需显式 `--include-review` / `--only` 或在 TUI 中核查后按 `Space` 勾选。

| 分类 | 支持软件 | 删除影响 |
| --- | --- | --- |
| **ide** | VS Code、VS Code Insiders、Cursor、Windsurf、Trae、Zed、JetBrains IDEs、Android Studio | `safe` |
| **apple** | Xcode 与 CoreSimulator 缓存/日志（不含由 `xclean cache` 管理的 `DerivedData` 及 `Products`） | `safe` |
| **apple** | Xcode DeviceSupport | `re-dl` |
| **apple** | Xcode Archives（`.xcarchive` 与 dSYMs） | `review!` |
| **ai** | Claude（`cache`/`debug`/`telemetry`）、Codex（`cache`/`log`）、Antigravity、Ollama 缓存/日志 | `safe` |
| **ai** | Codex Runtimes、Hugging Face Hub 缓存（支持 `HUGGINGFACE_HUB_CACHE` / `HF_HOME`） | `re-dl` |
| **browser** | Playwright、Puppeteer、Cypress、Selenium、Electron / electron-builder | `re-dl` |
| **container** | Docker Desktop 缓存/日志、OrbStack 缓存/日志、Colima 缓存、ccache / sccache、Dev CLI 缓存（`typescript`、`node-gyp`、`prisma`、`SwiftLint`） | `safe` |
| **container** | pre-commit Hooks（`PRE_COMMIT_HOME` / `~/.cache/pre-commit`） | `re-dl` |
| **tools** | Postman、Insomnia、Bruno、Warp、iTerm2、Slack、Discord、Figma | `safe` |

## TUI 快捷键

| 按键 | 功能 |
| --- | --- |
| `Tab` / `Shift+Tab` / `1` / `2` / `3` | 切换 `Projects`、`Caches` 与 `Apps` 标签页 |
| `↑` / `↓` 或 `j` / `k` | 上下移动光标（支持 `PageUp` / `PageDown`） |
| `i` | 打开详情弹窗，查看精确待删目录、体积、删除影响与保留数据说明 |
| `l` | 在已发现的语言生态间循环筛选（`Projects` 页） |
| `c` | 在 `Projects` 页循环筛选类型（`all` → `build` → `deps`），在 `Apps` 页循环筛选软件分类 |
| `Space` | 勾选 / 取消当前项目（锁定 Rust 项目或激活中的 `$VIRTUAL_ENV` 不可选） |
| `a` | 智能全选 / 取消全选当前可见可选项（`Apps` 页默认仅全选 `safe` 项） |
| `n` | 清空勾选 |
| `o` | 一键勾选超过 7 天未修改的可见项目 |
| `/` | 实时搜索过滤（`Projects` 与 `Apps` 页） |
| `s` | 切换排序方式（`size` → `age` → `name` → `files`） |
| `t` | 切换删除模式（永久删除 / 移入废纸篓） |
| `r` | 重新扫描项目、全局缓存与开发者软件缓存（带动画） |
| `Enter` | 打开确认弹窗并开始并行清理 |
| `?` | 查看完整快捷键与当前项目详情 |
| `q` / `Esc` / `Ctrl+C` | 退出（清理中按 `Esc` 可取消剩余任务） |

## 配置文件

```sh
xclean config init   # 生成默认配置文件
xclean config path   # 查看默认配置文件路径
xclean config show   # 查看当前生效配置
```

示例 `config.toml`：

```toml
default_paths = ["~/workspace", "~/projects"]
default_langs = ["rust", "node", "python"]   # 留空 = 全部支持生态
default_kind = "build"                       # "all" | "build" | "deps"
trash = true
min_size = "100MB"
older_than_days = 7
keep_recent = 2
sort = "size"
excludes = ["vendor", "archive*"]
protected = ["~/workspace/production-core"]
include_hidden = false
```

可通过环境变量 `XCLEAN_CONFIG` 或 `--config <PATH>` 指定自定义配置，或用 `--no-config` 忽略配置文件。

## Shell 自动补全

```sh
# Zsh
xclean completions zsh > "${ZDOTDIR:-$HOME}/.zfunc/_xclean"

# Bash
xclean completions bash > ~/.local/share/bash-completion/completions/xclean

# Fish
xclean completions fish > ~/.config/fish/completions/xclean.fish
```

## 常用参数

| 参数 | 说明 |
| --- | --- |
| `[PATHS]...` | 要扫描的根目录或直接指定的产物路径；未指定且未配置 `default_paths` 时默认扫描 `~` 与 `.` |
| `-l, --lang <ECOSYSTEM>` | 仅扫描/清理指定生态（逗号分隔或可重复：`rust`、`node`、`python`、`java`、`swift`、`cpp`、`zig`、`flutter`、`dotnet`、`go`、`sys`） |
| `--kind <KIND>` | 按产物类型过滤：`all` / `build` / `deps` |
| `-i, --interactive` | 强制进入全屏 TUI（要求 TTY） |
| `--no-tui` | 强制使用经典 CLI 模式 |
| `-y, --yes` | 跳过确认提示直接执行 |
| `-n, --dry-run` | 仅预览，不删除任何文件 |
| `--trash` | 移入系统废纸篓而非永久删除 |
| `-p, --profile <PROFILE>` | 仅清理 Rust `all` / `debug` / `release` / `doc` / `incremental` |
| `-d, --max-depth <N>` | 最大遍历深度 |
| `-m, --min-size <SIZE>` | 最小可回收体积（1024 进制：`B`/`K`/`M`/`G`/`T`） |
| `-o, --older-than <DAYS>` | 仅包含至少 `N` 天未修改的项目 |
| `-k, --keep-recent <N>` | 始终保留最近修改的 `N` 个项目 |
| `-e, --exclude <PATTERN>` | 排除目录名或 `*` 通配符（可重复） |
| `--include-hidden` | 遍历隐藏目录（仍跳过 `.git`/`.hg`/`.svn`） |
| `--include-locked` | 允许清理被 Cargo `.cargo-lock` 锁定的目录或当前激活的 Python `$VIRTUAL_ENV` |
| `--sort <FIELD>` | 排序：`size` / `age` / `name` / `files` |
| `-j, --jobs <N>` | 并行工作线程数（>= 1） |
| `-q, --quiet` | 仅输出错误与精简结果 |
| `-v, --verbose` | 显示加载的配置路径与扫描警告 |
| `--json` | 输出 JSON 报告（需配合 `--yes` 或 `--dry-run`） |
| `--no-color` | 禁用 ANSI 彩色输出 |

## 退出码

- `0`：执行成功（含无匹配目标、`--dry-run`、用户取消确认）
- `1`：部分或全部目标删除失败
- `2`：参数、配置或路径校验错误
- `130`：被 `Ctrl+C` 或取消信号中断

## 参与贡献

欢迎提交 Issue 和 PR！请阅读 [CONTRIBUTING.md](CONTRIBUTING.md)、[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) 与 [SECURITY.md](SECURITY.md)。

## License

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
