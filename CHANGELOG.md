# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [2.0.23-tauri] - 2026-12-11

### Added
- 同步上游 v2.0.22（`650b7a87`）：Actor 输出和任务说明里的本地绝对路径、`file://`、Markdown 本地链接和 inline code 路径可点击，并用系统默认应用打开

### Changed
- 版本号对齐上游 v2.0.23；上游主分支当前与 v2.0.23 一致，没有额外未发布提交需要同步

### Not applicable
- 上游 v2.0.23（`8434ef76`）仅修复 Electron 主窗口或 `webContents` 销毁后发送事件导致后台 ACP 轮次失败的问题。Tauri 版在 macOS 关窗时隐藏而非销毁窗口，事件通过 Tokio broadcast 隔离订阅者，所有前端 `emit` 均在独立任务中忽略发送错误并继续接收，因此不存在该 Electron 专属故障路径，无需改动运行时代码

## [2.0.21-tauri] - 2026-12-02

### Added
- 同步上游 v2.0.20 的 `buddy` 命令行。同一二进制通过 `__cli` 子命令提供 create/run、status/progress、wait、result、list、start/resume、send、pause/interrupt、cancel、delete，以及 install/uninstall。桌面应用在时走 Unix socket IPC，否则回退进程内本地后端。设置页常规项可把 `buddy` 安装到 PATH，且不会覆盖非本工具管理的同名命令

### Fixed
- `buddy create`/`start`/`send` 在无桌面应用时会拉起独立 `_worker` 进程，父进程退出后任务继续执行，并用 worker/run lock 避免重复拉起。`--prompt -`、`--file -`、`send -` 以及非 TTY 管道会读取标准输入。PATH 安装在候选目录创建或写入失败时继续尝试下一个目录，并用实际写入探测可写性
- 同步上游 v2.0.21（`832ba619`、`dc24011e`）：OpenCode 原生 CLI 按主版本选择自动批准参数。2.0+ 使用 `--auto`，1.x 使用 `--dangerously-skip-permissions`；`--model` 等运行参数放在 `run` 子命令之后。版本探测失败或未安装时回退 `--auto`。绝对路径探测会把可执行文件所在目录前置到 PATH。设置页 OpenCode / WeCode OpenCode 提示文案已同步

### Not yet ported
- Electron 专属打包项（Electron 45、`node-abi`、Apple 时间戳重试、Playwright E2E）仍不移植

## [2.0.19-tauri] - 2026-11-17

### Added
- 同步上游 Electron 版 v2.0.6–v2.0.19（`davidhoo/buddy`，上游提交 `edfd283`）：DeepSeek Harness（dsh）原生 Actor；本机 Agent 声明式发现、CLI/ACP 配置、模型目录与批量更新；Skills/MCP 资源库及共享 `~/.agents` 发现；提交信息生成复用动态 Agent 与模型选择
- Rust 端新增 `agents.rs`（库存缓存、协议探测、模型枚举、版本检查和持久化后台更新队列）、`model_cache.rs`（SHA-256 启动上下文摘引、内存/磁盘 Cache-First）与 `library.rs`（Skills 导入/分配/eject、MCP 发现/新增/分配/解除管理、认证指引和 Codex ACP home 初始化）
- 渲染层同步 Agent 设置、Composer/提交弹窗模型选择、Skills/MCP 页面与用量完整性提示；桥接新增 25 个 Agent/Library 命令及 `buddy:agent-inventory`、`buddy:agent-update`、`buddy:model-catalog` 事件

### Changed
- CLI 启动器完整保留配置参数并按任务注入模型；新增 CodeBuddy 原生 CLI 适配；OpenCode 分轮 Token/费用累加；ACP 流式及最终用量落盘，任务统计与系统通知标记不完整用量
- Skills/MCP 写回支持 JSONC、TOML 与 dsh `cordis.patch.yml`，保留原生字段、冲突检测、备份和原子替换；MCP 按规范化配置聚合多来源，Skills 按物理目录去重

### Fixed
- Codex/WeCode Codex ACP 与桌面端共享 `auth.json` 符号链接，且仅在同 OAuth 账号且私有副本明确更新时回写，避免 refresh token 轮换导致认证失败
- dsh 支持直接二进制及 `npx [-y] @deepseek-ai/dsh`，规范 `--profile`/`--json` 参数顺序、stdin prompt、`--session-id` 续接和工具输出中的 Buddy 控制信号
- macOS 任务服务进程组探测将 `EPERM` 视为仍存活，避免清理误报；ACP 认证失败区分握手/会话阶段并支持重新验证

### Not ported（上游该区间未同步的内容）
- Electron 45 升级、`node-abi` 固定及 Apple 时间戳服务重试脚本：Tauri 版不使用 Electron 打包或上游发布脚本，沿用现有 Tauri 签名与更新方案
- Playwright E2E：维持不移植的既定决策，新增功能由 Rust 单测与前端 Vitest 覆盖

## [1.3.1-tauri] - 2026-09-16

### Fixed
- 同步上游 Electron 版 v1.3.1（`davidhoo/buddy`，上游提交 `3ec793c`）：从 Finder/Dock 启动时正确继承用户登录 shell 的 PATH。`shell_path.rs` 重写：剥离终端 OSC/CSI/DCS 控制序列（`strip_terminal_decorations`）后再按 `__BUDDY_ENV__:` 标记解析，避免设置页测试报「工具未找到 / spawn xxx ENOENT」；按用户真实登录 shell 提取环境（`resolve_user_shell`：`$SHELL` → macOS `dscl` 读账户登录 shell → 平台默认），posix/fish/csh 各有对应 env 脚本（`shell_kind`/`login_shell_args`/`env_script_for`），不再假定 zsh；PATH 兜底改为扫描已存在的 `~/bin` 与 `$HOME/.<name>/bin`（`discover_user_bin_dirs`），不再为单个 CLI 硬编码安装目录

