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
| 应用内更新 | 开启 | 关闭（`updater.rs` 的 `UPDATES_ENABLED`） |
| 匿名安装心跳 | 正式版与 nightly 开启 | 关闭（`protocol/telemetry.rs` 的 `HEARTBEAT_ENABLED`） |

说明：

- **开发版不变。** `make run` 仍使用 `com.wycstudios.runner-dev` 和 `runner-dev`，以减少与上游的冲突。
- **会话内命令不变。** 会话和 mission 里仍使用 `runner`，由会话自己的 shim 提供。
- **Windows 命令仍是 `runner`。** Windows 把 sidecar 目录加入 PATH，命令名就是文件名。两个版本都加入 PATH 时，靠前的生效。
- **协议不变。** 配对链接 `runner://pair` 和远程协议与上游一致，官方手机端可以继续连接。
- **更新引擎保留但不启用。** 它读取上游 release 并信任上游公钥。启用前必须先换成自己的发布地址和签名密钥。
- **上游发布流程不可用。** `release.yml`、`nightly.yml` 仍按官方文件名收集安装包，并需要上游的签名密钥。为减少合并冲突不做修改，请在 Actions 中停用它们。
- **遥测代码保留但不启用。** 默认心跳接口指向上游 `https://runnersh.dev/api/heartbeat`。GT 通过 `HEARTBEAT_ENABLED = false` 在编译期关闭默认发送路径与调度器，设置页与首次引导不再显示无效开关。
- **macOS 未适配。** `script/bundle-mac` 仍使用上游的 bundle ID。
