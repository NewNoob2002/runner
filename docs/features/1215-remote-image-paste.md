# Paste images and files into remote terminals

[Tracking issue #1215](https://github.com/yicheng47/runner/issues/1215) · Companion v1 (`upload`, `terminalPasteUploads`) · macOS, Windows and Linux

## Motivation

In a local window, pasting a screenshot sends the agent’s image-paste shortcut (`Ctrl+V`, or `Alt+V` for Claude Code on Windows) so the agent reads the system clipboard directly, and dropping or copying files inserts their quoted host paths ([`terminal/paste.rs`](../../crates/runner-app/src/terminal/paste.rs)). Both depend on the clipboard, files and agent living on the same machine.

In a remote window, they do not. Every remote terminal renders through [`render_remote_terminal_content`](../../crates/runner-app/src/surfaces/remote_client/workspace/render.rs), whose `Paste` handler reads only text and which has no external file drop target. Pasting a screenshot or copied file does nothing, and dragging a file onto a remote pane is ignored.

Solving this requires a bounded, chunked client-to-host file upload mechanism inside Companion v1’s `1 MiB` message limit (`MAX_MESSAGE_SIZE`). Designing that transfer layer once as a reusable staged-upload primitive also unblocks remote Mission Feed attachments ([#1745](https://github.com/yicheng47/runner/issues/1745)) and mobile companion uploads ([#912](https://github.com/yicheng47/runner/issues/912)) without building a second transport.

## Scope

Enable pasting screenshots, pasting copied files and dropping local files into any interactive remote terminal pane (chat pane, split pane, mission member tab or drawer shell) over every Companion route (LAN, Tailscale and Relay), and establish the shared chunked-upload contract in `runner-core` and `runner-daemon`.

- **Host delivery is staged file + bracketed path paste, never host clipboard mutation.** The host saves each uploaded file in a host-managed directory and pastes its quoted host path into the terminal via bracketed paste, matching local terminal drag-and-drop (#898). This never overwrites the clipboard of someone at the host, works on headless Linux, locked desktops and Windows WSL2 sessions (#988), handles multiple items in one gesture, and stays consistent with future SSH hosts (#808) and mobile companions (#912).
- **Accept both images and regular files** in remote terminals, matching local terminal drag-and-drop and copied-file paste:
  - **Clipboard image pixels** (`ClipboardEntry::Image`): decoded with bounded resources (`runner_core::attachments::decode`, `MAX_SIDE = 16,384`, `MAX_PIXELS = 32 MP`), encoded to PNG in a private client temp file named `Screenshot-<n>.png`, and uploaded.
  - **Copied or dropped image files** (detected by magic bytes or `.png`/`.jpg`/`.jpeg`/`.gif`/`.webp` extension): validated on the client with `attachments::decode` before uploading so corrupt or excessive-dimension images fail immediately without consuming wire bandwidth. Original bytes and format are preserved.
  - **Other regular files** (logs, source files, configs, PDFs, etc.): verified as regular files on the client (`is_file()`, not directories) within the size cap, uploaded as raw bytes, and written non-executable (`0600` on Unix) on the host.
- **Limits match [#987](archive/987-mission-feed-images.md):** at most **8 items** per gesture and **10 MiB** (`10 * 1024 * 1024` bytes) per encoded file, with **no silent downscaling** so code and UI screenshots stay pixel-sharp. Oversized, corrupt, unreadable or directory items fail the gesture atomically on the client before any upload starts and report the reason in a toast.
- **Trigger keys stay aligned with local Runner:** native `Paste` (`⌘V` on macOS, `Ctrl+V` on Windows/Linux, and **Edit → Paste**) plus native file drag-and-drop (`ExternalPaths`). Do not intercept raw `Ctrl+V` on macOS so shells and editors like Vim keep their native keystroke.
- **Out of scope for #1215:** remote Mission Feed composer UI, `PostRequest` attachments and remote attachment viewing ([#1745](https://github.com/yicheng47/runner/issues/1745)); SSH/SFTP host transfer ([#808](https://github.com/yicheng47/runner/issues/808)); iOS/Android companion UI ([#912](https://github.com/yicheng47/runner/issues/912)); local terminal clipboard-shortcut paste behavior; and standalone CLI `runner session put` verbs.

### Clipboard precedence and terminal drop

Every interactive remote terminal applies the same native precedence established in [#987](archive/987-mission-feed-images.md) ([`mission_workspace/attachments.rs`](../../crates/runner-app/src/surfaces/mission_workspace/attachments.rs)):

1. **Native file list first:** `ClipboardEntry::ExternalPaths`, falling back to `session_clipboard_file_paths()` on macOS/Windows when `ExternalPaths` is empty. A copied image file that also carries a preview bitmap or filename text uploads once as that file.
2. **Image pixels second:** `ClipboardEntry::Image` when no native file list is present.
3. **Plain text last:** existing `paste_text_from_clipboard` unchanged. Never probe a pasted text string for local filesystem paths.

Interactive remote terminals add [`file_drop_target`](../../crates/runner-app/src/ui/file_drop.rs) only when the pane is interactive (`connected && controlled && running`) and the host advertises both `"upload"` and `"terminalPasteUploads"`. Dropping files focuses the pane (matching local terminals) and enters the same preflight-and-upload flow. Dropping onto an inactive, disconnected or taken-back pane does nothing.

### UI feedback

No new screen or Pencil frame is required. Reuse existing Runner feedback surfaces:

- **Drop target:** reuse [`file_drop_target`](../../crates/runner-app/src/ui/file_drop.rs) (accent border and tint overlay).
- **Progress:** fast uploads (< 300 ms, typical on LAN or small screenshots) show no toast so pasting feels instant. If an upload batch is still running after 300 ms, show a bottom-right `ToastTone::Info` notice (for example, **Uploading image…** or **Uploading {count} files…**) and dismiss it automatically when the batch settles or fails.
- **Concurrency:** allow at most one active upload batch per remote terminal pane. A second image/file paste or drop on the same pane while an upload is in flight is ignored with an informational toast rather than racing or interleaving paths.
- **Errors:** show a localized `ToastTone::Error` naming the specific failure (file exceeds 10 MiB, more than 8 items, directories not supported, corrupt/unsupported image, host update required, terminal control lost, or connection interrupted). Never replay an interrupted paste after reconnect.

### Reuse by #1745, #912 and #808

Keep transfer mechanics strictly separate from terminal paste semantics:

- **`#1745` (remote Mission Feed attachments)** reuses `uploadStart`, `uploadChunk`, `uploadCancel`, the host staging store, and the client daemon’s `upload_files` driver unchanged. `#1745` adds only a new host capability (`postAttachments`), an optional `uploads: Vec<String>` field on `PostRequest` that atomically moves staged files into `missions/<id>/attachments/` through `runner_core::attachments`, and attachment read/download requests.
- **`#912` (iOS and Android companions)** speaks the exact same Companion v1 JSON messages (`uploadStart` / `uploadChunk` / `uploadCancel` + `terminalPasteUploads`) over its Noise channel without needing host path quoting or WSL2 translation logic.
- **`#808` (SSH hosts)** shares the desktop clipboard/drop extraction, validation and host-staged path-paste UX, substituting SSH/SFTP transfer beneath the daemon boundary.

## Local daemon protocol

Preserve the [#877](https://github.com/yicheng47/runner/issues/877) invariant: **no image or file bytes cross the local `runner-app` ↔ `runnerd` IPC socket.** Reuse [`runner_core::attachments::AttachmentSource`](../../crates/runner-core/src/attachments.rs) (`path`, `name`, `require_image`).

- `runner-app` validates files and stages clipboard image pixels into a private `tempfile::TempPath` PNG on disk (reusing shared helper code extracted from [`mission_workspace/attachments.rs`](../../crates/runner-app/src/surfaces/mission_workspace/attachments.rs)), then calls the local daemon RPC with the `Vec<AttachmentSource>` and drops the temporary PNG only after the RPC resolves.
- Add `remote_terminal_paste_files(computer: String, session: String, files: Vec<AttachmentSource>) -> u32` to [`runner-core/src/protocol/api.rs`](../../crates/runner-core/src/protocol/api.rs).
  - The client daemon validates the sources again on disk, checks that the active route supports `"upload"` and `"terminalPasteUploads"`, streams each file from disk in `64 KiB` raw chunks through a shared `remote::client::upload` helper, and commits them via `terminalPasteUploads` on the same route generation.
  - Assign `remote_terminal_paste_files` a bounded local IPC deadline in [`runner-core/src/protocol/socket.rs`](../../crates/runner-core/src/protocol/socket.rs) (`REMOTE_UPLOAD_REQUEST_TIMEOUT = 180 s`), while the client daemon enforces a per-request 30 s inactivity timeout on every Companion `uploadStart`, `uploadChunk` and `terminalPasteUploads` RPC so a stalled network fails within 30 s rather than waiting for the outer IPC cap.
  - Because client `runnerd` owns the upload loop, `#1745` can later add `remote_mission_post_with_attachments` using the exact same internal `upload_files` driver.

## Companion v1 contract

Keep `companion::VERSION = 1`. Advertise two additive capabilities in [`welcome.features`](../../crates/runner-daemon/src/companion/mod.rs):

- `"upload"` — enables `uploadStart`, `uploadChunk` and `uploadCancel`.
- `"terminalPasteUploads"` — enables `terminalPasteUploads`.

Register all four as top-level `ClientMessage` variants in [`crates/runner-core/src/companion/messages.rs`](../../crates/runner-core/src/companion/messages.rs), **not** inside `ActionRequest`. `ActionRequest` shares a single 8-item serial queue on the host; keeping uploads on their own bounded worker and committing `terminalPasteUploads` on the session’s `TerminalJob` queue guarantees chunked transfers never stall sidebar actions, terminal output, pings or `Attach`/`Detach`/`Input` ordering.

| Message (`type`) | Input fields (camelCase) | Host result |
| --- | --- | --- |
| `uploadStart` | `id`, `name: String`, `size: u64`, optional `mediaType: String` | `{ "uploadId": "<ulid>", "chunkSize": 65536 }`. Preflights `size <= 10 MiB`, per-channel open upload count (`<= 8`), per-channel staged bytes (`<= 32 MiB`) and host-wide staged bytes (`<= 128 MiB`), then opens a private `0600` `.part` file under staging. |
| `uploadChunk` | `id`, `uploadId: String`, `offset: u64`, `data: TerminalBytes` (standard padded base64) | `null`. Verifies channel ownership, strict sequential `offset == received`, decoded byte length in `1..=chunkSize`, and `received + len <= size`. Appends directly to the `.part` file on disk (never buffering a 10 MiB upload in RAM) and refreshes the upload’s 5-minute idle TTL. |
| `uploadCancel` | `id`, `uploadId: String` | `null`. Idempotently removes a channel-owned staged upload and releases its byte quota. |
| `terminalPasteUploads` | `id`, `session: String`, `uploads: Vec<String>` (1..=8 distinct `uploadId`s) | `{ "count": <u32> }`. Queued on `TerminalJob` for `session`. Verifies the session is attached on this channel, this channel owns terminal control (`Controller::Browser { channel }`), and every `uploadId` belongs to this channel and is complete (`received == size`). Commits files to the session’s upload directory, translates WSL2 paths when applicable, formats and injects bracketed paste into the PTY, and clears session attention just like `Input`. |

### Framing, pacing and route safety

- **Chunk size (`64 KiB` raw):** 65,536 raw bytes encode to 87,384 base64 characters (~87.5 KiB JSON), fitting well below `MAX_MESSAGE_SIZE` (`1 MiB`) and `INITIAL_CREDIT` (`512 KiB`), fitting in two Noise records (`65,518 B` each), and exceeding `CREDIT_THRESHOLD` (`64 KiB`) on every chunk so flow-control credit returns continuously without starving keystrokes or pings.
- **Bounded client pipelining:** the client upload driver may keep up to **4 `uploadChunk` requests in flight** per batch (~350 KiB JSON total) while leaving at least 256 KiB of headroom in `Session`’s 1 MiB outgoing queue so interactive typing, viewport resizes and pings never fail with a full queue. Because Noise/WebSocket delivery is FIFO, pipelined chunks arrive in exact sequential `offset` order on the host.
- **Route-upgrade protection ([#1736](1736-safe-route-upgrades.md)):** staged uploads are bound to the open channel. Classify `uploadStart`, `uploadChunk`, `uploadCancel` and `terminalPasteUploads` in `delays_route_upgrade`, **and** keep a channel-level `active_uploads` counter on `Session` in [`remote/client/route.rs`](../../crates/runner-daemon/src/remote/client/route.rs) for the entire duration of an upload batch (from starting the first `uploadStart` until commit or cancel settles) so a voluntary higher-route upgrade (for example Relay → LAN) cannot fire in the gap between consecutive chunks and wipe staged files. Real disconnects, `ClosingReason::RouteDisabled`/`Paused`, disabling the active route, sleep and explicit cancellation still abort immediately and never replay a paste on reconnect.
- **Best-effort abort on failure:** if any chunk, validation or commit fails mid-batch, client `runnerd` issues best-effort `uploadCancel` for any started `uploadId`s on that route generation so host quota frees immediately without waiting for TTL expiry.
- **Compatibility:** require both `"upload"` and `"terminalPasteUploads"` in `welcome.features`, and recheck live capabilities in `route.rs` before enqueueing (same invariant as [#1414](archive/1414-remote-worktrees.md)). New hosts accept older clients unchanged. Against an older host, plain text paste still works; image/file paste shows a clear localized update toast and never falls back to pasting local client paths.

### Host terminal injection

Move `shell_quote_path` and `format_pasted_paths` out of `runner-app` into `runner-core` so local and remote path quoting share one implementation.

On `terminalPasteUploads`, the host executes inside the session’s `TerminalJob` worker:

1. Check channel attachment and verify under `SessionManager::terminal_control` that `session` is live and currently controlled by this channel (`Controller::Browser { channel }`). If control was taken back or the session stopped, fail with `ErrorCode::Failed` / `ErrorCode::NotRunning` without writing to the PTY (staged files are cleaned up on failure).
2. Verify all `uploads` exist on this channel, are distinct, and have `received == size`. If any upload is incomplete or unknown, fail the entire request atomically before moving any file.
3. Move (`fs::rename`, same volume under `app_data_dir`) each `.part` file into `<app_data_dir>/remote-uploads/terminal/<session_id>/<ulid>/<safe_name>`, syncing the file before rename.
4. For Windows hosts whose session has `ExecutionTarget::Wsl2 { distro, .. }`, translate each committed host path to its Linux path using `runner_core::wsl_paths::host_to_linux_path` and the host’s resolved WSL automount root.
5. Format the ordered paths with `format_pasted_paths`.
6. Under `terminal_control`, verify the channel still owns control, read `model.mode().contains(TerminalModeFlags::BRACKETED_PASTE)`, encode with `runner_terminal::mappings::encode_paste(&formatted, bracketed)`, call `model.observe_input(&InputEvent::Paste { text: formatted })`, write through `queue_terminal_input`, and clear unread/error attention as `DaemonCore::input` does.

## Host storage and cleanup

All host-side remote upload files live under `<app_data_dir>/remote-uploads/`, giving automatic per-`HOME` and `runner` vs `runner-dev` isolation, same-volume atomic renames into both `remote-uploads/terminal/` and future `missions/<id>/attachments/` (#1745), and readability for agents including sandboxed and WSL2 sessions.

- **Permissions:** create `remote-uploads/`, `staging/`, `terminal/` and per-session directories with `0700` on Unix and uploaded files with `0600` (never executable).
- **Filename sanitization (`safe_name`):** strip directory components (`/` and `\`), replace control characters, whitespace and shell-special characters (`$`, `` ` ``, `'`, `"`, `;`, `|`, `&`, `<`, `>`, `(`, `)`, `[`, `]`, `{`, `}`, `*`, `?`, `~`, `!`, `#`, `\`) with `_` while preserving letters/digits/`.`/`-`/`_`, strip leading dots and trailing dots/spaces, neutralize Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`9`, `LPT1`–`9`), cap length to 120 UTF-8 bytes while preserving the extension, and fall back to `"file"` (or append `.png`/`.jpg`/`.gif`/`.webp` from `mediaType` / magic bytes when an uploaded image has no extension).
- **Staging cleanup (`remote-uploads/staging/`):**
  - Removed immediately on commit (atomic `rename`), `uploadCancel`, channel close/disconnect, device revoke, remote pause or daemon shutdown.
  - Periodic 60 s sweep removes any idle staged upload untouched for 5 minutes.
  - `runnerd` startup unconditionally wipes `remote-uploads/staging/`.
- **Terminal file cleanup (`remote-uploads/terminal/<session_id>/`):**
  - Retained across turns and resumes while the session stays active so agents can re-read pasted screenshots later in a conversation.
  - Removed when the session is archived or permanently deleted.
  - `runnerd` startup sweep and an hourly background sweep remove files older than **24 hours**, prune empty directories, and enforce a **256 MiB** total cap under `remote-uploads/terminal/` by evicting oldest `<ulid>` folders first (by mtime).

## Implementation phases

1. **Shared core and Companion wire types (`runner-core`).** Move `shell_quote_path` and `format_pasted_paths` into `runner-core`. Add `uploadStart`, `uploadChunk`, `uploadCancel`, `terminalPasteUploads`, upload size/chunk constants (`MAX_UPLOAD_BYTES = 10 MiB`, `UPLOAD_CHUNK_SIZE = 64 KiB`), `welcome.features` names, fixture round-trip tests and `remote_terminal_paste_files` in `protocol/api.rs` and `protocol/socket.rs`.
2. **Host staging store and Companion adapter (`runner-daemon`).** Implement the host-side `remote_uploads` store (quotas, filename sanitization, `0700`/`0600` permissions, atomic commit, startup/hourly/archive cleanup), host upload worker + channel teardown hooks in `companion/mod.rs`, and `terminalPasteUploads` on `TerminalJob` + `SessionManager` (controller check, WSL2 translation, authoritative `BRACKETED_PASTE` injection, `observe_input`, attention clear).
3. **Client daemon upload driver and route guards (`runner-daemon`).** Implement `remote/client/upload.rs` (disk validation, `64 KiB` chunk streaming with 4-chunk bounded pipelining and queue headroom guard, route-generation binding, `active_uploads` route-upgrade pin, best-effort cancel on failure, capability recheck in `route.rs`) and wire `remote_terminal_paste_files`.
4. **Remote terminal paste and drag-and-drop (`runner-app`, docs).** Extract shared clipboard image/file staging helpers from `mission_workspace/attachments.rs`, wire native `Paste` and `file_drop_target` in `remote_client/workspace/render.rs`, add per-pane in-flight guard and delayed info / error toasts, localize new strings in `i18n/en.toml` and `i18n/zh-hans.toml`, and update [Remote access](../guide/guides/remote-access.md), [its zh-CN counterpart](../guide/zh-CN/guides/remote-access.md) and [the remote control walkthrough](../tech/remote-control.md).

## Verification

Run the affected `runner-core`, `runner-daemon` and `runner-app` unit and integration tests, workspace Clippy and formatting checks. Any new or changed test that waits on real background work (`runnerd` services, file I/O workers, timers or sockets) must follow the no-race rules in `AGENTS.md` and pass a 20-run `cargo nextest run --stress-count 20` loop.

### Automated coverage

- **Wire and compatibility:** `ClientMessage` encode/decode fixtures for all four messages; bad/missing field errors; `MAX_MESSAGE_SIZE` headroom check for `64 KiB` base64 chunks; older-host capability gating and mid-flight capability check in `route.rs`.
- **Host staging and quotas:** exact `10 MiB` pass vs `10 MiB + 1 B` reject; out-of-order `offset` reject; `received < size` commit reject; duplicate `uploadId` reject; cross-channel `uploadId` ownership isolation; 8-open / 32 MiB per-channel and 128 MiB host-wide caps; `uploadCancel`, channel-close, session-archive, 5-minute staging TTL, 24-hour terminal TTL, 256 MiB eviction and startup-wipe cleanup; filename sanitization (traversal, shell metacharacters, spaces, Unicode, Windows reserved names, missing image extensions).
- **Terminal delivery and route safety:** controller enforcement (host `Take back` before commit writes nothing to PTY); WSL2 path translation on Windows hosts; `BRACKETED_PASTE` on vs off encoding and `InputEvent::Paste` observation; `active_uploads` holding off voluntary higher-route upgrade between chunks while real disconnects abort immediately without replaying after reconnect; interactive keystrokes and pings succeeding concurrently during a multi-megabyte upload.
- **Desktop client:** clipboard precedence (copied image file with bitmap/text → one file upload; clipboard pixels → temp PNG cleaned up after settle; plain text → unchanged text paste); all-or-nothing client preflight (8 vs 9 items, 10 MiB boundary, directory, corrupt image); older-host update toast and hidden drop target; per-pane in-flight guard; delayed >300 ms progress toast.

### Live QA

Run targeted live QA on macOS using the [same-Mac two-host relay fixture](../tests/full-smoke-test.md#same-mac-two-host-relay-fixture-macos) with candidate builds on both instances and a fresh project under `/tmp`, adapting [remote regression cases](../tests/regression/remote.md). Record screenshots, file hashes and cleanup evidence in `docs/tests/runs/1215-remote-image-paste-mac.md`.

| Check | Why it matters and what must pass |
| --- | --- |
| Screenshot paste into remote agent (`REMOTE-TERM-01`) | Copy a screenshot to the client clipboard and press `⌘V` inside a remote chat terminal (e.g. Claude Code / Codex) and a remote mission member terminal. Verify the host path (including macOS `Application Support` quoting) pastes once with bracketed paste, the host’s own clipboard is untouched, and the agent reads/attaches the image cleanly. |
| Copied file & drag-and-drop (`#898` parity) | Copy an image file and a `.log` file from Finder (`⌘C` → `⌘V`), and drag-and-drop a multi-file selection onto a remote chat pane and drawer shell. Verify the drop highlight appears on hover, pane takes focus on drop, paths paste in order, and host files exist with `0600` permissions under `<app_data_dir>/remote-uploads/terminal/<session_id>/`. |
| Multi-MB upload & concurrent typing | Paste/drop a ~5–8 MiB PNG over the relay while typing in another remote pane. Verify the upload succeeds without dropping the channel, the delayed **Uploading…** info toast appears and clears, and the sibling pane stays responsive. |
| Rejections & control guards (`REMOTE-TERM-03`, `REMOTE-TERM-05`) | Test a >10 MiB file, 9 files, a folder, a corrupt `.png`, pasting after host **Take back**, and dropping the route mid-upload. Verify clear localized error toasts (English and Simplified Chinese), zero partial PTY writes, no replay on reconnect, and clean host staging directory afterward. |
| Cleanup & older-host gate (`REMOTE-MIS-04`) | Archive the remote session and verify its `remote-uploads/terminal/<session_id>/` folder is removed on the host. If an isolated pre-#1215 host build is available, verify plain text paste still works, drop highlight is hidden, and image paste shows the update toast (otherwise record the mixed-version live check as blocked). |