## [1.3.0-tauri] - 2026-09-16

### Fixed
- 同步上游 Electron 版 v1.3.0（`davidhoo/buddy`，上游提交 `913549f`）：从 Finder/Dock 启动时继承登录 shell 的代理环境（HTTP(S)_PROXY 等 8 个变量，`PROXY_VARS`/`PROXY_PAIRS`/`apply_shell_proxy_env`），避免 agy 等需网络的 actor 在设置页测试中因无代理而超时；启动器测试超时/信号终止给出明确诊断（timedOut 优先判定为「Actor timed out after N seconds」、信号退出报 `Process terminated by signal SIGxxx`），不再显示含糊的 `Process exited with code null`；测试结果持久化 `runId`/`durationMs`/`timedOut`/`exitCode`/`signal`（落盘 `diagnostics/launcher-test-<actor>.json`）；测试错误信息与响应预览经 `redact` 脱敏；Settings 测试请求携带 `launcher.env`，子进程经 `merge_child_env` 注入

## [1.2.27-tauri] - 2026-09-16

### Added
- 同步上游 Electron 版 v1.2.27（`davidhoo/buddy`，上游合并 `fe6e139`）：原生 Antigravity（agy）Actor。Rust 端：`launchers.rs` 新增 `NativeAgy`（`--output-format stream-json --input-format stream-json --print-timeout=<buddy 超时>s`，会话恢复 `--conversation`，stdin 走 stream-json user 事件）；`parsers.rs` 新增 agy stream-json 解析（init/result/step_update，SUCCESS 门控完成判定，tool detail 提取）；`runner.rs` 接入 `RUNNING_AGY` 状态机、会话 ID 持久化与 seed 回退；`store.rs` 将 agy 纳入 transcript 保留与 `get_round_events` 用量解析
- 渲染层端到端暴露 agy：任务创建、设置页 launcher 配置、会话状态、主题派生（`--actor-agy`）与 i18n 三语文案均可选择；会话 conversation 不一致时先告警（session.mismatch 预警事件）再做成功门控

### Fixed
- 未知 wrapper 在 actor=agy 时仍判定为 `native_agy`，不再误判为 contract launcher
- 显式 result 错误会提示给用户；恢复轮次若状态仍为 ERROR 但已有真实回复，按有效完成处理，避免误杀

## [1.2.26-tauri] - 2026-09-14

### Added
- 同步上游 Electron 版 v1.2.26（`davidhoo/buddy`，上游提交 `29315635`）：任务级后台服务管理。跨轮 Worker/开发服务器走 Buddy 注入的 `"$BUDDY_SERVICE_CLI"` 命令启动与复用；任务双方确认完成、取消或删除时自动清理未要求保留的服务；支持登记外部服务（external）与用户明确要求保留的服务（--keep/keep）；应用重启后对终态/已删除/待清理任务继续清理。Rust 端：新增 `task_services.rs`（`TaskServiceManager` + 读时校验的 service schemas），记录落在 `dataRoot/runtime/services/`
- 上游的 `service-supervisor.cjs` / `service-client.cjs` 两个 Node 脚本在本仓库以 Rust 重写并嵌入应用二进制（隐藏子命令 `__service_supervisor` / `__service_client`，经 `main.rs` 分流）：supervisor 独占服务进程组的信号权（先 SIGTERM 后 SIGKILL 并校验进程组退出），client 是 actor shell 调用的短命 CLI（`$BUDDY_SERVICE_CLI` 为生成的包装脚本）。不依赖用户机器上的 Node 运行时
- 标题栏新增「取消任务」（新 IPC `buddy:cancelTask` ↔ `buddy_cancel_task`，bridge/preload/renderer 三处同步）：中止当前 actor/连通性检查、等待写入结束、清理服务后进入 CANCELLED 终态，隐藏继续按钮与输入框；与普通「停止/中断」可恢复暂停区分开；队列协调器不再把 CANCELLED 任务当阻塞者

### Fixed
- 同步上游 v1.2.26（`226a1ea0`）：Cursor 新会话与恢复会话均加 `--single-turn`，模型回合结束后不再死等后台 shell 即可交接下一轮；每轮提示追加 Cursor 回合生命周期与服务管理说明
- 启动器超时改为明确报错（`timed_out` 标记 + `LauncherTimeoutError` 文案），不再误进升级重试或会话重置；中止/超时先 SIGTERM、1.5 秒后 SIGKILL 兜底；升级关键词检测只看 CLI 纯文本诊断，跳过 JSON 事件、截断 NDJSON 与已提取的任务回复；`已更新` 关键词收紧为「已更新到/至最新版本|版本号」

## [1.2.25-tauri] - 2026-09-14

### Fixed
- 同步上游 Electron 版 v1.2.25（`davidhoo/buddy`，上游提交 `97779b47`）：原生 Cursor 重新启用 `--stream-partial-output` 恢复实时流式输出；renderer 新增 `lib/actor-stream.ts`，只把标记为 delta 的增量合并进同一行（工具/重连事件另起新行），不再一字一行刷屏
- Cursor 必须交出非空的 `result.success` 正式结果才进入下一轮：`extract_cursor_output` 不再回退拼接 assistant 增量，runner 对缺失正式结果的 native_cursor 直接失败（`CURSOR_MISSING_RESULT`），且不触发升级/上下文自动重试
- launcher 退出后不再死等被孙进程占着的 stdout/stderr 管道：按行分割器跨 chunk 重组 NDJSON 行，子进程退出后 drain 上限 `stream_drain_ms`（50–500ms），超时强制关闭管道

