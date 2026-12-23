# 安装 Runner

安装 Runner 并连接智能体 CLI，即可开始独立聊天与多智能体小队协作。Runner 提供原生工作区、终端和协作消息总线；各个智能体 CLI 保留自己的模型连接和订阅账号。

[![观看 Runner 概览：独立聊天、小队协作、差异审阅与手机远程控制](https://runnersh.dev/videos/docs/overview-zh.webp)](https://runnersh.dev/videos/docs/overview-zh.mp4)

![快速开始流程：安装 Runner、配置智能体 CLI、启动聊天或小队任务](https://runnersh.dev/diagrams/docs/quick-start-zh.svg)

## 下载应用

从 [Runner GT 的 GitHub Releases](https://github.com/NewNoob2002/runner/releases/latest) 下载最新稳定版。GT 发行包支持 Windows 和 Linux。

| 平台 | 安装包 | 系统要求 |
| --- | --- | --- |
| Windows | `Runner-GT-Setup-…-x64.exe` | Windows 10 1809 或更高版本，x64 |
| Linux（测试版） | 已签名的 `Runner-GT_…_linux-….deb` 或 `.tar.gz` | glibc 2.35+（Ubuntu 22.04+），内核 5.3+，ARM64 或 x86_64 |

- **Windows：** 运行安装程序并从开始菜单启动 Runner。暂不支持 Windows ARM64。
- **Linux（测试版）：** 在 Debian 或 Ubuntu 上运行 `sudo apt install ./Runner-GT_<version>_linux-<arm64|x64>.deb`。在其他发行版上解压 tarball 并运行 `install.sh`。

## 设置智能体

首次启动时，**设置引导（Setup）** 会检测已安装的智能体 CLI，并在至少有一个可用智能体就绪时提议创建 **Pair coding** 起步小队。你随时可以从 **设置 → 智能体 → 打开引导** 重新打开它。

1. 在 **设置引导** 或 **设置 → 智能体** 中点击未安装智能体旁的 **安装（Install）**，在 Runner 终端中运行提供商的安装脚本（或点击 **指南（Guide）** 按手动步骤安装）。
2. 在终端中运行该智能体（或在引导页点击 **打开终端（Open terminal）**），完成登录或模型提供商配置。
3. 若为手动安装，请在引导页点击 **重新检查**（或在 **设置 → 智能体** 中点击 **刷新**），确认该智能体已启用。若可执行文件不在 `PATH` 中，点击 **浏览** 指定路径。

在 Windows 上，智能体默认原生运行，无需 WSL（Claude Code 与 pi 的 bash 工具需要 Git for Windows；通过 npm 安装的 CLI 需要 Node.js）。在启用 WSL2 与 Windows 互操作后，你也可以在 **设置 → 智能体** 中将四个一级智能体（**Codex**、**Claude Code**、**Antigravity CLI**、**pi**）切换至默认 **WSL2** 发行版运行。各平台与智能体要求见[支持的智能体](../reference/supported-agents.md)。

## 启用 runner 命令

打开 **设置 → 通用 → 命令行（Settings → General → Command line）** 检查 `runner` CLI。对于交互式聊天它是可选的；如果要从 Shell、脚本或其他智能体操作 Runner，则需要它。

- **macOS：** 若 `~/.local/bin` 或可写的 `/usr/local/bin` 已在登录 `PATH` 中，Runner 会自动安装链接；否则点击 **安装（Install）**。
- **Windows：** Runner 会将命令目录加入用户 `PATH`；重新打开一个终端即可生效。
- **Linux：** 安装包会直接提供 `runner-gt`、`runnerd-gt` 与 `runner-gt-app`（tarball 安装使用 `~/.local/bin`，`.deb` 包使用 `/usr/bin`）。

在新终端中验证命令。Linux 请使用 `runner-gt`，Windows 使用 `runner`。以下为 Linux 示例。

```sh
runner-gt --version
runner-gt help
```

在同一区域保持开启 **供智能体使用的 Runner 技能（Runner skill for agents）**，检测到的智能体就会自动知道如何阅读 `runner help agents` 并通过 CLI 协作。

## 更新

Linux 和 Windows 正式版会在启动时和此后每六小时检查 Runner GT 更新。如果 **设置 → 更新** 提示缺少有效公钥，请手动安装一次带公钥的 GT 正式版。macOS 未启用在线更新。更新可用时，选择 **重启以更新** 即可安装并重新启动。

默认直连 GitHub。如需备用下载地址，打开 **设置 → 更新 → 下载镜像**，选择 **编辑**，输入 HTTPS 前缀（例如 `https://gh-proxy.org/`）并 **保存**。地址不能包含账号、密码、查询参数或片段。选择 **不用镜像** 即可恢复直连。

每次获取清单、签名或安装包时，GT 都先直连。传输失败时，GT 将镜像前缀加在完整 GitHub 地址前重试一次。镜像能看到请求的文件地址。所有来源都要通过 GT 签名、版本和防降级检查。验证失败时不会安装。

遇到安装或授权问题时，请参阅[故障排查](../guides/troubleshooting.md)。

接下来：[第一次聊天](first-chat.md)或[第一个任务](first-mission.md)。
