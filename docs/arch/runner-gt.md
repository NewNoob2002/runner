# Runner GT：与上游的差异

本仓库是 [yicheng47/runner](https://github.com/yicheng47/runner) 的 fork。正式构建以独立身份安装，可以与官方 Runner 并存。合并上游时，请保留下列差异。

| 项目 | 官方 Runner | Runner GT |
| --- | --- | --- |
| 标识与数据目录 | `com.wycstudios.runner` | `com.newnoob.runner-gt` |
| 显示名称 | Runner | Runner GT |
| Linux 命令 | `runner`、`runnerd`、`runner-app` | `runner-gt`、`runnerd-gt`、`runner-gt-app` |
| Linux 安装目录、用户服务与桌面入口 | `lib/runner`、`runnerd.service`、`runner.desktop` | `lib/runner-gt`、`runnerd-gt.service`、`runner-gt.desktop` |
| Windows 安装目录 | `%LOCALAPPDATA%\Programs\Runner` | `%LOCALAPPDATA%\Programs\Runner GT` |
| Windows 守护进程管道 | `com.wycstudios.runnerd` | `com.newnoob.runnerd-gt` |
| Agent skill | `runner` | `runner-gt` |
| 匿名安装心跳 | 正式版与 nightly 开启 | 关闭（`protocol/telemetry.rs` 的 `HEARTBEAT_ENABLED`） |
| 应用内更新 | 开启 | Linux、Windows 编译时配置 GT 公钥后开启 |

说明：

- **开发版不变。** `make run` 仍使用 `com.wycstudios.runner-dev` 和 `runner-dev`，以减少与上游的冲突。
- **会话内命令不变。** 会话和 mission 里仍使用 `runner`，由会话自己的 shim 提供。
- **Windows 命令仍是 `runner`。** Windows 把 sidecar 目录加入 PATH，命令名就是文件名。两个版本都加入 PATH 时，靠前的生效。
- **协议不变。** 配对链接 `runner://pair` 和远程协议与上游一致，官方手机端可以继续连接。
- **上游发布流程不可用。** `release.yml`、`nightly.yml` 仍按官方文件名收集安装包，并需要上游的签名密钥。为减少合并冲突不做修改，请在 Actions 中停用它们。
- **遥测代码保留但不启用。** 默认心跳接口指向上游 `https://runnersh.dev/api/heartbeat`。GT 通过 `HEARTBEAT_ENABLED = false` 在编译期关闭默认发送路径与调度器，设置页与首次引导不再显示无效开关。
- **更新独立。** 正式版从 [GT Releases](https://github.com/NewNoob2002/runner/releases/latest) 获取签名清单和安装包。未配置有效公钥的构建无法在线升级，需要手动安装一次带公钥的版本。
- **macOS 未适配。** `script/bundle-mac` 仍使用上游的 bundle ID。

## 首次配置更新签名

在可信的本地机器上安装 [Minisign](https://jedisct1.github.io/minisign/)，从仓库根目录执行。用独立、非空的单行密码加密私钥，妥善备份私钥和密码。以下命令适用于 Minisign 2.x，0.11/0.12 已默认使用 Ed25519，需去掉 `-E`。

```sh
umask 077
mkdir -p "$HOME/.config/runner-gt-signing"
minisign -G -E -p "$HOME/.config/runner-gt-signing/gt.pub" -s "$HOME/.config/runner-gt-signing/gt.key"
cp "$HOME/.config/runner-gt-signing/gt.pub" packaging/gt-update-public-key
```

只提交 `packaging/gt-update-public-key`（完整两行公钥），不要把私钥或密码放进仓库。在 `NewNoob2002/runner` 的 **Settings → Secrets and variables → Actions** 添加两个 repository secrets：

- `GT_SIGNING_PRIVATE_KEY` 填写加密的 `gt.key` 文件全文，保留两行，不要再编码。也可以用 `gh secret set GT_SIGNING_PRIVATE_KEY -R NewNoob2002/runner < "$HOME/.config/runner-gt-signing/gt.key"`。
- `GT_SIGNING_PASSWORD` 填写生成密钥时使用的密码。

Linux 和 Windows 编译时嵌入公钥。上游公钥仅用于拒绝误配置，不能用来验收更新。丢失私钥或轮换公钥时，旧版用户需要手动安装带新公钥的可信构建。macOS 继续关闭在线更新。

## 创建 GT 发行草稿

1. 将 `Cargo.toml` 的 workspace 版本递增到未用过的稳定版本（例如 `0.22.3`），同步 `Cargo.lock`，确保发布提交中包含公钥和 workflow。GitHub 的默认分支需已有 `.github/workflows/gt-release.yml`。
2. 在 **Actions → Runner GT draft release → Run workflow** 选择可信的发布分支。预检用私钥签名、公钥验证，缺少 secret 或不匹配会失败。Linux 在两种原生架构上构建 tar.gz 和 deb，Windows x64 构建 Inno Setup 安装包。Windows 的更新签名不等于 Authenticode 代码签名，系统可能显示未知发布者。
3. 检查草稿的目标提交、`gt-v<版本>` 标签、四个 `Runner-GT_<版本>_linux-{x64,arm64}` 包、一个 `Runner-GT-Setup-<版本>.<UTC日期>.<时分>-x64.exe`、`runner-gt.json` 及六份对应的 `.sig`。标签前缀与上游的 `v*` 发布触发器分开。检查通过后手动发布为 **Latest** 正式版，不要重命名附件。
4. 生产版从 `releases/latest/download/runner-gt.json` 及其签名读取版本和固定标签下的下载地址。每份 `.sig` 是 Base64 编码的 Minisign 签名，受保护的注释绑定文件名，防止重命名旧包。Linux 按语义版本、架构和安装格式选择更新，Windows 还要求更新的构建时间戳。此流程只发布 production 渠道。

本地可用 `python3 script/test-gt-release.py` 在临时目录用一次性密钥和模拟包检查签名流程，不需要配置正式密钥。