## [1.2.24-tauri] - 2026-08-26

### Fixed
- 同步上游 Electron 版 v1.2.24（`davidhoo/buddy`，上游提交 `c3f95eda`）：「停止」与「插队执行」现在会真正 SIGTERM 运行中的 actor 子进程，而不是只把任务翻成 PAUSED、留孤儿进程继续跑。Rust 端移植：`BuddyRunner` 新增按 `workspace_key::task_id` 键控的运行中止表（TS `runControllers` 的 `AbortController` → `Arc<AtomicBool>`，复用 `launchers.rs` 已有的 abort 入参），`interrupt`/`interrupt_and_insert` 统一走 `pause_and_abort_run`（先落 PAUSED + 清 `active_run` + 发 `actor.interrupted`（payload 带 `run_id`），再置中止标记，保证被杀运行的完成/失败回调被 `active_run.run_id` 防护安全忽略）；被中止的执行视为正常停止，不记失败、不重试、不交接
- 测试：新增 `terminates_live_launcher_process_when_interrupt_is_called` 与 `terminates_replaced_launcher_before_interrupt_and_insert_starts_new_run`（真实子进程 + `kill -0` 存活轮询，对应上游 `buddy-runner-launcher.test.ts` 两个用例；上游 PTY 用例依赖 mock，Rust 端两条路径共用同一 abort 入参，由管道用例覆盖）

## [1.2.23-tauri] - 2026-08-22

### Fixed
- 同步上游 Electron 版 v1.2.23（`davidhoo/buddy`，上游提交 `1f3556fd`）：移除 Cursor 启动器的 `--stream-partial-output` 参数，不再请求流式部分文本增量；Rust 端 `build_launcher_command` 的 `NativeCursor` 分支同步删除该参数，测试同步更新

## [1.2.22-tauri] - 2026-08-18

### Added
- 同步上游 Electron 版 v1.2.22（`davidhoo/buddy`）的「待推送提交列表」功能：检测到本地领先远端（ahead）时，`PushModal` 按从旧到新展示各待推送提交的短 SHA 与标题，推送前即可看清本次实际会推上去哪些提交
- 后端基于同一远端快照获取 `pendingCommits`（`git log --reverse --format=%h%x00%s%x00 <remote-ref>..HEAD`），与 push 可用性判定共用一次 fetch，不额外触发网络操作、不改写 push 与 Git 配置行为；仅纯 ahead（无分叉）时列出，分叉直接推送会丢远端提交，不诱导核对

### Fixed
- 移植上游 `parsePendingCommits` 的严格校验（上游提交 `3097aea6`）：遇到空输出、孤立 `hash\0`、缺结尾 NUL 的 `hash\0subject`、空 hash 记录或条数与 ahead 计数不符时直接抛错拒绝，不再静默生成 `{ hash, subject: '' }` 蒙混过计数检查；抽为纯函数 `parse_pending_commits` 并补充回归测试

## [1.2.21-tauri] - 2026-08-17

### Changed
- 版本号对齐上游 v1.2.21。上游 v1.2.21 的唯一功能改动（`FileStatus` hook 顺序修复，上游提交 `e7bd48c0`）已随 1.2.20-tauri 提前合入，本次仅为版本号对齐，无代码变化

## [1.2.20-tauri] - 2026-08-14

### Added
- 同步上游 Electron 版 v1.2.20 的功能（`davidhoo/buddy`），版本号对齐上游 v1.2.20
- 独立「推送待推送的提交」入口：工作区干净且本地领先（ahead/new_branch）时，文件状态区显示推送入口与新组件 `PushModal`；新增命令 `buddy_git_push_availability`（fetch 后比较本地 HEAD 与目标远端分支，fetch 失败上浮报错而非伪装可推送）与 `buddy_git_push`（只推已有提交，不产生新提交、不改动工作区，失败保留原始 Git stderr）；推送参数解析抽出 `resolve_push_args` 供「提交后推送」与「独立推送」共用，首次推送与 alternate-remote 语义不分叉
- 提交弹窗远端下拉项同时展示脱敏后的 push URL（HTTP(S) 去除 userinfo 凭据，SSH/scp 风格原样显示）；option value 与项目级选择记忆仍只用 remote 名称
- 测试：Rust 327 → 338，前端 200 → 230（新增 push-modal 测试与 file-status 待推送入口用例）

### Fixed
- 同步上游热修 `e7bd48c0`（上游记为 1.2.21）：修复 Git 状态从加载中变为已加载时，`FileStatus` 条件调用 hooks 导致 React #310、整个界面无法渲染的问题——推送检测相关 hooks（`useMemo` / `useGitPushAvailability`）上移到早退 return 之前，`gitStatus` 访问改为可选链
- 修复既有 flaky 测试 `commit_message::tests::timeout_error_when_actor_runs_past_deadline`：脚本改为 `exec sleep 60`，避免 sh 被 SIGTERM 后孤儿 `sleep` 持有 stdout 管道导致 reader 阻塞 60s（干净树上约 4/5 概率失败，与本次功能无关）

## [1.2.19-tauri] - 2026-08-13

