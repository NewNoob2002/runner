# Install Runner

Install Runner and connect an agent CLI to start running solo chats and multi-agent crews. Runner provides the native workspace, terminals, and coordination bus; each agent CLI keeps its own model connection and subscription.

[![Watch Runner overview: solo chats, crews, diff review, and mobile control](https://runnersh.dev/videos/docs/overview-en.webp)](https://runnersh.dev/videos/docs/overview-en.mp4)

![Quick start flow: install Runner, connect an agent CLI, start a chat or crew mission](https://runnersh.dev/diagrams/docs/quick-start-en.svg)

## Download the app

Download the latest Windows or Linux build from [Runner GT on GitHub Releases](https://github.com/NewNoob2002/runner/releases/latest).

| Platform | Package | Requirements |
| --- | --- | --- |
| Windows | `Runner-GT-Setup-…-x64.exe` | Windows 10 version 1809 or later, x64 |
| Linux (beta) | Signed `Runner-GT_…_linux-….deb` or `.tar.gz` | glibc 2.35+ (Ubuntu 22.04+), kernel 5.3+, ARM64 or x86_64 |

- **Windows:** Run the installer and launch Runner from the Start menu. Windows ARM64 is not supported.
- **Linux (beta):** On Debian or Ubuntu, run `sudo apt install ./Runner-GT_<version>_linux-<arm64|x64>.deb`. On other distributions, extract the tarball and run `install.sh`.

## Set up an agent

On first launch, **Setup** detects installed agent CLIs and offers to create the **Pair coding** starter crew once at least one eligible agent is ready. You can reopen Setup anytime from **Settings → Agents → Open setup**.

1. Click **Install** beside any missing agent in **Setup** or **Settings → Agents** to run the provider's installer inside a Runner terminal (or click **Guide** to follow manual steps).
2. Run the agent in a terminal—or click **Open terminal** in Setup—to finish signing in or configuring your model provider.
3. Click **Recheck** in Setup (or **Refresh** in **Settings → Agents**) if you installed manually, and verify the agent is enabled. Use **Browse** if the binary lives outside `PATH`.

On Windows, agents run natively by default without WSL (Claude Code and pi's bash tool need Git for Windows; npm-installed CLIs need Node.js). You can also switch any first-tier agent (**Codex**, **Claude Code**, **Antigravity CLI**, or **pi**) to your default **WSL2** distribution under **Settings → Agents** after ensuring WSL2 and Windows interop are enabled. See [Supported agents](../reference/supported-agents.md) for platform support and per-agent requirements.

## Make the `runner` command available

Open **Settings → General → Command line** to check the `runner` CLI. It is optional for interactive chats, and essential for driving Runner from shells, scripts, or other agents.

- **macOS:** Runner links `runner` automatically when `~/.local/bin` or a writable `/usr/local/bin` is on your login `PATH`; otherwise click **Install**.
- **Windows:** Runner adds its command directory to your user `PATH`; open a new terminal to pick it up.
- **Linux:** Package installers provide `runner-gt`, `runnerd-gt`, and `runner-gt-app` directly (`~/.local/bin` for tarball installs, `/usr/bin` for `.deb`).

In a new terminal, use `runner-gt` on Linux and `runner` on Windows. On Linux, run the following commands.

```sh
runner-gt --version
runner-gt help
```

Keep **Runner skill for agents** turned on in the same section so detected agents automatically know how to read `runner help agents` and coordinate through the CLI.

## Updates

Production builds on Linux and Windows check for Runner GT updates at startup and every six hours. If **Settings → Updates** reports a missing or invalid public key, manually install a GT release that includes the key. Online updates are disabled on macOS. When an update is ready, choose **Restart to update** to install it and relaunch.

GT connects directly to GitHub by default. To add a fallback, go to **Settings → Updates → Download mirror**, choose **Edit**, enter an HTTPS prefix such as `https://gh-proxy.org/`, and choose **Save**. Omit credentials, queries and fragments. Choose **Use direct connection** to remove the mirror.

For each manifest, signature or package, GT tries GitHub first. If the transfer fails, GT prepends the mirror prefix to the full GitHub URL and retries once. The mirror can see the requested file URL. GT checks signatures and versions from either source and rejects downgrades. Failed verification blocks installation.

For installation or authorization problems, see [Troubleshooting](../guides/troubleshooting.md).

Next: [start your first chat](first-chat.md) or [run your first mission](first-mission.md).
