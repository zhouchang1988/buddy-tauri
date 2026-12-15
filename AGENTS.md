# AGENTS.md

This file provides guidance to AI agents (Codex, Claude Code, Kimi Code, etc.) when working with code in this repository.

## Project

**Research experiment, not a stable product.** This repository exists to study **switching development stacks with AI-assisted coding** — having AI agents port a complete Electron app to Tauri 2 (Rust backend). It is experimental; functionality and quality are not guaranteed. For a reliable Buddy experience, use the original project: [davidhoo/buddy](https://github.com/davidhoo/buddy) (official site: https://davidhoo.github.io/buddy/).

Buddy is a macOS desktop app that orchestrates **solo or dual-AI-agent coding**. Dual tasks alternate an implementer and reviewer and end when both actors confirm "break" (dual-break). Solo tasks (`flow_policy: "solo"`, no reviewer) keep running the implementer and end on its first "break". Supported actors: Claude Code, Codex, Cursor CLI, Antigravity (agy), OpenCode, Kimi Code, DeepSeek Harness (dsh), CodeBuddy, plus discovered ACP-compatible agents and WeCode variants.

This repository is the **Tauri 2 port** of the Electron edition. The backend is Rust (`src-tauri/src/`), ported module by module from the Electron main process; the renderer is reused verbatim. Data directories (`~/Library/Application Support/buddy/`) are byte-for-byte compatible with the Electron edition.

## Commands

```bash
pnpm dev                    # Frontend dev only (vite HMR, no backend)
pnpm tauri:dev              # Full dev mode (Rust backend + frontend HMR)
pnpm test                   # Frontend unit tests (vitest run tests/unit)
pnpm vitest run tests/unit/renderer/sidebar.test.tsx  # Single test file
pnpm test:rust              # Rust unit tests (cargo test --manifest-path src-tauri/Cargo.toml)
pnpm typecheck              # tsc --noEmit
pnpm tauri:build            # Build app bundle + DMG, then clean intermediates (scripts/build.sh)
pnpm dist                   # Same as tauri:build
pnpm dist:arm64             # aarch64 (Apple Silicon) DMG
pnpm dist:intel             # x86_64 (Intel) DMG
pnpm dist:universal         # Universal DMG (both arches; needs rustup targets aarch64/x86_64-apple-darwin)
pnpm tauri build            # Raw tauri build, no automatic cleanup
pnpm clean                  # Dry-run cleanup of build leftovers; `pnpm clean --yes` deletes, `--all` also drops .app/.dmg
```

The `tauri:build`/`dist*` scripts go through `scripts/build.sh`: on success it runs `scripts/clean.sh --yes` (keeps release binaries, `.app`, final `.dmg`; deletes `target/debug`, release intermediates, `rw.*.dmg`, DMG tooling and `dist/`). A failed build keeps everything; a refused cleanup only warns. `BUDDY_KEEP_BUILD_CACHE=1` skips the cleanup.

Both test suites must stay green: `cargo test` (531 tests) **and** `pnpm test` (353 tests).

## Architecture

**Tauri 2**: a Rust backend (replacing the Electron main process) + a system webview running the original React renderer.

### Bridge: `src/lib/tauri-bridge.ts` replaces preload

The renderer was ported with zero changes, so the bridge reconstructs the exact `window.buddy` / `window.api` shapes the Electron preload exposed, backed by `@tauri-apps/api` `invoke()`/`listen()`. It is imported for side effects at the top of `src/main.tsx`.

**Naming contract**: Electron IPC channel `buddy:xxx` ↔ Tauri command `buddy_xxx` (snake_case). Arguments are passed as a single object with camelCase keys matching the original positional parameter names. Event names are unchanged: `buddy:event`, `menu:action`, `updater:event`, `window:fullScreenChange`.

When adding a command: implement `#[tauri::command]` in `src-tauri/src/commands.rs`, register it in `src-tauri/src/lib.rs`'s `generate_handler!`, and add the matching method in `src/lib/tauri-bridge.ts` — all three must agree.

### Core: BuddyCoreService → Store + Runner + EventBus + QueueCoordinator + Agent/Library services

`src-tauri/src/buddy/service.rs` composes the task core plus local Agent and library services:

- **Store** (`store.rs`): Filesystem persistence. All JSON writes are atomic (write `.tmp`, then `rename`). Schemas validate on read, not write, for forward compatibility.
- **Runner** (`runner.rs`): Spawns actor CLIs, drives the task state machine, parses streaming output.
- **EventBus** (`events.rs`): tokio broadcast pub/sub for task lifecycle events; `lib.rs` forwards every envelope to the frontend as a `buddy:event` emit.
- **QueueCoordinator** (`queue_coordinator.rs`): Instruction queue scheduling — instructions sent while an actor runs are queued and auto-executed after the round.
- **AgentManagementService** (`agents.rs`): Local Agent inventory, protocol configuration, model catalogs and persistent update batches; inventory/update/model events are forwarded to the renderer.
- **LibraryService** (`library.rs`): Skills/MCP discovery, import, assignment and removal with atomic JSONC/TOML/dsh edits.

### Rust backend modules (`src-tauri/src/buddy/`)

| Module | Role |
|--------|------|
| `types.rs` | All shared serde types, field-by-field mirror of `src/shared/types.ts` (camelCase via rename) — guarantees byte-compatible JSON |
| `defaults.rs` | Default settings/values |
| `paths.rs` | Data root / workspace / task path resolution (workspace key = slug + sha256(path)[:12]) |
| `locks.rs` | File-based write/run locks |
| `task_id.rs` | `validate_task_id` — shared task-ID policy (mirrors `src/shared/task-id.ts`) |
| `schemas.rs` | Read-time validation with default filling (Zod-on-read equivalent) |
| `store.rs` | `BuddyStore`: atomic writes, `events.jsonl`/`transcript.jsonl`, instruction queue, `get_round_events`, `get_task_stats` |
| `events.rs` | `BuddyEventBus` (tokio broadcast) |
| `coalesce.rs` | `StdoutCoalescer` — merges high-frequency `actor.stdout` chunks before `lib.rs` emits them to the webview (keeps typing responsive during runs) |
| `redact.rs` | API-key/secret redaction before events are written |
| `shell_path.rs` | `fix_shell_path()` — login-shell PATH & proxy-env inheritance for GUI-launched apps (posix/fish/csh) |
| `parsers.rs` | Streaming-output parsers for native actor CLIs (including dsh) |
| `agents.rs` | Local Agent discovery/configuration, inventory and update batches, CLI model catalogs |
| `model_cache.rs` | SHA-256-keyed memory/disk model-catalog cache (never stores raw launch credentials) |
| `library.rs` | Skills/MCP discovery, import, assignment/eject, JSONC/TOML/dsh edits and ACP-home bootstrap |
| `token_usage.rs` | Normalizes explicit billable token counters and ignores context-window metrics |
| `prompts.rs` | Byte-faithful prompt construction |
| `launchers.rs` | Native vs contract launcher detection and spawning (node-pty → `portable-pty`) |
| `queue_coordinator.rs` | Instruction queue coordination across rounds |
| `runner.rs` | `BuddyRunner`: state machine, child-process lifecycle, retry/recovery, health checks |
| `service.rs` | `BuddyCoreService`: façade composing store/runner/queue/bus |
| `git.rs` | Git status/diff/stage/commit/push, branches |
| `commit_message.rs` | One-shot AI commit-message generation (diff collection, prompt, output parsing, cancellable actor run) |
| `session_insight.rs` | Reads model/token usage from actor CLI session stores (kimi `wire.jsonl`, opencode SQLite/JSON) |
| `model_detect.rs` | Detects the effective model per actor from configs and CLI flags (incl. WeCode) |
| `notifications.rs` | Desktop notifications via tauri-plugin-notification |
| `acp/` | ACP (Agent Client Protocol) channel, port of upstream v2.0 `src/main/buddy/acp/`: wire types, stdio transport, client, model extract/apply/probe (`models.rs`), Codex home isolation (`codex_home.rs`), and adapter lookup / env / binary resolution (`agent_catalog.rs`). Wired into the runner: `launcher.protocol == "acp"` routes `execute_actor`/ping through `AcpClient` (session/new + session/load resume, per-task model, `buddy_propose_break` → solo/dual-break, context-overflow session reset); the service exposes `list_acp_models` / `check_acp_global_adapters` / `update_task_launcher_model` and the ACP `test_launcher` path |

Plus at the crate root: `commands.rs` (72 `#[tauri::command]` handlers), `menu.rs` (native menu), `updater.rs` (tauri-plugin-updater flow), `lib.rs` (wiring).

### `lib.rs` wiring order

`fix_shell_path()` → register plugins (dialog/notification/shell/opener/clipboard-manager/updater) → in `setup`: build `BuddyEventBus` + `BuddyCoreService` (with notifier factory) → spawn forwarders for `buddy:event`, Agent inventory/update and model-catalog events → `block_on(service.recover_interrupted_runs())` (must run before the window is created, matching the Electron edition's `app.whenReady()` ordering) → `block_on(service.initialize_agents())` (cache/update recovery only) → `app.manage(service)` → spawn background Agent discovery/update checks → `menu::setup_menu` → `updater::init_updater` → `generate_handler!` registers all 72 commands. On macOS, `CloseRequested` is intercepted to hide the window instead of closing it (so actor runs survive in the background), and `RunEvent::Reopen` (Dock click with no visible window) shows + focuses the main window — the Electron edition's `window-all-closed`/`activate` behavior.

### Task state machine

```
READY → RUNNING_{ACTOR} → (READY | PAUSED | DONE)
                                 ↓
                              FAILED (recoverable)
                                 ↓
                              PAUSED
```

- **Dual-break**: Both actors must signal `type=break` for a dual task to reach DONE. Tracked via `pending_break` in state.
- **Solo**: With `flow_policy: "solo"`, only the implementer participates, `next_actor` stays on the implementer, health checks ping only that actor, and one `type=break` reaches DONE with reason `solo_break_confirmed`.
- **Recovery**: On app restart, tasks stuck in `RUNNING_*` are reset to `PAUSED` by `recover_interrupted_runs()`.

### Data model (filesystem, no database)

- Shared with the Electron edition: `~/Library/Application Support/buddy/`, byte-for-byte compatible JSON (enforced by `types.rs`)
- Workspaces keyed by repo path hash; per-task directory: `state.json`, `settings.json`, `task.md`, `context.md`, `events.jsonl`, `transcript.jsonl`, `artifacts/`
- Global settings: `dataRoot/global/settings.json`

### Renderer (`src/`)

- React 18 + TanStack React Query 5, copied verbatim from the Electron edition's `src/renderer/` (plus `shared/types.ts` / `shared/defaults.ts`).
- 23 preset themes (CSS custom properties), i18n (zh-CN/zh-TW/en with CJK auto-detect).
- `@` alias maps to `src/`.

## Conventions

- **Icons**: Use lucide-react. Do not introduce other icon libraries or custom SVGs.
- **Atomic writes**: Always write JSON via `.tmp` → `rename`, never direct write.
- **Schemas**: Defined in `src-tauri/src/buddy/schemas.rs`. Validate on read, not write.
- **Sensitive data**: API keys are automatically redacted from event logs by `redact.rs`.
- **i18n**: UI text goes through the `useI18n` hook. The prompt builder detects human language and instructs actors to reply in the same language. Native macOS dialogs (e.g. the directory picker) get a localized title from `currentLanguage()`/`translate()` in `tauri-bridge.ts`, and `src-tauri/Info.plist` declares `CFBundleLocalizations` (en/zh-Hans/zh-Hant) so AppKit localizes panel buttons to the system language.
- **Command naming**: `buddy:xxx` ↔ `buddy_xxx`; keep `commands.rs`, `lib.rs`, and `tauri-bridge.ts` in sync.
- **macOS traffic lights**: `trafficLightPosition.y` in `src-tauri/tauri.conf.json` is `28`, deliberately not the Electron edition's `19`. wry's inset code (`inset_traffic_lights`) lands the buttons 9pt above the configured y, so 28 reproduces the Electron layout (button frame top at 19, vertically centered with the 50px sidebar/titlebar row and its `mt-[4px]` toggle buttons).
- **Tests**: A change is not done until both `pnpm test:rust` and `pnpm test` (plus `pnpm typecheck`) are green. See `docs/TESTING.md`.