### Added
- 同步上游 Electron 版 v1.2.15–v1.2.19 的功能与修复（`davidhoo/buddy`），版本号对齐上游 v1.2.19
- Git 状态新增当前分支 upstream 信息（`GitStatusResult.upstream`）：提交弹窗远端下拉标注默认跟踪的 `remote/branch`；支持无 upstream 的首次推送（`push --set-upstream`），远端发现改用 `git remote get-url --push`；`buddy_git_commit_and_push` 返回 `GitCommitPushResult`（commitHash/pushStatus/remote/upstreamCreated/pushError），推送失败不再吞掉本地提交
- 侧栏右键/「...」上下文菜单（新组件 `SidebarActionMenu`）：项目菜单（重命名、复制路径、Finder 显示、移除）与任务菜单；任务数据目录可直接打开
- 新建任务：任务 ID 前后端统一校验（新模块 `task_id.rs` + `src/shared/task-id.ts`，仅拒绝空、>64 码点、`/`、`.`/`..`、控制字符），先校验再建目录；执行方式开关移至弹窗底部（新共享组件 `Switch`）
- Cursor 模型检测（`~/.cursor/cli-config.json`，`selectedModel` 优先，Auto 显示 `displayModelId`）与 camelCase usage 统计兼容（`inputTokens`/`outputTokens`/`cacheReadTokens`）
- `Task` 新增 `task_dir` 字段（列表时动态计算，不落盘）

### Changed
- 自动更新区分后台/手动检查：后台检查的进行中状态与失败对用户静默，手动检查可提升进行中的后台检查；single-flight 守卫与按操作错误去重；通知与侧栏按 check/download/install 阶段展示差异化标题
- 移除任务运行中禁用提交入口的限制；提交弹窗远端标签与下拉框同行布局
- `buddy_git_commit_and_push` 的 `push` 缺省值对齐上游默认 `true`
- 测试：Rust 298 → 327，前端 146 → 200（新增 create-task-modal、message-bubble-task-stats、sidebar-action-menu、switch 等测试）

### Not ported（上游该区间未同步的内容）
- 发布流程远程验证门（`scripts/publish-release.sh` 等 8 个提交）：Electron 发布基建，Tauri 版有自己的签名/发布方案，见 `docs/LOCAL_SIGNING.md`、`docs/UPDATER.md`
- `shell:openInFinder` 失败显式抛错：Tauri 版经 plugin-opener 的 `revealItemInDir`，失败天然 reject，无需移植

## [1.2.14-tauri] - 2026-08-11

### Added
- 同步上游 Electron 版 v1.2.10–v1.2.14 的功能与修复（`davidhoo/buddy`）
- 提交信息生成重构（移植自上游 `commit-message.ts` → 新模块 `commit_message.rs`）：支持选择全部 5 个 Actor（Claude/Codex/Cursor/OpenCode/Kimi，记忆上次选择），基于所选文件的**实际 diff**（200KB 截断、未跟踪文件合成 diff、二进制提示）生成，输出走 JSON 协议（`{"type":"commit_message","message":...}`）并带 Conventional Commits 校验与思考/工具调用标记剔除
- 自动更新错误处理：新增 `installing` / `error`（含 check/download/install 阶段标记）事件，安装失败展示真实错误（经 `redact.rs` 脱敏）并支持重试；侧边栏与更新通知组件新增「安装中」「更新失败」状态
- 脱敏规则新增 4 条：`token=`、`cookie=`、`Bearer ` token、PEM 私钥块
- 复制会话 ID 成功后切换为对号图标，5 秒后自动恢复，随任务切换重置
- 前端测试新增 50 个（96 → 146）：file-status、status-bar、sidebar、update-notification、use-updater 五组用例自上游移植

### Changed
- `buddy_generate_commit_message` 命令改为单对象入参 `{ repoRoot, actor, lang?, paths, taskSettings? }`，返回 `{ message }`；`updater_check`/`updater_download`/`updater_install` 失败时返回错误
- `run_launcher` / `run_launcher_with_pty` 支持中断信号（abort 时 SIGTERM 子进程后正常返回），提交信息生成取消不再误杀
- 提交并推送弹窗禁止点击遮罩关闭；Escape 监听只在卸载时清理，状态栏重渲染不再误取消生成
- Rust 测试 266 → 298（commit_message 32、redact 4、updater 事件载荷等）

### Not ported（上游该区间未同步的内容）
- Apple Development 签名迁移、`scripts/release.sh` / `verify-release-signing.sh`（Electron 发布基建，Tauri 版有自己的签名方案，见 `docs/LOCAL_SIGNING.md`）
- Playwright E2E 测试（维持不移植的既定决策，见 `docs/TESTING.md`）

## [1.2.9-tauri] - 2026-08-05

### Changed
- Tauri 移植：后端由 Electron 主进程（Node.js/TypeScript）整体重写为 Rust（`src-tauri/src/buddy/`，`BuddyCoreService` = `BuddyStore` + `BuddyRunner` + `BuddyEventBus` + `QueueCoordinator`），功能与 1.2.9 完全对齐
- IPC 由 `buddy:xxx` channel 改为 Tauri command `buddy_xxx`（snake_case），前端经 `src/lib/tauri-bridge.ts` 的 `invoke`/`listen` 访问，渲染进程代码零改动
- PTY 由 node-pty 切换为 `portable-pty` crate；自动更新由 electron-updater 切换为 tauri-plugin-updater（签名密钥对，见 `docs/UPDATER.md`）
- 数据目录与 Electron 版共享 `~/Library/Application Support/buddy/`，JSON 格式逐字节兼容，任务可在两版间无缝切换
- 测试基线：Rust 单测 257 个（`cargo test`）+ 前端 vitest 96 个；原 Playwright E2E 未移植，见 `docs/TESTING.md`

---

## [1.2.9] - 2026-08-04

### Fixed
- 修复通过 WeCode 启动 Claude actor 时模型名显示错误：现在从 `~/.wecode-cli/config.json` 读取实际生效模型，不再错误回退到 `~/.claude/settings.json` 导致显示过期的 Claude 模型

### Changed
- 重构 WeCode 命令识别为共享工具函数（`isWecodeCommand`/`isWecodeClaudeCommand`/`isWecodeCodexCommand`），启动器类型判定与模型检测共用同一套规则，消除重复实现（内部改进，无行为变化）

