# rclean

[English](README.md) | **简体中文**

[![CI](https://github.com/okayfine996/rclean/actions/workflows/ci.yml/badge.svg)](https://github.com/okayfine996/rclean/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/okayfine996/rclean)](https://github.com/okayfine996/rclean/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![MSRV](https://img.shields.io/badge/MSRV-1.89%2B-orange.svg)](Cargo.toml)

**rclean** 是一个快速、安全、带极简全屏 TUI 的 Rust 构建产物与 Cargo 全局缓存清理工具。

```text
◆ rclean  Targets 3 (9.58 GB) │ Cache 2.84 GB  ·  2 sel (8.73 GB)  [Trash]
────────────────────────────────────────────────────────────────────────────
          SIZE       AGE  PROJECT
› [✓]  5.20 GB   13m ago  blaze [ws]  ~/workspace/blaze
  [✓]  3.53 GB  just now  tabula [custom]  ~/workspace/Tabula/target
  [ ]   865 MB  just now  rclean  .
────────────────────────────────────────────────────────────────────────────
debug 6.10 GB · release 2.40 GB · inc 1.08 GB
Tab switch  Space select  a all  t mode  Enter clean  ? help  q quit
```

## 核心特性

- **极简动态 TUI + 智能 CLI 双模式**：秒开界面，内置类 Mole 的交互动画（雷达状态点、扫描扫光条、缓动滚动数字、勾选高亮反馈、实时清理项目流、完成闪光提示），并把 `Targets` 与 `Cargo Cache` 集成到同一界面（`Tab` 一键切换）。传入 `-y`、`--dry-run`、`--json`、`--quiet`、`--no-tui` 或处于管道时自动切换为精致的 CLI 表格模式。
- **默认扫描用户主目录 + 当前目录**：不传参数直接运行 `rclean` 即扫描 `~` 与当前目录 `.`（若当前目录就是 `~` 则自动去重），并自动跳过主目录下的系统与媒体目录（`Library`、`Applications`、`Movies`、`Music`、`Pictures`、`Downloads`、`AppData` 等）。
- **安全防误删**：
  - 严格校验 `Cargo.toml` 与真实目录属性，**绝不跟随或删除符号链接**，不会误删 Maven/Java `target`。
  - 自动检测 `.cargo-lock` 文件锁，**默认跳过正在编译中的项目**（`--include-locked` 可显式覆盖）。
  - 支持 `--trash` 移入系统废纸篓/回收站，降低误删风险。
  - 删除前二次校验，避免扫描到删除之间路径被替换。
- **精准洞察**：
  - 识别 Cargo `[workspace]` 与 `.cargo/config.toml` 中的自定义 `build.target-dir`。
  - 统计 `debug` / `release` / `doc` / `incremental` / `other` 各分量体积，并支持 `--profile` 定向清理。
  - Unix 下自动对硬链接去重，避免虚高估算可释放空间。
- **持久化配置与规则**：支持 `config.toml` 配置默认目录、过滤条件、保护清单 `protected` 与默认删除模式。
- **全局 Cargo 缓存清理**：内置 `rclean cache` 子命令，可单独查看和清理 `registry/cache`、`registry/src`、`git/checkouts`、`git/db`。
- **工程化完备**：支持 `Ctrl+C` 优雅中断（退出码 `130`）、5 种 Shell 自动补全、结构化 JSON 输出。

## 安装

### 方式 1：Homebrew（macOS / Linux，推荐）

```sh
brew install okayfine996/tap/rclean
```

或先添加 Tap：

```sh
brew tap okayfine996/tap
brew install rclean
```

升级或卸载：

```sh
brew upgrade rclean
brew uninstall rclean
brew untap okayfine996/tap   # 可选：移除 Tap
```

### 方式 2：一键安装脚本（macOS / Linux）

```sh
curl -fsSL https://raw.githubusercontent.com/okayfine996/rclean/main/install.sh | sh
```

### 方式 3：Cargo 安装

```sh
cargo install --git https://github.com/okayfine996/rclean
```

### 方式 4：GitHub Releases 预编译包

前往 [Releases](https://github.com/okayfine996/rclean/releases) 下载对应平台（macOS Apple Silicon / Intel、Linux `x86_64`、Windows `x86_64`）压缩包，附带 `SHA256SUMS.txt` 校验文件。

### 方式 5：从源码构建

```sh
git clone https://github.com/okayfine996/rclean.git
cd rclean
./install.sh --from-source
```

## 快速上手

```sh
# 在终端直接启动全屏 TUI（默认扫描用户主目录 ~ 与当前目录 .）
rclean

# 仅扫描当前工作目录
rclean .

# 仅预览可清理目录与体积分布，不执行删除
rclean --dry-run ~/workspace

# 一键将 7 天前且大于 500MB 的 target 移入废纸篓（保留最近 2 个项目）
rclean --trash --min-size 500MB --older-than 7 --keep-recent 2 -y ~/workspace

# 仅清理 debug 或 incremental 缓存，保留 release 产物
rclean --profile debug -y ~/workspace
rclean --profile incremental -y ~/workspace

# 查看或清理全局 Cargo 缓存
rclean cache --dry-run
rclean cache --only registry-cache,git-checkouts -y

# 输出 JSON 报告（脚本/CI 集成）
rclean --dry-run --json ~/workspace
```

## TUI 快捷键

| 按键 | 功能 |
| --- | --- |
| `Tab` / `1` / `2` | 切换 `Targets` 与 `Cargo Cache` 标签页 |
| `↑` / `↓` 或 `j` / `k` | 上下移动光标（支持 `PageUp` / `PageDown`） |
| `Space` | 勾选 / 取消当前项目（锁定项目不可选） |
| `a` | 智能全选 / 取消全选当前可见可选项 |
| `n` | 清空勾选 |
| `o` | 一键勾选超过 7 天未修改的可见项目 |
| `/` | 实时搜索过滤（`Targets` 页；`Enter` 应用，`Esc` 清空并退出） |
| `s` | 切换排序方式（`size` → `age` → `name` → `files`） |
| `t` | 切换删除模式（永久删除 / 移入废纸篓） |
| `r` | 重新扫描目标目录与全局 Cargo 缓存（带动画） |
| `Enter` | 打开确认弹窗并开始并行清理 |
| `?` | 查看完整快捷键与当前项目的 `doc` / `other` 细分信息 |
| `q` / `Esc` / `Ctrl+C` | 退出（清理中按 `Esc` 可取消剩余任务） |

## 配置文件

```sh
rclean config init   # 生成默认配置文件
rclean config path   # 查看默认配置文件路径
rclean config show   # 查看当前生效配置
```

示例 `config.toml`：

```toml
default_paths = ["~/workspace", "~/projects"]
trash = true
min_size = "100MB"
older_than_days = 7
keep_recent = 2
sort = "size"
excludes = ["vendor", "archive*"]
protected = ["~/workspace/production-core"]
include_hidden = false
```

可通过环境变量 `RCLEAN_CONFIG` 或 `--config <PATH>` 指定自定义配置，或用 `--no-config` 忽略配置文件。

## Shell 自动补全

```sh
# Zsh
rclean completions zsh > "${ZDOTDIR:-$HOME}/.zfunc/_rclean"

# Bash
rclean completions bash > ~/.local/share/bash-completion/completions/rclean

# Fish
rclean completions fish > ~/.config/fish/completions/rclean.fish
```

## 常用参数

| 参数 | 说明 |
| --- | --- |
| `[PATHS]...` | 要扫描的根目录或直接指定的 `target` 路径；未指定且未配置 `default_paths` 时默认扫描用户主目录 `~` 与当前目录 `.`（自动跳过 `Library`、`Applications`、`Movies`、`Music`、`Pictures`、`Downloads`、`AppData` 等系统/媒体目录） |
| `-i, --interactive` | 强制进入全屏 TUI（要求 TTY） |
| `--no-tui` | 强制使用经典 CLI 模式 |
| `-y, --yes` | 跳过确认提示直接执行 |
| `-n, --dry-run` | 仅预览，不删除任何文件 |
| `--trash` | 移入系统废纸篓而非永久删除 |
| `-p, --profile <PROFILE>` | 仅清理 `all` / `debug` / `release` / `doc` / `incremental` |
| `-d, --max-depth <N>` | 最大遍历深度 |
| `-m, --min-size <SIZE>` | 最小可回收体积（1024 进制：`B`/`K`/`M`/`G`/`T`） |
| `-o, --older-than <DAYS>` | 仅包含至少 `N` 天未修改的 target |
| `-k, --keep-recent <N>` | 始终保留最近修改的 `N` 个项目 |
| `-e, --exclude <PATTERN>` | 排除目录名或 `*` 通配符（可重复） |
| `--include-hidden` | 遍历隐藏目录（仍跳过 `.git`/`.hg`/`.svn`/`node_modules`） |
| `--include-locked` | 允许清理被 Cargo `.cargo-lock` 锁定的目录 |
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