---

## [1.2.8] - 2026-07-31

### Added
- Git 变更弹窗：支持查看每行 diff、按文件勾选暂存后只提交所选文件，并可在生成提交信息时随时打断生成过程
- 分支切换/创建弹窗：列出本地分支并切换，或从当前 HEAD 创建新分支
- Kimi Code 与 OpenCode 用量与模型读取：Kimi 的 token 用量和模型从其会话 `wire.jsonl` 按轮次时间窗归集，OpenCode 的模型从会话存储（SQLite 或旧版 JSON）读取，运行详情与轮次事件不再缺失模型名
- 模型检测增强：命令行 `-m`/`--model` 参数优先识别；新增对 Claude（`~/.claude/settings.json` 的 `env.ANTHROPIC_MODEL`）与 Kimi Code（`~/.kimi-code/config.toml`）的检测，并按实际 CLI 类型而非 Actor 名判断
- 通用确认弹窗组件与文件状态列表展示

### Changed
- 提交信息生成改用 `--tools ''` + `--no-session-persistence`：禁用 Agent 工具循环与会话持久化，生成耗时由数分钟降至约 5-10 秒，并自动剔除弱模型输出的解释性前言
- 重构任务状态图标为独立组件，统一图标与主题派生的类型判定
- 优化变更弹窗交互与设置项联动，diff 弹窗内边距与抽屉对齐

### Fixed
- 修正分支状态解析与变更弹窗图标渲染

---

## [1.2.7] - 2026-07-31

### Added
- 支持 Cursor CLI（cursor-agent）作为协作 Actor：新增 `cursor` 启动器，自动识别 `cursor-agent`/`agent` 可执行文件，使用 `--print --force --output-format stream-json --stream-partial-output` 流式输出并支持 `--resume` 续接会话。Cursor 与 Claude/Codex/OpenCode/Kimi 一致，支持会话 ID 持久化、seed 会话、状态机与转义解析，可加入双 Actor 协作循环

### Fixed
- 抑制 reconcile 风暴并对队列阻塞事件去重：per-workspace 串行锁改为合并式 reconcile（runReconcileChain），新增 BlockSignature 对 queue.blocked 去重，区分显式 immediate 任务与遗留任务的阻塞行为

## [1.2.6] - 2026-07-21

### Added
- 变更文件 diff 查看弹窗：右侧「文件状态-变更」行改为可点击按钮，弹出 ChangesModal 展示所有变更文件；文件列表采用抽屉式折叠，点击展开后通过 React Query 按需加载 git diff，语法着色显示（`@@` 高亮、`+` 绿、`-` 红），支持 Esc/遮罩关闭
- 新增 `gitFileDiff` IPC 链路（git.ts → service → handler → preload → renderer），支持单文件 unified diff 获取（优先 `git diff HEAD`，无 HEAD 回退 staged+unstaged 拼接，未跟踪文件合成伪 diff，二进制文件提示，200KB 截断）
- 新增 `session-insight.ts`：从 actor 本地会话存储读取 stdout 中缺失的模型名和 token 用量——kimi 从 `~/.kimi-code/sessions/*/<sessionId>/agents/*/wire.jsonl` 的 `usage.record` 聚合输入/输出/缓存 token；opencode 从 SQLite/JSON 会话存储读取模型名
- `getTaskStats` 新增 kimi token 时间窗归因：利用 transcript 时间戳和 `elapsed_ms` 构造运行窗口（±5s 容差），将 wire.jsonl 的 usage 记录归因到对应 run，健康检查 ping 用量在窗口外不会误计
- `model-detect.ts`：kimi 配置路径改为 `~/.kimi-code/config.toml` 优先（`~/.kimi` 兜底）；opencode 新增从 launcher 命令解析 `-m`/`--model`/`--model=`
- 任务完成总结消息末尾新增「点击查看变更文件」链接，点击弹出与右侧「文件状态-变更」相同的 ChangesModal diff 弹窗（MessageBubble → ChatArea → App 透传 `onViewChanges`，App 内按当前任务 repo 拉取 gitStatus）
- 右侧「文件状态-分支」行改为可点击，弹出分支切换弹窗（BranchModal）：列出本地分支并标记当前分支，点击即执行 `git checkout`；切换失败时在弹窗内展示 git 报错且不切换，成功后自动关闭并刷新 git 状态；新增 `gitBranches`/`gitCheckout` IPC 链路（分支名合法性校验防注入）
- BranchModal 新增「创建新分支」功能：弹窗顶部输入框 + 创建按钮（Enter 快捷提交），执行 `git checkout -b` 从当前 HEAD 创建并切换；失败在弹窗内展示报错，成功自动关闭并刷新；新增 `gitCreateBranch` IPC 链路

### Changed
- `BuddyStore.getRoundEvents` 模型回退链：kimi/opencode 优先从会话存储读取模型，再回退到配置文件

## [1.2.5] - 2026-07-13

### Added
- 新增按项目 FIFO 任务队列执行模式：创建任务时可选择「立即执行」或「排队执行」，排队任务在前置任务完成后自动推进，也可手动「立即执行」插队（更早的未完成排队任务标记为 superseded，数据保留）
- 新增 `QueueCoordinator`：基于磁盘状态重算每个 workspace 队列快照，per-workspace 串行 reconcile 锁保证同一等待任务只启动一次
- 数据模型扩展：新增 `QUEUED` 状态、`execution_mode`(immediate|queued) 与 `TaskQueueInfo`（waiting/active/superseded）；`Task` 增加 `created_at` 用于稳定排序
- 渲染层：创建任务弹窗新增执行方式切换；新增排队「立即执行」浮层显示排队位置/superseded 状态；Sidebar/StatusBar/TitleBar 处理 QUEUED 状态样式；i18n 补充 queue.* 事件与状态文案（zh-CN/zh-TW/en）
- `recoverInterruptedRuns` 扩展 `PINGING` 重置并在恢复后 rebuildAndReconcileAll；`deleteTask` 触发队列重新调度
- 新增 `buddy-queue-coordinator.test.ts` 单元测试

### Changed
- `detectModelFromConfig` 新增 `command` 参数：当通过 `wecode codex` 启动 codex 时，从 `~/.wecode-cli/config.json` 的 `codex.model` 读取实际模型，而非 `~/.codex/config.toml`（wecode 不会回写 config.toml）
- `BuddyStore.getRoundEvents` 与 `BuddyCoreService.getRoundEvents` 透传 `command`；当调用方未传入时，从任务 settings 的 `launchers[actor].command` 补全

---

## [1.2.4] - 2026-07-10

### Changed
- `detectModelFromConfig` 新增 `command` 参数，通过 `isWecodeCodexCommand` 判断命令是否为 `wecode codex`
- 当通过 wecode 启动 codex 时，从 `~/.wecode-cli/config.json` 的 `codex.model` 读取实际模型，而非 `~/.codex/config.toml`（wecode 不会回写 config.toml）
- `BuddyStore.getRoundEvents` 与 `BuddyCoreService.getRoundEvents` 透传 `command`；当调用方未传入时，从任务 settings 的 `launchers[actor].command` 补全
- 补充 wecode 配置缺失/无 codex.model、普通 codex、command 为空等分支的单元测试

---

## [1.2.3] - 2026-07-10

### Changed
- 统一 `formatDuration` 为 `xdxhxmxs` 紧凑英文格式，主进程通知与渲染进程逻辑一致
- 新增天(d)级别时长支持，移除渲染进程 600s 阈值特殊分支，sub-second 统一用 `Math.max(0, Math.floor(ms))` 防止负值

### Fixed
- 通知文案由中文（如「18分42秒」）改为紧凑格式（如 18m42s）
- 补充 `formatDuration` 单元测试，覆盖 ms/s/m/h/d 各级别

---

## [1.2.2] - 2026-07-07

### Added
- 项目从 GitLab 迁移至 GitHub 并重命名为 Buddy，作为迁移后首个正式发布
- 同步 buddy-macos v1.0.18 → v1.2.2 的全部功能：任务状态系统通知、任务附件处理、健康检查、紧凑重试与升级重试等
- 新增 GitHub Pages 官网与最佳实践文档，支持 push 到 main 自动部署
- Composer 支持附件上传，ChatArea / MessageBubble / Sidebar / SettingsContent 等界面同步增强

### Changed
- Runner 重构，扩展任务状态机与轮次处理逻辑（+808 行）
- i18n 扩展中英文资源，新增大量 UI 文案
- 应用图标同步更新

### Fixed
- 修复 README 章节顺序：特性列表曾被官网章节截断
- 官网首页卡片栅格宽度扩展至整段宽度（1400px）

---

## [1.0.18] - 2026-06-03

### Added
- 任务右键菜单：悬停任务行显示「⋯」按钮，点击展开菜单可重命名、置顶/取消置顶、删除
- 任务重命名：支持给任务设置自定义显示名称，替代默认的任务 ID
- 设置页新增「连续失败上限」配置项，可自行调整自动暂停阈值

### Changed
- 连续失败默认上限从 3 调至 10，减少正常使用中的误暂停
- 侧边栏任务操作从独立按钮改为统一的「⋯」菜单入口，界面更简洁

### Fixed
- 修复多项目切换时提交反馈显示在错误项目下的问题

---

## [1.0.17] - 2026-06-02

### Fixed
- 修复 git 提交信息生成超时后仍返回部分输出的问题：超时时间从 30s 提升到 120s，超时终止后不再将截断的不完整输出当作有效提交信息

---

## [1.0.16] - 2026-06-01

### Added
- 任务完成统计直接嵌入消息流：双确认结束时统计表随消息一同展示，无需额外加载查询
- 提交反馈组件改进：成功/失败提示移入文件状态区域，6 秒自动消失，带图标和关闭按钮

### Changed
- break 决策提示优化：收到对端 break 请求时，明确要求只做确认或驳回决策，不再开始新工作

### Fixed
- 修复 Claude 流式输出含 tool_result 时 JSONL 解析断裂的问题：被截断的事件不再阻塞后续有效事件的解析，buddy JSON 提取不再被 tool_result 中的 "content" 键干扰
- 修复 OpenCode/Kimi 通过 echo 命令输出 buddy JSON 时 break 信号无法被检测的问题：流式解析和输出提取均支持从 tool_use 事件中识别 buddy 消息，prompt 增加禁止使用 shell 命令输出 JSON 的规则
- 修复任务完成统计表中费用列在部分情况下仍显示的问题：移除不可靠的费用列展示

---

## [1.0.15] - 2026-06-01

### Changed
- Actor 退出错误信息更精准：区分信号杀死（如超时）与退出码，替代原来的硬编码文本
- PING 超时从 30 秒提升到 120 秒，减少网络较慢时的误超时
- 原生 Actor（Claude/OpenCode/Kimi）输出做规范化处理，统一生成 `{type, content}` JSON 格式，确保下游解析一致

### Fixed
- 修复 Claude 模型名称未正确提取的问题：从 modelUsage 对象中读取模型名称作为回退
- 移除轮次事件与任务统计中的费用（cost）显示，避免数据不准确时误导用户

---

## [1.0.14] - 2026-06-01

### Added
- 任务完成时展示汇总统计表：双 Actor 的模型、Token 用量（含缓存读取）、耗时、费用、轮次一目了然，合计行显示任务整体开销

### Changed
- 新建任务时默认使用当前选中任务的项目路径，减少重复输入

### Fixed
- 修复 GitHub Release 资产链接上传失败的问题：改用 gh release upload 命令

---

## [1.0.13] - 2026-06-01

### Added
- 支持从 Actor 配置文件回退检测模型名称：当流式输出中无法获取模型信息时，自动读取 opencode、codex、kimi 的本地配置文件作为回退，确保运行详情中的模型名称展示更可靠

### Fixed
- 过滤 stderr 中的 CLI 警告信息（如 `--dangerously-skip-permissions` 提示），避免因无害警告导致任务误报执行失败
- 过滤更多系统级事件（init、warning 等子类型），避免非 Actor 内容干扰任务状态判断

---

## [1.0.12] - 2026-06-01

### Fixed
- 修复 Claude Code 仅输出 system/hook 噪声事件时，原始 JSON 被当作错误消息展示的问题；现在过滤噪声事件并提供更有意义的错误提示
- 修复 `release.sh` 重复发布时资产链接创建失败的问题；改为先删除已有链接再重新创建，并打印警告而非静默忽略错误

### Changed
- Codex 输出解析增强：支持 tool_call 事件的工具名称和参数展示，优先提取 text/output_text 类型内容

---

## [1.0.11] - 2026-06-01

### Added
- 运行详情面板：支持展开查看每轮 Actor 运行的模型、耗时、Token 用量等详细信息
- 事件类型可读化：原始事件类型以友好标签展示，支持展开/折叠查看详情
- Kimi/OpenAI 兼容格式的 Token 用量解析（input_tokens/prompt_tokens/output_tokens/completion_tokens）和模型识别
- OpenCode 模型信息提取（从 step_finish 的 respondedModelID/requestedModelID 获取）

### Changed
- 当 Actor 未提供运行时长时，基于首末事件时间戳回退计算

---

## [1.0.10] - 2026-05-29

### Added
- 外部链接自动在系统浏览器中打开：应用内点击链接不再导航到空白页，而是拦截并调用系统浏览器
- Break 驳回机制：当一方请求 break 而另一方继续修改代码时，break 请求被驳回，请求方需重新审查变更后再确认
- `shell:openExternal` IPC 通道，供渲染进程打开外部 URL

### Changed
- 健康检查 prompt 改为更自然的问候式，不再要求固定 JSON 格式回复
- 健康检查增加空响应校验，actor 返回空内容视为失败
- Codex actor 健康检查优先使用 threadId 显示会话标识
- 更新下载完成后侧边栏按钮改为醒目的主色样式，文案改为"重启并更新"
- Launcher 配置输入框与保存按钮改为行内布局，改善编辑体验

---

## [1.0.9] - 2026-05-29

### Added
- Actor 连通性健康检查：任务首次启动时自动 ping 两个 actor，验证可用性后再执行任务，避免在 actor 不可用时盲目运行
- 健康检查失败时任务直接结束并显示详细错误信息，便于快速定位问题

### Changed
- 空字符串的 launcher command 自动回退到 actor 名称作为默认值

---

## [1.0.8] - 2026-05-29

### Changed
- Actor 失败处理增强：识别"静默失败"和"幽灵输出"，连续失败达到上限时自动暂停而非无限重试
- 对端已请求 break 时，当前 actor 失败自动确认 dual-break 结束任务
- 更新器开启自动下载并增加 30 分钟周期性检查
- 更新按钮区分"检查更新"与"安装更新"两种状态

### Fixed
- 修复 repoRoot 被写入 [object Object] 的问题，增加类型守卫与 localStorage 清理
- 修复 onCreateTask 调用缺少空括号导致的类型错误
- 修复 running-status 展开面板底部边框断线

---

## [1.0.7] - 2026-05-29

### Added
- 运行时可展开 Actor 实时输出面板，查看 AI Actor 的 stdout 流式输出
- 欢迎页增加"新建任务"按钮与 CLI 配置提示

### Changed
- Prompt 增加连续失败信息和循环卡顿时的 break 指引，避免 Actor 陷入无效循环
- 语言检测增加主进程 locale 作为 fallback，改善非浏览器环境的语言识别
- 禁用更新器差量下载，避免下载不完整问题
- ChatArea 滚动按钮在面板展开时隐藏，min-h-0 修复 flex 溢出

---

## [1.0.6] - 2026-05-29

### Fixed

- 修复自动更新下载完成后，状态被 checking/not-available 事件回退的问题
- 修复窗口销毁后菜单操作和更新器推送事件导致崩溃的问题

### Changed

- 更新器错误事件改为 not-available，简化状态机
- 侧边栏品牌文字布局修复，防止更新按钮挤压
- 发布脚本支持部署固定名称的最新安装包（buddy-arm64.dmg / buddy-x64.dmg）

---

## [1.0.5] - 2026-05-29

### Changed

- 更新项目标题、Slogan 和安装说明 (docs: readme)

---

## [1.0.4] - 2026-05-29

### Added

- 改为手动下载更新，侧边栏显示更新状态徽标 (feat: updater)

### Changed

- 优化 /release 命令，优先使用 upstream 远程仓库

---

## [1.0.3] - 2026-05-29

### Changed

- 移除 CI 配置，发布流程全部由本地 release.sh 完成
- 精简 CI 配置，移除 typecheck 和 unit-test

### Fixed

- release.sh 已存在的资产链接用 PUT 覆盖而非跳过
- release.sh Release 已存在时只更新资产链接，不覆盖 name/notes
- release.sh Release 创建失败时容忍已存在的资产链接

---

## [1.0.0] - 2026-05-28

### Added

- 原生 Buddy Core：TypeScript 重写 buddy-python 的双 Actor 轮转、break 双确认、失败暂停、session 复用
- 支持 4 种 AI Actor：Claude Code、Codex、OpenCode、Kimi Code（含变体检测）
- 任务状态机：READY → RUNNING → PAUSED/DONE/FAILED 完整生命周期
- 指令队列：运行期间可排队发送指令，轮次结束后连续执行
- Git 集成：本地化 conventional commit 消息自动生成、变更文件查看、提交与推送
- 消息附件：支持在对话中附加文件内容
- 新手引导：首次使用时的引导提示
- 记住上次选中的任务
- 任务未读状态指示
- 三栏 UI 布局：Sidebar + Chat + Right Panel
- 23 套预设主题，CSS 自定义属性驱动，支持自定义颜色选择器
- 国际化：中文简体 / 中文繁体 / 英文，CJK 自动检测
- 快捷键系统：可配置发送快捷键、Cmd+1/2/3/4 标签页切换、Cmd+Enter 发送
- macOS 原生菜单栏国际化
- 与 buddy-python 数据目录兼容（`~/Library/Application Support/buddy/`）
- 应用崩溃/重启后任务状态完整恢复
- GitHub Actions 流水线配置
- DMG 打包（arm64 / x64 分架构构建）

### Changed

- 移除倒计时机制，Actor 完成后直接启动下一轮
- 从 HTTP 代理架构迁移到原生 IPC 架构（移除 Python 运行时依赖）
- 全局设置中管理 max_rounds 和任务相关参数
- Actor 错误消息包含所有输出来源
- 默认 launcher 命令设为 actor 名称而非空字符串
- 侧边栏项目可折叠
- 紧凑的弹窗布局，可折叠的侧边栏事件
- 简化侧边栏行和状态栏布局

### Fixed

- 修复 macOS PATH 环境变量问题，Actor 子进程可正确找到 CLI 工具
- 修复 JSON 流式输出解析增强
- 修复 git status 路径解析截断首字符
- 防御性处理 gitStatus.files 可能为 undefined
- 统一侧边栏与弹窗的文件变更汇总计算
- 修复提交弹窗 +/- 列对齐和汇总数据不一致
- 修复弹窗 Escape 关闭与远程仓库选择记忆
- 目录选择对话框支持创建新目录并消除重复配置
- CommitModal 生成完成后自动聚焦提交信息输入框
- 统一下拉菜单样式
- 与 buddy-python 对齐 workspace key 哈希算法
- 允许 READY 和 FAILED 状态的任务重新启动
- 加载旧版 Buddy 数据兼容
- 保留原生 CLI 设置不被覆盖
- 移除已完成的 actor 文本从事件摘要中隐藏
- 修复侧边栏任务行 hover 对齐

---

## 早期开发阶段 - 2026-05-22 ~ 2026-05-25

### Added

- Electron 主进程与窗口管理器
- React 基础结构 + Tailwind CSS
- API 客户端与 React hooks
- 标题栏、侧边栏、状态栏、聊天区组件
- 组件集成到主应用
- E2E 测试基础框架
- 构建与打包配置
- MVP 设计与实施计划
- 可调整大小的侧边栏和状态栏、窗口拖拽
- 加载与错误状态
- 健康检查与错误处理
- Buddy session 工作流
- 侧边栏状态指示器
- 项目管理、自动开始倒计时、错误文本解码
- 任务置顶功能
- i18n (zh-CN/zh-TW/en) 与可配置发送快捷键

### Changed

- 从 HTTP API 代理迁移到 Vite 代理解决 CORS

### Fixed

- 侧边栏任务置顶时移除水平滚动条
- 侧边栏切换图标与状态栏样式统一

---

## 设计与规划 - 2026-05-22

### Added

- 项目需求文档 (REQUIREMENTS.md)
- 项目结构初始化

[1.2.9]: https://github.com/davidhoo/buddy/releases/tag/v1.2.9
[1.2.7]: https://github.com/davidhoo/buddy/releases/tag/v1.2.7
[1.2.8]: https://github.com/davidhoo/buddy/releases/tag/v1.2.8
[1.2.2]: https://github.com/davidhoo/buddy/releases/tag/v1.2.2
[1.0.18]: https://github.com/davidhoo/buddy/releases/tag/v1.0.18
[1.0.17]: https://github.com/davidhoo/buddy/releases/tag/v1.0.17
[1.0.16]: https://github.com/davidhoo/buddy/releases/tag/v1.0.16
[1.0.15]: https://github.com/davidhoo/buddy/releases/tag/v1.0.15
[1.0.14]: https://github.com/davidhoo/buddy/releases/tag/v1.0.14
[1.0.13]: https://github.com/davidhoo/buddy/releases/tag/v1.0.13
[1.0.12]: https://github.com/davidhoo/buddy/releases/tag/v1.0.12
[1.0.11]: https://github.com/davidhoo/buddy/releases/tag/v1.0.11
[1.0.10]: https://github.com/davidhoo/buddy/releases/tag/v1.0.10
[1.0.9]: https://github.com/davidhoo/buddy/releases/tag/v1.0.9
[1.0.8]: https://github.com/davidhoo/buddy/releases/tag/v1.0.8
[1.0.7]: https://github.com/davidhoo/buddy/releases/tag/v1.0.7
[1.0.6]: https://github.com/davidhoo/buddy/releases/tag/v1.0.6
[1.0.5]: https://github.com/davidhoo/buddy/releases/tag/v1.0.5
[1.0.4]: https://github.com/davidhoo/buddy/releases/tag/v1.0.4
[1.0.3]: https://github.com/davidhoo/buddy/releases/tag/v1.0.3
[1.0.0]: https://github.com/davidhoo/buddy/releases/tag/v1.0.0
