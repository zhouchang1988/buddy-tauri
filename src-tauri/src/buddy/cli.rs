//! `buddy` command-line interface. Port of `src/main/buddy/cli.ts`.
//!
//! `--local` (or no running app) drives [`BuddyCoreService`] in-process.
//! Otherwise commands go through the desktop app's Unix socket.

use crate::buddy::cli_install::{
    install_buddy_cli, uninstall_buddy_cli, CliInstallerOptions,
};
use crate::buddy::cli_server::{resolve_socket_path, rpc_call};
use crate::buddy::paths::{canonical_repo_root, workspace_key_for_repo};
use crate::buddy::prompts::{actor_display_name, implementer_actor, is_solo_task, reviewer_actor};
use crate::buddy::service::{BuddyCoreService, BuddyCoreServiceOptions};
use crate::buddy::task_id::validate_task_id;
use crate::buddy::types::{
    CountdownInput, CreateTaskInput, ExecutionMode, GlobalSettings, Launcher, SendMessageInput,
    StartTaskInput, Task, TaskDetail, TaskStatus,
};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const HELP: &str = "\
Buddy CLI - 单 Agent / 双 AI 协同编程编排工具

用法:
  buddy <命令> [选项]

命令:
  create [任务描述]      创建新任务（默认立即启动）
  run [任务描述]         创建任务并等待双端轮转完成，直接输出最终结果
  status <task-id>       查看任务当前进度、状态、轮次和最新回复
  wait <task-id>         等待已有任务轮转完成并输出最终结果
  result <task-id>       获取任务的最终结论与各 Actor 输出
  list                   列出所有工作区中的任务
  start <task-id>        启动或继续运行任务
  send <task-id> [消息]  向任务发送消息，或在运行中追加指令到队列
  pause <task-id>        打断/暂停正在运行的任务
  cancel <task-id>       取消任务并清理关联的后台服务
  delete <task-id>       删除任务
  install-cli            将 buddy 命令安装到系统 PATH
  uninstall-cli          从系统 PATH 中卸载 buddy 命令

全局选项:
  --data-root <路径>     指定 Buddy 数据目录
  --local                强制使用本地无头模式（不连接 Buddy App IPC）
  --no-launch            App 未运行时不自动后台拉起 Buddy.app
  --json                 输出机器可读的 JSON 格式
  -q, --quiet            隐藏 stderr 上的实时进度日志
  -h, --help             显示本帮助信息
  -v, --version          查看 Buddy CLI 版本号

创建与运行任务选项:
  -t, --task-id <标题>         任务标题 / ID（支持中文，省略时自动从描述首行生成）
  -p, --prompt <文本>          任务描述文本（传 '-' 表示从标准输入读取）
  -f, --file <路径>            从文件读取任务描述
  -c, --context <文本>         补充背景上下文文本
  --context-file <路径>        从文件读取背景上下文
  -r, --repo <目录>            任务工作目录 / Git 仓库路径（默认当前目录）
  --implementer <actor>        执行者（默认: claude）
  --reviewer <actor>           审查者（默认: codex；若执行者为 codex 则默认 claude）
  --solo                       单 Agent 模式，不配置审查者，执行者 break 后直接结束
  --implementer-model <模型>   覆盖执行者使用的模型 ID
  --reviewer-model <模型>      覆盖审查者使用的模型 ID
  --mode <immediate|queued>    执行模式：immediate 立即执行 / queued 排队执行（默认: immediate）
  --no-start                   仅创建任务，不自动启动（仅 create 有效）
  --wait                       创建或启动后阻塞等待任务结束
  --timeout <秒>               等待超时时间（秒）
  --poll-interval <毫秒>       状态轮询间隔（默认: 500 毫秒）
  --transcript                 在结果中附带完整对话记录

支持的 Actor:
  claude, codex, cursor, agy, opencode, kimi, dsh,
  wecode_claude, wecode_codex, wecode_opencode

查询与控制选项:
  -w, --workspace <key>        当存在同名任务时按 workspace key 消歧
  --status <状态>              按任务状态过滤 list 输出（如 DONE / PAUSED / FAILED）
  -n, --limit <数量>           限制 list 返回的任务条数
  --actor <actor>              为 start / send 指定目标 Actor
  -m, --message <文本>         为 start / send 指定消息内容
  --enqueue                    强制将消息加入指令队列（send）

示例:
  # 异步创建任务，完整指定标题、工作目录、执行者、审查者与任务描述
  buddy create -t \"修复登录超时\" -r ~/Code/my-app --implementer claude --reviewer codex -p \"排查重试逻辑并补齐单测\"

  # 从 Markdown 文件读取描述，阻塞等待轮转结束并返回 JSON 结果
  buddy run -t \"重构订单状态机\" -r ~/Code/my-app --implementer wecode_claude --reviewer cursor -f ./spec.md --json

  # 查询任务进度、等待完成并读取完整结果
  buddy status \"修复登录超时\"
  buddy wait \"修复登录超时\"
  buddy result \"修复登录超时\" --transcript
";

const VALUE_FLAGS: &[&str] = &[
    "data-root",
    "task-id",
    "prompt",
    "file",
    "context",
    "context-file",
    "repo",
    "workspace",
    "implementer",
    "reviewer",
    "implementer-model",
    "reviewer-model",
    "mode",
    "timeout",
    "poll-interval",
    "actor",
    "message",
    "status",
    "limit",
    "reconcile",
    "bin-dir",
];

#[derive(Clone)]
enum Flag {
    Bool(bool),
    Str(String),
}

pub struct CliIo {
    pub stdout: Arc<dyn Fn(&str) + Send + Sync>,
    pub stderr: Arc<dyn Fn(&str) + Send + Sync>,
    pub cwd: PathBuf,
    pub stdin_text: Option<String>,
}

impl Default for CliIo {
    fn default() -> Self {
        CliIo {
            stdout: Arc::new(|text| {
                use std::io::Write;
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(text.as_bytes());
            }),
            stderr: Arc::new(|text| {
                use std::io::Write;
                let mut err = std::io::stderr().lock();
                let _ = err.write_all(text.as_bytes());
            }),
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            stdin_text: None,
        }
    }
}

pub fn cli_main(args: &[String]) -> i32 {
    crate::buddy::shell_path::fix_shell_path();
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("buddy: {error}");
            return 1;
        }
    };
    runtime.block_on(run_buddy_cli(args, CliIo::default()))
}

pub fn is_cli_invocation(arg: &str) -> bool {
    matches!(
        arg,
        "__cli"
            | "create"
            | "run"
            | "status"
            | "progress"
            | "wait"
            | "result"
            | "list"
            | "ls"
            | "start"
            | "resume"
            | "send"
            | "pause"
            | "interrupt"
            | "cancel"
            | "delete"
            | "rm"
            | "install"
            | "install-cli"
            | "uninstall"
            | "uninstall-cli"
            | "help"
            | "task"
            | "_worker"
            | "--help"
            | "--version"
            | "-h"
            | "-v"
            | "--json"
            | "--local"
    )
}

pub async fn run_buddy_cli(argv: &[String], io: CliIo) -> i32 {
    let stdout = io.stdout.clone();
    let stderr = io.stderr.clone();
    match run_inner(argv, &io).await {
        Ok(code) => code,
        Err(message) => {
            if argv.iter().any(|arg| arg == "--json") {
                stdout(&format!("{}\n", pretty(&json!({ "error": message }))));
            } else {
                stderr(&format!("✗ Error: {message}\n"));
            }
            1
        }
    }
}

async fn run_inner(argv: &[String], io: &CliIo) -> Result<i32, String> {
    let parsed = parse_args(argv)?;
    if flag_bool(&parsed.flags, "version") {
        let version = env!("CARGO_PKG_VERSION");
        if flag_bool(&parsed.flags, "json") {
            (io.stdout)(&format!(
                "{}\n",
                pretty(&json!({ "name": "buddy", "version": version }))
            ));
        } else {
            (io.stdout)(&format!("buddy {version}\n"));
        }
        return Ok(0);
    }
    if parsed.positionals.is_empty() || parsed.positionals.first().map(String::as_str) == Some("help") || flag_bool(&parsed.flags, "help")
    {
        (io.stdout)(HELP);
        return Ok(0);
    }
    let mut command = parsed.positionals[0].clone();
    let mut rest = parsed.positionals[1..].to_vec();
    if command == "task" && !rest.is_empty() {
        command = rest.remove(0);
    }
    if command == "_worker" {
        return run_worker(&parsed.flags).await;
    }
    let data_root = flag_str(&parsed.flags, "data-root")
        .map(PathBuf::from)
        .unwrap_or_else(crate::buddy::service::default_data_root);
    let json_out = flag_bool(&parsed.flags, "json");
    if command == "install-cli" || command == "install" {
        let status = install_buddy_cli(&installer_options(&data_root, &io.cwd, &parsed.flags)?)
            .map_err(|error| error.to_string())?;
        if json_out {
            (io.stdout)(&format!("{}\n", pretty(&serde_json::to_value(&status).unwrap_or(json!({})))));
        } else {
            (io.stdout)(&format!("✓ Installed buddy CLI at {}\n", status.command_path.unwrap_or_default()));
            if status.shell_profile_updated == Some(true) {
                if let Some(profile) = status.shell_profile_path {
                    (io.stdout)(&format!("  Updated {profile}. Restart your terminal or run \"source {profile}\".\n"));
                }
            }
        }
        return Ok(0);
    }
    if command == "uninstall-cli" || command == "uninstall" {
        let status = uninstall_buddy_cli(&installer_options(&data_root, &io.cwd, &parsed.flags)?)
            .map_err(|error| error.to_string())?;
        if json_out {
            (io.stdout)(&format!("{}\n", pretty(&serde_json::to_value(&status).unwrap_or(json!({})))));
        } else {
            (io.stdout)("✓ Uninstalled buddy CLI from PATH.\n");
        }
        return Ok(0);
    }

    let backend = resolve_backend(
        &data_root,
        flag_bool(&parsed.flags, "local") || std::env::var("BUDDY_CLI_LOCAL").ok().as_deref() == Some("1"),
        parsed.flags.get("no-launch").and_then(|flag| match flag {
            Flag::Bool(value) => Some(*value),
            _ => None,
        }) != Some(true)
            && std::env::var("BUDDY_NO_AUTO_LAUNCH").ok().as_deref() != Some("1"),
    )
    .await?;

    match command.as_str() {
        "create" | "run" => {
            let is_run = command == "run";
            let should_wait = is_run || flag_bool(&parsed.flags, "wait");
            let no_start = !is_run && matches!(parsed.flags.get("start"), Some(Flag::Bool(false)));
            let prompt = resolve_prompt(&parsed.flags, &rest, io).await?;
            let context = resolve_context(&parsed.flags, io).await?;
            if prompt.trim().is_empty() && (is_run || !no_start) {
                return Err("Task prompt is required (pass positional text, --prompt, --file, or stdin)".into());
            }
            let task_id = match flag_str(&parsed.flags, "task-id") {
                Some(explicit) => {
                    let validation = validate_task_id(explicit);
                    if let Some(reason) = validation.reason {
                        return Err(format!("Invalid task ID \"{explicit}\": {reason:?}"));
                    }
                    validation.value
                }
                None => derive_task_id(&prompt),
            };
            let implementer = flag_str(&parsed.flags, "implementer").unwrap_or("claude").to_string();
            let solo = flag_bool(&parsed.flags, "solo");
            let reviewer = if solo {
                None
            } else {
                Some(flag_str(&parsed.flags, "reviewer")
                    .map(str::to_string)
                    .unwrap_or_else(|| if implementer == "codex" { "claude".into() } else { "codex".into() }))
            };
            if reviewer.as_deref() == Some(implementer.as_str()) {
                return Err(format!("Implementer and reviewer must be different actors (both are \"{implementer}\")"));
            }
            let mode_raw = flag_str(&parsed.flags, "mode").unwrap_or("immediate");
            let execution_mode = match mode_raw {
                "immediate" => ExecutionMode::Immediate,
                "queued" => ExecutionMode::Queued,
                other => return Err(format!("Invalid execution mode \"{other}\": expected \"immediate\" or \"queued\"")),
            };
            let repo = canonical_repo(flag_str(&parsed.flags, "repo").unwrap_or(""), &io.cwd);
            let global = backend.read_global_settings().await?;
            let settings = build_task_settings(&global, &implementer, reviewer.as_deref(), flag_str(&parsed.flags, "implementer-model"), flag_str(&parsed.flags, "reviewer-model"));
            let input = CreateTaskInput {
                task_id,
                repo_root: if repo.is_empty() { None } else { Some(repo) },
                task_text: Some(prompt.clone()),
                context_text: if context.is_empty() { None } else { Some(context) },
                settings: Some(settings),
                execution_mode: Some(execution_mode),
            };
            let auto_start = if should_wait && backend.mode() == "local" { false } else { !no_start };
            let created = backend.create_task(input, auto_start).await?;
            if !should_wait {
                if json_out {
                    let mut body = serde_json::to_value(&created).unwrap_or(json!({}));
                    if let Some(obj) = body.as_object_mut() {
                        obj.insert("mode".into(), json!(backend.mode()));
                        obj.insert("execution_mode".into(), json!(mode_raw));
                        obj.insert(
                            "started".into(),
                            json!(auto_start && (mode_raw == "queued" || !prompt.trim().is_empty())),
                        );
                    }
                    (io.stdout)(&format!("{}\n", pretty(&body)));
                } else {
                    (io.stdout)(&format!(
                        "✓ Created task {} (mode={}, workspace={})\n",
                        created.task,
                        backend.mode(),
                        created.workspace_key
                    ));
                }
                return Ok(0);
            }
            let (summary, code) = wait_for_completion(&backend, &created.task, &created.workspace_key, &parsed.flags, io).await?;
            emit_summary(io, json_out, &summary);
            Ok(code)
        }
        "status" | "progress" => {
            let target = rest.first().map(String::as_str).or_else(|| flag_str(&parsed.flags, "task-id")).ok_or("Usage: buddy status <task-id>")?;
            let reference = resolve_task(&backend, target, &parsed.flags, &io.cwd).await?;
            let detail = backend.get_task_detail(&reference.0, &reference.1).await?;
            let stats = backend.get_task_stats(&reference.0, &reference.1).await.ok().flatten();
            let summary = progress_summary(&detail, stats);
            if json_out {
                (io.stdout)(&format!("{}\n", pretty(&summary)));
            } else {
                (io.stdout)(&format_progress(&summary));
            }
            Ok(0)
        }
        "wait" => {
            let target = rest.first().map(String::as_str).or_else(|| flag_str(&parsed.flags, "task-id")).ok_or("Usage: buddy wait <task-id>")?;
            let reference = resolve_task(&backend, target, &parsed.flags, &io.cwd).await?;
            let (summary, code) = wait_for_completion(&backend, &reference.0, &reference.1, &parsed.flags, io).await?;
            emit_summary(io, json_out, &summary);
            Ok(code)
        }
        "result" => {
            let target = rest.first().map(String::as_str).or_else(|| flag_str(&parsed.flags, "task-id")).ok_or("Usage: buddy result <task-id>")?;
            let reference = resolve_task(&backend, target, &parsed.flags, &io.cwd).await?;
            let detail = backend.get_task_detail(&reference.0, &reference.1).await?;
            let stats = backend.get_task_stats(&reference.0, &reference.1).await.ok().flatten();
            let summary = result_summary(&detail, stats, flag_bool(&parsed.flags, "transcript"), false);
            if json_out {
                (io.stdout)(&format!("{}\n", pretty(&summary)));
            } else {
                (io.stdout)(&format_result(&summary));
            }
            Ok(0)
        }
        "list" | "ls" => {
            let mut tasks = backend.get_tasks().await?;
            if let Some(ws) = flag_str(&parsed.flags, "workspace") {
                tasks.retain(|task| task.workspace_key == ws);
            }
            if let Some(repo) = flag_str(&parsed.flags, "repo") {
                let canonical = canonical_repo(repo, &io.cwd);
                let expected = workspace_key_for_repo(&canonical);
                tasks.retain(|task| task.workspace_key == expected || task.repo_root == canonical);
            }
            if let Some(status) = flag_str(&parsed.flags, "status") {
                let status = status.to_ascii_uppercase();
                tasks.retain(|task| task.status.as_str().eq_ignore_ascii_case(&status));
            }
            if let Some(limit) = flag_str(&parsed.flags, "limit") {
                let limit: usize = limit.parse().map_err(|_| format!("Invalid numeric value for --limit: {limit}"))?;
                tasks.truncate(limit);
            }
            if json_out {
                (io.stdout)(&format!("{}\n", pretty(&serde_json::to_value(&tasks).unwrap_or(json!([])))));
            } else {
                (io.stdout)(&format_task_list(&tasks));
            }
            Ok(0)
        }
        "start" | "resume" => {
            let target = rest.first().cloned().or_else(|| flag_str(&parsed.flags, "task-id").map(str::to_string)).ok_or_else(|| format!("Usage: buddy {command} <task-id>"))?;
            let reference = resolve_task(&backend, &target, &parsed.flags, &io.cwd).await?;
            let input = StartTaskInput {
                actor: flag_str(&parsed.flags, "actor").map(str::to_string),
                message: flag_str(&parsed.flags, "message").map(str::to_string),
                workspace_key: Some(reference.1.clone()),
            };
            if flag_bool(&parsed.flags, "wait") {
                if backend.mode() == "local" && (input.actor.is_some() || input.message.is_some()) {
                    backend.start_task(&reference.0, input, false).await?;
                } else if backend.mode() != "local" && (input.actor.is_some() || input.message.is_some()) {
                    backend.start_task(&reference.0, input, true).await?;
                }
                let (summary, code) = wait_for_completion(&backend, &reference.0, &reference.1, &parsed.flags, io).await?;
                emit_summary(io, json_out, &summary);
                return Ok(code);
            }
            backend.start_task(&reference.0, input, true).await?;
            if json_out {
                (io.stdout)(&format!("{}\n", pretty(&json!({"task_id": reference.0, "workspace_key": reference.1, "started": true}))));
            } else {
                (io.stdout)(&format!("● Started task {}\n", reference.0));
            }
            Ok(0)
        }
        "send" => {
            let target = rest.first().cloned().or_else(|| flag_str(&parsed.flags, "task-id").map(str::to_string)).ok_or("Usage: buddy send <task-id> [message]")?;
            let reference = resolve_task(&backend, &target, &parsed.flags, &io.cwd).await?;
            let mut message = flag_str(&parsed.flags, "message")
                .map(str::to_string)
                .unwrap_or_else(|| rest.iter().skip(1).cloned().collect::<Vec<_>>().join(" "));
            if message == "-" || (message.trim().is_empty() && can_auto_read_stdin(io)) {
                message = read_stdin(io);
            }
            if message.trim().is_empty() {
                return Err("Message content is required".into());
            }
            let detail = backend.get_task_detail(&reference.0, &reference.1).await?;
            let running = detail.state.status.as_str().starts_with("RUNNING_") || detail.state.status == TaskStatus::Pinging;
            if flag_bool(&parsed.flags, "enqueue") || running {
                let item = backend.enqueue(&reference.0, &reference.1, &message).await?;
                if json_out {
                    (io.stdout)(&format!("{}\n", pretty(&json!({"task_id": reference.0, "workspace_key": reference.1, "action": "enqueued", "item": item}))));
                } else {
                    (io.stdout)(&format!("◌ Enqueued instruction for {}\n", reference.0));
                }
                return Ok(0);
            }
            let input = SendMessageInput {
                actor: flag_str(&parsed.flags, "actor").map(str::to_string),
                message: Some(message),
                workspace_key: Some(reference.1.clone()),
                ..Default::default()
            };
            if flag_bool(&parsed.flags, "wait") {
                backend.send_message(&reference.0, input, backend.mode() != "local").await?;
                let (summary, code) = wait_for_completion(&backend, &reference.0, &reference.1, &parsed.flags, io).await?;
                emit_summary(io, json_out, &summary);
                return Ok(code);
            }
            backend.send_message(&reference.0, input, true).await?;
            if json_out {
                (io.stdout)(&format!("{}\n", pretty(&json!({"task_id": reference.0, "workspace_key": reference.1, "action": "sent"}))));
            } else {
                (io.stdout)(&format!("● Sent message to {}\n", reference.0));
            }
            Ok(0)
        }
        "pause" | "interrupt" => {
            let target = rest.first().map(String::as_str).or_else(|| flag_str(&parsed.flags, "task-id")).ok_or_else(|| format!("Usage: buddy {command} <task-id>"))?;
            let reference = resolve_task(&backend, target, &parsed.flags, &io.cwd).await?;
            backend.interrupt(&reference.0, &reference.1).await?;
            if json_out {
                (io.stdout)(&format!("{}\n", pretty(&json!({"task_id": reference.0, "workspace_key": reference.1, "paused": true}))));
            } else {
                (io.stdout)(&format!("⏸ Paused task {}\n", reference.0));
            }
            Ok(0)
        }
        "cancel" => {
            let target = rest.first().map(String::as_str).or_else(|| flag_str(&parsed.flags, "task-id")).ok_or("Usage: buddy cancel <task-id>")?;
            let reference = resolve_task(&backend, target, &parsed.flags, &io.cwd).await?;
            backend.cancel(&reference.0, &reference.1).await?;
            if json_out {
                (io.stdout)(&format!("{}\n", pretty(&json!({"task_id": reference.0, "workspace_key": reference.1, "cancelled": true}))));
            } else {
                (io.stdout)(&format!("⊘ Cancelled task {}\n", reference.0));
            }
            Ok(0)
        }
        "delete" | "rm" => {
            let target = rest.first().map(String::as_str).or_else(|| flag_str(&parsed.flags, "task-id")).ok_or_else(|| format!("Usage: buddy {command} <task-id>"))?;
            let reference = resolve_task(&backend, target, &parsed.flags, &io.cwd).await?;
            backend.delete(&reference.0, &reference.1).await?;
            if json_out {
                (io.stdout)(&format!("{}\n", pretty(&json!({"task_id": reference.0, "workspace_key": reference.1, "deleted": true}))));
            } else {
                (io.stdout)(&format!("✓ Deleted task {}\n", reference.0));
            }
            Ok(0)
        }
        other => Err(format!("Unknown command: {other}. Run \"buddy --help\" for usage.")),
    }
}

struct ParsedArgs {
    positionals: Vec<String>,
    flags: HashMap<String, Flag>,
}

fn parse_args(argv: &[String]) -> Result<ParsedArgs, String> {
    let mut positionals = Vec::new();
    let mut flags = HashMap::new();
    let mut index = 0;
    while index < argv.len() {
        let token = &argv[index];
        if token == "--" {
            positionals.extend(argv[index + 1..].iter().cloned());
            break;
        }
        if let Some(body) = token.strip_prefix("--") {
            if let Some((key, value)) = body.split_once('=') {
                flags.insert(key.to_string(), Flag::Str(value.to_string()));
            } else if let Some(name) = body.strip_prefix("no-") {
                flags.insert(body.to_string(), Flag::Bool(true));
                flags.insert(name.to_string(), Flag::Bool(false));
            } else if VALUE_FLAGS.contains(&body) {
                let next = argv.get(index + 1).ok_or_else(|| format!("Missing value for --{body}"))?;
                flags.insert(body.to_string(), Flag::Str(next.clone()));
                index += 1;
            } else {
                flags.insert(body.to_string(), Flag::Bool(true));
            }
            index += 1;
            continue;
        }
        if let Some(short) = token.strip_prefix('-').filter(|s| !s.is_empty()) {
            if short.len() == 1 {
                let mapped = map_short(short)?;
                if VALUE_FLAGS.contains(&mapped) {
                    let next = argv.get(index + 1).ok_or_else(|| format!("Missing value for -{short}"))?;
                    flags.insert(mapped.to_string(), Flag::Str(next.clone()));
                    index += 1;
                } else {
                    flags.insert(mapped.to_string(), Flag::Bool(true));
                }
            } else if let Some(mapped) = map_short(&short[..1]).ok().filter(|name| VALUE_FLAGS.contains(name)) {
                flags.insert(mapped.to_string(), Flag::Str(short[1..].to_string()));
            } else {
                for ch in short.chars() {
                    let mapped = map_short(&ch.to_string())?;
                    if VALUE_FLAGS.contains(&mapped) {
                        return Err(format!("Unknown or non-boolean short flag: -{ch}"));
                    }
                    flags.insert(mapped.to_string(), Flag::Bool(true));
                }
            }
            index += 1;
            continue;
        }
        positionals.push(token.clone());
        index += 1;
    }
    Ok(ParsedArgs { positionals, flags })
}

fn map_short(short: &str) -> Result<&'static str, String> {
    match short {
        "t" => Ok("task-id"),
        "p" => Ok("prompt"),
        "f" => Ok("file"),
        "c" => Ok("context"),
        "r" => Ok("repo"),
        "w" => Ok("workspace"),
        "m" => Ok("message"),
        "n" => Ok("limit"),
        "q" => Ok("quiet"),
        "h" => Ok("help"),
        "v" => Ok("version"),
        other => Err(format!("Unknown flag: -{other}")),
    }
}

fn flag_bool(flags: &HashMap<String, Flag>, name: &str) -> bool {
    matches!(flags.get(name), Some(Flag::Bool(true)))
}

fn flag_str<'a>(flags: &'a HashMap<String, Flag>, name: &str) -> Option<&'a str> {
    match flags.get(name) {
        Some(Flag::Str(value)) => Some(value),
        _ => None,
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

fn derive_task_id(prompt: &str) -> String {
    let first = prompt.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    let mut sanitized = String::new();
    let mut prev_space = false;
    for ch in first.chars() {
        if ch == '/' || ('\u{0}'..='\u{1f}').contains(&ch) || ('\u{7f}'..='\u{9f}').contains(&ch) {
            sanitized.push('-');
            prev_space = false;
        } else if ch.is_whitespace() {
            if !prev_space {
                sanitized.push('-');
            }
            prev_space = true;
        } else {
            sanitized.push(ch);
            prev_space = false;
        }
    }
    let sanitized = sanitized.trim_matches(|ch| ch == '.' || ch == '-');
    let slug: String = sanitized.chars().take(44).collect();
    let slug = slug.trim_end_matches('-');
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let suffix = to_base36(now as u64);
    let candidate = if slug.is_empty() { format!("task_{now}") } else { format!("{slug}-{suffix}") };
    let validation = validate_task_id(&candidate);
    if validation.reason.is_none() { validation.value } else { format!("task_{now}") }
}

fn to_base36(mut value: u64) -> String {
    if value == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while value > 0 {
        out.push(digits[(value % 36) as usize] as char);
        value /= 36;
    }
    out.iter().rev().collect()
}

fn read_process_stdin() -> String {
    use std::io::Read;
    use std::sync::OnceLock;
    static CACHED: OnceLock<String> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let mut buf = String::new();
            let _ = std::io::stdin().read_to_string(&mut buf);
            buf
        })
        .clone()
}

fn stdin_is_tty() -> bool {
    #[cfg(unix)]
    unsafe {
        extern "C" {
            fn isatty(fd: i32) -> i32;
        }
        isatty(0) == 1
    }
    #[cfg(not(unix))]
    {
        false
    }
}

fn read_stdin(io: &CliIo) -> String {
    if let Some(text) = &io.stdin_text {
        return text.clone();
    }
    read_process_stdin()
}

fn can_auto_read_stdin(io: &CliIo) -> bool {
    if io.stdin_text.is_some() {
        return true;
    }
    if cfg!(test) {
        return false;
    }
    !stdin_is_tty()
}

fn canonical_repo(path: &str, cwd: &Path) -> String {
    if path.is_empty() {
        return String::new();
    }
    let absolute = if Path::new(path).is_absolute() {
        path.to_string()
    } else {
        cwd.join(path).to_string_lossy().to_string()
    };
    canonical_repo_root(&absolute).to_string_lossy().to_string()
}

async fn resolve_prompt(flags: &HashMap<String, Flag>, rest: &[String], io: &CliIo) -> Result<String, String> {
    if let Some(file) = flag_str(flags, "file") {
        if file == "-" {
            return Ok(read_stdin(io));
        }
        let path = if Path::new(file).is_absolute() { PathBuf::from(file) } else { io.cwd.join(file) };
        return tokio::fs::read_to_string(path).await.map_err(|error| error.to_string());
    }
    if let Some(prompt) = flag_str(flags, "prompt") {
        if prompt == "-" {
            return Ok(read_stdin(io));
        }
        return Ok(prompt.to_string());
    }
    if !rest.is_empty() {
        return Ok(rest.join(" "));
    }
    if can_auto_read_stdin(io) {
        return Ok(read_stdin(io));
    }
    Ok(String::new())
}

async fn resolve_context(flags: &HashMap<String, Flag>, io: &CliIo) -> Result<String, String> {
    if let Some(file) = flag_str(flags, "context-file") {
        let path = if Path::new(file).is_absolute() { PathBuf::from(file) } else { io.cwd.join(file) };
        return tokio::fs::read_to_string(path).await.map_err(|error| error.to_string());
    }
    Ok(flag_str(flags, "context").unwrap_or("").to_string())
}

fn build_task_settings(global: &GlobalSettings, implementer: &str, reviewer: Option<&str>, implementer_model: Option<&str>, reviewer_model: Option<&str>) -> HashMap<String, Value> {
    let mut launchers = Map::new();
    let actor_models = std::iter::once((implementer, implementer_model))
        .chain(reviewer.map(|actor| (actor, reviewer_model)));
    for (actor, model) in actor_models {
        let base = global.launchers.as_ref().and_then(|map| map.get(actor)).cloned().unwrap_or(Launcher {
            protocol: None,
            command: actor.to_string(),
            args: None,
            env: HashMap::new(),
            timeout_seconds: 600,
            model: None,
        });
        let mut value = serde_json::to_value(&base).unwrap_or(json!({}));
        if let Some(model) = model.map(str::trim).filter(|model| !model.is_empty()) {
            if let Some(obj) = value.as_object_mut() {
                obj.insert("model".into(), json!(model));
            }
        }
        launchers.insert(actor.to_string(), value);
    }
    let role_mode = if implementer == "codex" || implementer == "wecode_codex" { "codex_implements" } else { "claude_implements" };
    let value = json!({
        "protocol_version": global.protocol_version.clone().unwrap_or_else(|| "1".into()),
        "flow_policy": if reviewer.is_some() { "claude_then_codex" } else { "solo" },
        "role_mode": role_mode,
        "implementer_actor": implementer,
        "reviewer_actor": reviewer,
        "max_consecutive_failures": global.max_consecutive_failures.unwrap_or(10),
        "launchers": launchers,
    });
    serde_json::from_value(value).unwrap_or_default()
}

fn installer_options(data_root: &Path, cwd: &Path, flags: &HashMap<String, Flag>) -> Result<CliInstallerOptions, String> {
    let bin_dir = flag_str(flags, "bin-dir").map(|dir| {
        if Path::new(dir).is_absolute() { PathBuf::from(dir) } else { cwd.join(dir) }
    });
    let app_exec = std::env::current_exe().ok().filter(|path| path.to_string_lossy().contains(".app/Contents/MacOS/"));
    Ok(CliInstallerOptions {
        data_root: data_root.to_path_buf(),
        app_exec_path: app_exec.or_else(|| std::env::current_exe().ok()),
        home_dir: dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")),
        path_env: std::env::var("PATH").unwrap_or_default(),
        target_bin_dirs: bin_dir.into_iter().collect(),
        update_shell_profile: flag_str(flags, "bin-dir").is_none(),
    })
}

fn worker_lock_path(data_root: &Path, workspace: &str, task_id: &str) -> PathBuf {
    data_root
        .join("runtime")
        .join("tasks")
        .join(format!("{workspace}__{task_id}.worker.json"))
}

fn run_lock_path(data_root: &Path, workspace: &str, task_id: &str) -> PathBuf {
    data_root
        .join("runtime")
        .join("tasks")
        .join(format!("{workspace}__{task_id}.lock"))
}

fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    unsafe {
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        if kill(pid as i32, 0) == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(1)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

fn lock_file_is_live(path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    value
        .get("pid")
        .and_then(Value::as_u64)
        .map(|pid| pid_alive(pid as u32))
        .unwrap_or(false)
}

fn task_active_on_disk(data_root: &Path, workspace: &str, task_id: &str) -> bool {
    lock_file_is_live(&worker_lock_path(data_root, workspace, task_id))
        || lock_file_is_live(&run_lock_path(data_root, workspace, task_id))
}

fn write_worker_lock(data_root: &Path, workspace: &str, task_id: &str, pid: u32) -> Result<(), String> {
    let path = worker_lock_path(data_root, workspace, task_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let body = json!({
        "pid": pid,
        "workspace_key": workspace,
        "task_id": task_id,
        "started_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    });
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, body.to_string()).map_err(|error| error.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|error| error.to_string())?;
    Ok(())
}

fn worker_args(data_root: &Path, extra: &[String]) -> Vec<String> {
    let mut args = vec![
        "_worker".to_string(),
        "--data-root".to_string(),
        data_root.to_string_lossy().to_string(),
    ];
    args.extend(extra.iter().cloned());
    args
}

/// Spawn a detached `_worker` process. An in-process thread dies when this CLI
/// exits, so background create/start/send must outlive the parent.
fn spawn_detached_worker(data_root: &Path, args: &[String], task: Option<(&str, &str)>) -> Result<(), String> {
    if let Some((workspace, task_id)) = task {
        if task_active_on_disk(data_root, workspace, task_id) {
            return Ok(());
        }
    }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("__cli");
    cmd.args(args);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.env("BUDDY_DATA_ROOT", data_root);
    cmd.env("BUDDY_NO_AUTO_LAUNCH", "1");
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            extern "C" {
                fn setsid() -> i32;
            }
            if setsid() < 0 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let child = cmd
        .spawn()
        .map_err(|error| format!("failed to spawn buddy worker: {error}"))?;
    if let Some((workspace, task_id)) = task {
        write_worker_lock(data_root, workspace, task_id, child.id())?;
    }
    Ok(())
}

/// Actor runs build a very large async state machine. Awaiting that future
/// from the CLI command future overflows the default thread stack in debug
/// builds, so the run itself happens on a dedicated thread.
fn drive_service<T, F, W>(work: W) -> tokio::sync::oneshot::Receiver<T>
where
    T: Send + 'static,
    F: std::future::Future<Output = T> + Send + 'static,
    W: FnOnce() -> F + Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("buddy-cli-run".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let output = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime.block_on(work()),
                Err(error) => panic!("buddy CLI runtime: {error}"),
            };
            let _ = tx.send(output);
        });
    if spawned.is_err() {
        drop(rx);
        let (tx, rx) = tokio::sync::oneshot::channel();
        drop(tx);
        return rx;
    }
    rx
}

enum Backend {
    App {
        #[allow(dead_code)]
        data_root: PathBuf,
        socket: PathBuf,
    },
    Local { service: Arc<BuddyCoreService> },
}

impl Backend {
    fn mode(&self) -> &'static str {
        match self {
            Backend::App { .. } => "app",
            Backend::Local { .. } => "local",
        }
    }

    fn data_root(&self) -> PathBuf {
        match self {
            Backend::App { data_root, .. } => data_root.clone(),
            Backend::Local { service } => service.get_store().data_root.clone(),
        }
    }

    async fn read_global_settings(&self) -> Result<GlobalSettings, String> {
        match self {
            Backend::App { socket, .. } => {
                let value = rpc_call(socket, "readGlobalSettings", json!({}), Duration::from_secs(15)).await?;
                serde_json::from_value(value).map_err(|error| error.to_string())
            }
            Backend::Local { service } => service.read_global_settings().await.map_err(|error| error.to_string()),
        }
    }

    async fn get_tasks(&self) -> Result<Vec<Task>, String> {
        match self {
            Backend::App { socket, .. } => serde_json::from_value(rpc_call(socket, "getTasks", json!({}), Duration::from_secs(15)).await?).map_err(|e| e.to_string()),
            Backend::Local { service } => Ok(service.get_tasks().await),
        }
    }

    async fn get_task_detail(&self, task_id: &str, workspace: &str) -> Result<TaskDetail, String> {
        match self {
            Backend::App { socket, .. } => {
                let value = rpc_call(socket, "getTaskDetail", json!({"taskId": task_id, "workspaceKey": workspace}), Duration::from_secs(15)).await?;
                serde_json::from_value(value).map_err(|e| e.to_string())
            }
            Backend::Local { service } => service.get_task_detail(task_id, Some(workspace)).await.map_err(|e| e.to_string()),
        }
    }

    async fn get_task_stats(&self, task_id: &str, workspace: &str) -> Result<Option<crate::buddy::types::TaskStats>, String> {
        match self {
            Backend::App { socket, .. } => {
                let value = rpc_call(socket, "getTaskStats", json!({"taskId": task_id, "workspaceKey": workspace}), Duration::from_secs(15)).await?;
                serde_json::from_value(value).map_err(|e| e.to_string())
            }
            Backend::Local { service } => service.get_task_stats(task_id, Some(workspace)).await.map_err(|e| e.to_string()),
        }
    }

    async fn create_task(&self, input: CreateTaskInput, auto_start: bool) -> Result<crate::buddy::types::CreateTaskResult, String> {
        match self {
            Backend::App { socket, .. } => {
                let value = rpc_call(
                    socket,
                    "createTask",
                    json!({"input": input, "autoStart": auto_start}),
                    Duration::from_secs(30),
                )
                .await?;
                serde_json::from_value(value).map_err(|e| e.to_string())
            }
            Backend::Local { service } => {
                let created = service.create_task(input.clone()).await.map_err(|e| e.to_string())?;
                if auto_start {
                    let data_root = service.get_store().data_root.clone();
                    let mode = input.execution_mode.unwrap_or(ExecutionMode::Immediate);
                    if mode == ExecutionMode::Queued {
                        let args = worker_args(
                            &data_root,
                            &[
                                "--reconcile".to_string(),
                                created.workspace_key.clone(),
                            ],
                        );
                        spawn_detached_worker(&data_root, &args, None)?;
                    } else if input.task_text.as_deref().unwrap_or("").trim().len() > 0 {
                        let args = worker_args(
                            &data_root,
                            &[
                                "--task-id".to_string(),
                                created.task.clone(),
                                "--workspace".to_string(),
                                created.workspace_key.clone(),
                            ],
                        );
                        spawn_detached_worker(
                            &data_root,
                            &args,
                            Some((created.workspace_key.as_str(), created.task.as_str())),
                        )?;
                    }
                }
                Ok(created)
            }
        }
    }

    async fn start_task(&self, task_id: &str, input: StartTaskInput, background: bool) -> Result<(), String> {
        match self {
            Backend::App { socket, .. } => {
                let timeout = if background { Duration::from_secs(15) } else { Duration::from_secs(24 * 60 * 60) };
                rpc_call(socket, "startTask", json!({"taskId": task_id, "input": input, "background": background}), timeout).await?;
                Ok(())
            }
            Backend::Local { service } => {
                let data_root = service.get_store().data_root.clone();
                if background {
                    let workspace = input
                        .workspace_key
                        .clone()
                        .ok_or_else(|| "workspace_key is required".to_string())?;
                    let mut extra = vec![
                        "--task-id".to_string(),
                        task_id.to_string(),
                        "--workspace".to_string(),
                        workspace.clone(),
                    ];
                    if let Some(actor) = input.actor.as_ref() {
                        extra.push("--actor".to_string());
                        extra.push(actor.clone());
                    }
                    if let Some(message) = input.message.as_ref() {
                        extra.push("--message".to_string());
                        extra.push(message.clone());
                    }
                    let args = worker_args(&data_root, &extra);
                    spawn_detached_worker(&data_root, &args, Some((workspace.as_str(), task_id)))?;
                    return Ok(());
                }
                let service = Arc::clone(service);
                let task_id = task_id.to_string();
                drive_service(move || async move {
                    service.start_task(&task_id, input).await.map_err(|error| error.to_string())
                })
                .await
                .map_err(|_| "CLI run thread ended unexpectedly".to_string())?
            }
        }
    }

    async fn send_message(&self, task_id: &str, input: SendMessageInput, background: bool) -> Result<(), String> {
        match self {
            Backend::App { socket, .. } => {
                let timeout = if background { Duration::from_secs(15) } else { Duration::from_secs(24 * 60 * 60) };
                rpc_call(socket, "sendMessage", json!({"taskId": task_id, "input": input, "background": background}), timeout).await?;
                Ok(())
            }
            Backend::Local { service } => {
                let data_root = service.get_store().data_root.clone();
                if background {
                    let workspace = input
                        .workspace_key
                        .clone()
                        .ok_or_else(|| "workspace_key is required".to_string())?;
                    let mut extra = vec![
                        "--task-id".to_string(),
                        task_id.to_string(),
                        "--workspace".to_string(),
                        workspace.clone(),
                        "--send".to_string(),
                        "--message".to_string(),
                        input.message.clone().unwrap_or_default(),
                    ];
                    if let Some(actor) = input.actor.as_ref() {
                        extra.push("--actor".to_string());
                        extra.push(actor.clone());
                    }
                    let args = worker_args(&data_root, &extra);
                    spawn_detached_worker(&data_root, &args, Some((workspace.as_str(), task_id)))?;
                    return Ok(());
                }
                let service = Arc::clone(service);
                let task_id = task_id.to_string();
                drive_service(move || async move {
                    service.send_message(&task_id, input).await.map_err(|error| error.to_string())
                })
                .await
                .map_err(|_| "CLI run thread ended unexpectedly".to_string())?
            }
        }
    }

    async fn enqueue(&self, task_id: &str, workspace: &str, content: &str) -> Result<Value, String> {
        match self {
            Backend::App { socket, .. } => rpc_call(socket, "enqueueInstruction", json!({"taskId": task_id, "workspaceKey": workspace, "content": content}), Duration::from_secs(15)).await,
            Backend::Local { service } => service
                .enqueue_instruction(task_id, workspace, content, None)
                .await
                .map_err(|e| e.to_string())
                .and_then(|item| serde_json::to_value(item).map_err(|e| e.to_string())),
        }
    }

    async fn skip_countdown(&self, task_id: &str, workspace: &str) -> Result<(), String> {
        let input = CountdownInput { next_actor: None, workspace_key: Some(workspace.to_string()) };
        match self {
            Backend::App { socket, .. } => {
                rpc_call(socket, "skipCountdown", json!({"taskId": task_id, "input": input, "background": true}), Duration::from_secs(15)).await?;
                Ok(())
            }
            Backend::Local { service } => {
                let service = Arc::clone(service);
                let task_id = task_id.to_string();
                drive_service(move || async move {
                    service.skip_countdown(&task_id, input).await.map_err(|error| error.to_string())
                })
                .await
                .map_err(|_| "CLI run thread ended unexpectedly".to_string())?
            }
        }
    }

    async fn interrupt(&self, task_id: &str, workspace: &str) -> Result<(), String> {
        match self {
            Backend::App { socket, .. } => {
                rpc_call(socket, "interrupt", json!({"taskId": task_id, "workspaceKey": workspace}), Duration::from_secs(15)).await?;
                Ok(())
            }
            Backend::Local { service } => service.interrupt(task_id, Some(workspace)).await.map_err(|e| e.to_string()),
        }
    }

    async fn cancel(&self, task_id: &str, workspace: &str) -> Result<(), String> {
        match self {
            Backend::App { socket, .. } => {
                rpc_call(socket, "cancelTask", json!({"taskId": task_id, "workspaceKey": workspace}), Duration::from_secs(15)).await?;
                Ok(())
            }
            Backend::Local { service } => service.cancel_task(task_id, Some(workspace)).await.map_err(|e| e.to_string()),
        }
    }

    async fn delete(&self, task_id: &str, workspace: &str) -> Result<(), String> {
        match self {
            Backend::App { socket, .. } => {
                rpc_call(socket, "deleteTask", json!({"taskId": task_id, "workspaceKey": workspace}), Duration::from_secs(15)).await?;
                Ok(())
            }
            Backend::Local { service } => service.delete_task(task_id, Some(workspace)).await.map_err(|e| e.to_string()),
        }
    }
}

async fn resolve_backend(data_root: &Path, local: bool, auto_launch: bool) -> Result<Backend, String> {
    if local {
        return Ok(Backend::Local {
            service: Arc::new(BuddyCoreService::new(BuddyCoreServiceOptions::with_data_root(data_root))),
        });
    }
    let socket = resolve_socket_path(data_root).await;
    if socket.exists() {
        if rpc_call(&socket, "ping", json!({}), Duration::from_millis(500)).await.is_ok() {
            return Ok(Backend::App { data_root: data_root.to_path_buf(), socket });
        }
    }
    if auto_launch && cfg!(target_os = "macos") {
        if let Some(app) = find_app_bundle() {
            let _ = std::process::Command::new("open").args(["-g", "-a"]).arg(&app).spawn();
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while std::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let socket = resolve_socket_path(data_root).await;
                if socket.exists() && rpc_call(&socket, "ping", json!({}), Duration::from_millis(500)).await.is_ok() {
                    return Ok(Backend::App { data_root: data_root.to_path_buf(), socket });
                }
            }
        }
    }
    Ok(Backend::Local {
        service: Arc::new(BuddyCoreService::new(BuddyCoreServiceOptions::with_data_root(data_root))),
    })
}

fn find_app_bundle() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(path) = std::env::var("BUDDY_APP_PATH") {
        if !path.is_empty() {
            candidates.push(PathBuf::from(path));
        }
    }
    candidates.push(PathBuf::from("/Applications/Buddy.app"));
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join("Applications").join("Buddy.app"));
    }
    candidates.into_iter().find(|path| path.is_dir())
}

async fn resolve_task(backend: &Backend, task_id: &str, flags: &HashMap<String, Flag>, cwd: &Path) -> Result<(String, String), String> {
    if task_id.trim().is_empty() {
        return Err("task_id is required".into());
    }
    if let Some(workspace) = flag_str(flags, "workspace") {
        backend.get_task_detail(task_id, workspace).await?;
        return Ok((task_id.to_string(), workspace.to_string()));
    }
    let tasks = backend.get_tasks().await?;
    let mut matches: Vec<&Task> = tasks.iter().filter(|task| task.task_id == task_id).collect();
    if let Some(repo) = flag_str(flags, "repo") {
        let canonical = canonical_repo(repo, cwd);
        let expected = workspace_key_for_repo(&canonical);
        matches.retain(|task| task.workspace_key == expected || task.repo_root == canonical);
    }
    if matches.is_empty() {
        return Err(format!("Task not found: {task_id}"));
    }
    if matches.len() == 1 {
        return Ok((matches[0].task_id.clone(), matches[0].workspace_key.clone()));
    }
    let cwd_repo = canonical_repo_root(&cwd.to_string_lossy()).to_string_lossy().to_string();
    let cwd_ws = workspace_key_for_repo(&cwd_repo);
    let cwd_matches: Vec<&&Task> = matches.iter().filter(|task| task.workspace_key == cwd_ws || task.repo_root == cwd_repo).collect();
    if cwd_matches.len() == 1 {
        return Ok((cwd_matches[0].task_id.clone(), cwd_matches[0].workspace_key.clone()));
    }
    let list = matches
        .iter()
        .map(|task| format!("  - workspace={} repo={}", task.workspace_key, if task.repo_root.is_empty() { "(none)" } else { &task.repo_root }))
        .collect::<Vec<_>>()
        .join("\n");
    Err(format!("Multiple tasks found with ID \"{task_id}\". Specify --workspace or --repo:\n{list}"))
}

fn terminal(status: TaskStatus) -> bool {
    matches!(status, TaskStatus::Done | TaskStatus::Failed | TaskStatus::Paused | TaskStatus::Cancelled)
}

async fn wait_for_completion(backend: &Backend, task_id: &str, workspace: &str, flags: &HashMap<String, Flag>, io: &CliIo) -> Result<(Value, i32), String> {
    let poll_ms = flag_str(flags, "poll-interval").and_then(|raw| raw.parse::<u64>().ok()).unwrap_or(500);
    let timeout_secs = flag_str(flags, "timeout").and_then(|raw| raw.parse::<u64>().ok());
    let deadline = timeout_secs.map(|secs| std::time::Instant::now() + Duration::from_secs(secs));
    let include_transcript = flag_bool(flags, "transcript");
    let quiet = flag_bool(flags, "quiet") || flag_bool(flags, "json");
    let mut started = false;
    let mut skipped_round: Option<u32> = None;
    let mut last_status = String::new();
    let mut last_round = u32::MAX;
    loop {
        let mut detail = backend.get_task_detail(task_id, workspace).await?;
        if !quiet {
            let status = detail.state.status.as_str();
            if status != last_status || detail.state.round != last_round {
                last_status = status.to_string();
                last_round = detail.state.round;
                (io.stderr)(&format!("[buddy] {status}  {task_id}  round={}  next={}\n", detail.state.round, actor_display_name(&detail.state.next_actor)));
            }
        }
        if !terminal(detail.state.status) {
            if detail.state.status == TaskStatus::Countdown && skipped_round != Some(detail.state.round) {
                skipped_round = Some(detail.state.round);
                backend.skip_countdown(task_id, workspace).await?;
            } else if backend.mode() == "local"
                && detail.state.status == TaskStatus::Ready
                && !started
                && !task_active_on_disk(&backend.data_root(), workspace, task_id)
            {
                started = true;
                backend
                    .start_task(
                        task_id,
                        StartTaskInput { workspace_key: Some(workspace.to_string()), ..Default::default() },
                        false,
                    )
                    .await?;
                detail = backend.get_task_detail(task_id, workspace).await?;
            }
        }
        if terminal(detail.state.status) {
            let stats = backend.get_task_stats(task_id, workspace).await.ok().flatten();
            let summary = result_summary(&detail, stats, include_transcript, false);
            let code = if detail.state.status == TaskStatus::Done { 0 } else { 1 };
            return Ok((summary, code));
        }
        if let Some(deadline) = deadline {
            if std::time::Instant::now() >= deadline {
                let stats = backend.get_task_stats(task_id, workspace).await.ok().flatten();
                return Ok((result_summary(&detail, stats, include_transcript, true), 1));
            }
        }
        tokio::time::sleep(Duration::from_millis(poll_ms)).await;
    }
}

fn progress_summary(detail: &TaskDetail, stats: Option<crate::buddy::types::TaskStats>) -> Value {
    let settings = serde_json::to_value(&detail.settings).unwrap_or(json!({}));
    let latest = detail.transcript.iter().rev().find(|entry| entry.role != "system" && entry.role != "human");
    let latest_reply = latest.map(|entry| {
        let meta = entry.meta.clone().unwrap_or_default();
        json!({
            "role": entry.role,
            "round": meta.get("round").cloned().or_else(|| entry.round.map(|round| json!(round))),
            "ts": entry.ts,
            "buddy_type": meta.get("buddy_type").cloned(),
            "content": entry.content,
        })
    });
    json!({
        "task_id": detail.task_id,
        "workspace_key": detail.workspace_key,
        "repo_root": detail.state.repo_root.clone().unwrap_or_default(),
        "status": detail.state.status.as_str(),
        "round": detail.state.round,
        "next_actor": detail.state.next_actor,
        "implementer_actor": implementer_actor(&settings),
        "reviewer_actor": if is_solo_task(&settings) { Value::Null } else { Value::String(reviewer_actor(&settings)) },
        "execution_mode": detail.state.execution_mode.map(|mode| match mode { ExecutionMode::Queued => "queued", ExecutionMode::Immediate => "immediate" }).unwrap_or("immediate"),
        "active_run": detail.state.active_run,
        "pending_break": detail.state.pending_break,
        "latest_failure": detail.latest_failure.clone().or(detail.state.latest_failure.clone()).or(detail.state.last_error.clone()),
        "health_check": detail.state.health_check,
        "instruction_queue_length": detail.state.instruction_queue.as_ref().map(|q| q.len()).unwrap_or(0),
        "updated_at": detail.state.updated_at,
        "latest_reply": latest_reply,
        "stats": stats,
    })
}

fn result_summary(detail: &TaskDetail, stats: Option<crate::buddy::types::TaskStats>, include_transcript: bool, timed_out: bool) -> Value {
    let settings = serde_json::to_value(&detail.settings).unwrap_or(json!({}));
    let implementer = implementer_actor(&settings);
    let reviewer = if is_solo_task(&settings) {
        None
    } else {
        Some(reviewer_actor(&settings))
    };
    let done_reason = detail.events.iter().rev().find(|event| event.event_type == "task.done").and_then(|event| event.payload.get("reason")).and_then(Value::as_str).map(str::to_string);
    let mut outputs = Map::new();
    for entry in &detail.transcript {
        if entry.role == "human" || entry.role == "system" {
            continue;
        }
        let meta = entry.meta.clone().unwrap_or_default();
        outputs.insert(entry.role.clone(), json!({
            "actor": entry.role,
            "round": meta.get("round").cloned().or_else(|| entry.round.map(|round| json!(round))),
            "ts": entry.ts,
            "buddy_type": meta.get("buddy_type"),
            "content": entry.content,
        }));
    }
    let impl_text = outputs.get(&implementer).and_then(|v| v.get("content")).and_then(Value::as_str).unwrap_or("");
    let rev_text = reviewer.as_ref().and_then(|actor| outputs.get(actor)).and_then(|v| v.get("content")).and_then(Value::as_str).unwrap_or("");
    let final_output = if !impl_text.is_empty() && !rev_text.is_empty() {
        format!("[{}]\n{impl_text}\n\n[{}]\n{rev_text}", actor_display_name(&implementer), actor_display_name(reviewer.as_deref().unwrap_or("")))
    } else if !impl_text.is_empty() {
        impl_text.to_string()
    } else if !rev_text.is_empty() {
        rev_text.to_string()
    } else {
        detail.transcript.iter().rev().find(|e| e.role != "human" && e.role != "system").map(|e| e.content.clone()).unwrap_or_default()
    };
    let mut summary = json!({
        "task_id": detail.task_id,
        "workspace_key": detail.workspace_key,
        "repo_root": detail.state.repo_root.clone().unwrap_or_default(),
        "status": detail.state.status.as_str(),
        "completed": detail.state.status == TaskStatus::Done,
        "done_reason": done_reason,
        "round": detail.state.round,
        "implementer_actor": implementer,
        "reviewer_actor": reviewer,
        "pending_break": detail.state.pending_break,
        "latest_failure": detail.latest_failure.clone().or(detail.state.latest_failure.clone()),
        "actor_outputs": outputs,
        "final_output": final_output,
        "stats": stats,
        "updated_at": detail.state.updated_at,
    });
    if timed_out {
        summary["timed_out"] = json!(true);
    }
    if include_transcript {
        summary["transcript"] = serde_json::to_value(&detail.transcript).unwrap_or(json!([]));
    }
    summary
}

fn format_progress(summary: &Value) -> String {
    let task_id = summary.get("task_id").and_then(Value::as_str).unwrap_or("");
    let round = summary.get("round").and_then(Value::as_u64).unwrap_or(0);
    let reply = summary.get("latest_reply").and_then(|v| v.get("content")).and_then(Value::as_str).unwrap_or("");
    format!("Task: {task_id}\nRound: {round}\n{reply}\n")
}

fn format_result(summary: &Value) -> String {
    let task_id = summary.get("task_id").and_then(Value::as_str).unwrap_or("");
    let reason = summary.get("done_reason").and_then(Value::as_str).unwrap_or("");
    let mut text = format!("# Buddy Task Result: {task_id}\n\n- Done Reason: {reason}\n\n## Final Output\n\n{}\n", summary.get("final_output").and_then(Value::as_str).unwrap_or(""));
    if let Some(entries) = summary.get("transcript").and_then(Value::as_array) {
        text.push_str("\n## Transcript\n\n");
        for entry in entries {
            if let Some(content) = entry.get("content").and_then(Value::as_str) {
                text.push_str(content);
                text.push('\n');
            }
        }
    }
    text
}

fn format_task_list(tasks: &[Task]) -> String {
    if tasks.is_empty() {
        return "No tasks found.\n".into();
    }
    let home = dirs::home_dir().unwrap_or_default();
    let mut lines = vec!["STATUS  ROUND  TASK  PROJECT  UPDATED".to_string()];
    let mut queued = 0;
    let mut ready = 0;
    let mut done = 0;
    let mut running = 0;
    let mut paused = 0;
    let mut failed = 0;
    let mut cancelled = 0;
    for task in tasks {
        let status = match task.status {
            TaskStatus::Done => { done += 1; "✓ DONE" }
            TaskStatus::Paused | TaskStatus::Countdown => { paused += 1; "⏸ PAUSED" }
            TaskStatus::Failed => { failed += 1; "✗ FAILED" }
            TaskStatus::Pinging => { running += 1; "● PINGING" }
            TaskStatus::Queued => { queued += 1; "◌ QUEUED" }
            TaskStatus::Ready => { ready += 1; "◌ READY" }
            TaskStatus::Cancelled => { cancelled += 1; "⊘ CANCELLED" }
            other => { running += 1; Box::leak(format!("● {}", other.as_str().trim_start_matches("RUNNING_")).into_boxed_str()) }
        };
        let repo = if task.repo_root == home.to_string_lossy() {
            "~".to_string()
        } else if let Some(rest) = task.repo_root.strip_prefix(&format!("{}/", home.display())) {
            format!("~/{rest}")
        } else {
            task.repo_root.clone()
        };
        lines.push(format!(
            "{status}  {}  {}  {repo}  {}",
            task.round.unwrap_or(0),
            task.task_id,
            task.updated_at
        ));
    }
    let mut parts = Vec::new();
    for (label, count) in [("done", done), ("running", running), ("paused", paused), ("failed", failed), ("queued", queued), ("ready", ready), ("cancelled", cancelled)] {
        if count > 0 {
            parts.push(format!("{count} {label}"));
        }
    }
    let noun = if tasks.len() == 1 { "task" } else { "tasks" };
    let extra = if parts.is_empty() { String::new() } else { format!(" ({})", parts.join(", ")) };
    lines.push(String::new());
    lines.push(format!("Total: {} {noun}{extra}", tasks.len()));
    lines.push(String::new());
    lines.join("\n")
}

fn emit_summary(io: &CliIo, json_out: bool, summary: &Value) {
    if json_out {
        (io.stdout)(&format!("{}\n", pretty(summary)));
    } else {
        (io.stdout)(&format_result(summary));
    }
}

async fn run_worker(flags: &HashMap<String, Flag>) -> Result<i32, String> {
    let data_root = flag_str(flags, "data-root").map(PathBuf::from).unwrap_or_else(crate::buddy::service::default_data_root);
    let service = Arc::new(BuddyCoreService::new(BuddyCoreServiceOptions::with_data_root(&data_root)));
    if let Some(workspace) = flag_str(flags, "reconcile") {
        service.reconcile_workspace(workspace).await.map_err(|e| e.to_string())?;
        return Ok(0);
    }
    let task_id = flag_str(flags, "task-id").ok_or("_worker requires --task-id and --workspace (or --reconcile)")?;
    let workspace = flag_str(flags, "workspace").ok_or("_worker requires --task-id and --workspace (or --reconcile)")?;
    let lock = worker_lock_path(&data_root, workspace, task_id);
    let outcome = if flag_bool(flags, "send") {
        let task_id = task_id.to_string();
        let workspace = workspace.to_string();
        let actor = flag_str(flags, "actor").map(str::to_string);
        let message = flag_str(flags, "message").unwrap_or("").to_string();
        drive_service(move || async move {
            service
                .send_message(
                    &task_id,
                    SendMessageInput {
                        actor,
                        message: Some(message),
                        workspace_key: Some(workspace),
                        ..Default::default()
                    },
                )
                .await
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|_| "CLI run thread ended unexpectedly".to_string())
        .and_then(|result| result)
    } else if flag_bool(flags, "skip-countdown") {
        let task_id = task_id.to_string();
        let workspace = workspace.to_string();
        let actor = flag_str(flags, "actor").map(str::to_string);
        drive_service(move || async move {
            service
                .skip_countdown(
                    &task_id,
                    CountdownInput {
                        next_actor: actor,
                        workspace_key: Some(workspace),
                    },
                )
                .await
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|_| "CLI run thread ended unexpectedly".to_string())
        .and_then(|result| result)
    } else {
        let task_id = task_id.to_string();
        let workspace = workspace.to_string();
        let actor = flag_str(flags, "actor").map(str::to_string);
        let message = flag_str(flags, "message").map(str::to_string);
        drive_service(move || async move {
            service
                .start_task(
                    &task_id,
                    StartTaskInput {
                        actor,
                        message,
                        workspace_key: Some(workspace),
                    },
                )
                .await
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|_| "CLI run thread ended unexpectedly".to_string())
        .and_then(|result| result)
    };
    let _ = std::fs::remove_file(&lock);
    outcome.map(|_| 0)
}

pub fn capture_io(cwd: PathBuf) -> (CliIo, Arc<Mutex<String>>, Arc<Mutex<String>>) {
    let stdout = Arc::new(Mutex::new(String::new()));
    let stderr = Arc::new(Mutex::new(String::new()));
    let out = stdout.clone();
    let err = stderr.clone();
    let io = CliIo {
        stdout: Arc::new(move |text| out.lock().unwrap().push_str(text)),
        stderr: Arc::new(move |text| err.lock().unwrap().push_str(text)),
        cwd,
        stdin_text: None,
    };
    (io, stdout, stderr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buddy::cli_install::{get_cli_install_status, install_buddy_cli, uninstall_buddy_cli, CliInstallerOptions};
    use crate::buddy::cli_server::BuddyCliServer;
    use crate::buddy::events::BuddyEventBus;
    use crate::buddy::store::BuddyStore;
    use crate::buddy::types::Launcher;
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    async fn invoke(args: &[&str], cwd: &Path) -> (i32, String, String) {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        let (io, stdout, stderr) = capture_io(cwd.to_path_buf());
        let code = run_buddy_cli(&argv, io).await;
        let out = stdout.lock().unwrap().clone();
        let err = stderr.lock().unwrap().clone();
        (code, out, err)
    }

    fn write_script(path: &Path, body: &str) {
        std::fs::write(path, body).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[tokio::test]
    async fn creates_tasks_with_options_and_rejects_identical_actors() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo-a");
        let (code, stdout, _) = invoke(&[
            "create", "--data-root", root.path().to_str().unwrap(), "--local", "--task-id", "feat-cli",
            "--prompt", "Add CLI support", "--context", "Use TypeScript", "--repo", repo.to_str().unwrap(),
            "--implementer", "codex", "--reviewer", "claude", "--implementer-model", "gpt-5-codex",
            "--reviewer-model", "claude-sonnet", "--mode", "queued", "--no-start", "--json",
        ], root.path()).await;
        assert_eq!(code, 0, "{stdout}");
        let created: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(created["task"], "feat-cli");
        assert_eq!(created["mode"], "local");
        assert_eq!(created["execution_mode"], "queued");
        assert_eq!(created["started"], false);
        let store = BuddyStore::new(root.path());
        let detail = store.get_task_detail("feat-cli", created["workspace_key"].as_str().unwrap()).await.unwrap();
        assert_eq!(detail.task_text.trim(), "Add CLI support");
        assert_eq!(detail.context_text.trim(), "Use TypeScript");
        assert_eq!(detail.state.status, TaskStatus::Queued);
        assert_eq!(detail.settings.implementer_actor.as_deref(), Some("codex"));
        assert_eq!(detail.settings.reviewer_actor.as_deref(), Some("claude"));
        assert_eq!(detail.settings.launchers.get("codex").and_then(|l| l.model.as_deref()), Some("gpt-5-codex"));
        assert_eq!(detail.settings.launchers.get("claude").and_then(|l| l.model.as_deref()), Some("claude-sonnet"));

        let (code, stdout, _) = invoke(&[
            "create", "--data-root", root.path().to_str().unwrap(), "--local", "--no-start",
            "--repo", repo.to_str().unwrap(), "--json", "Fix login validation bug",
        ], root.path()).await;
        assert_eq!(code, 0, "{stdout}");
        let created2: Value = serde_json::from_str(&stdout).unwrap();
        assert!(created2["task"].as_str().unwrap().starts_with("Fix-login-validation-bug-"));

        let (code, stdout, _) = invoke(&[
            "create", "--data-root", root.path().to_str().unwrap(), "--local", "--no-start",
            "--implementer", "claude", "--reviewer", "claude", "--prompt", "Invalid actors", "--json",
        ], root.path()).await;
        assert_eq!(code, 1);
        assert!(serde_json::from_str::<Value>(&stdout).unwrap()["error"].as_str().unwrap().contains("different actors"));
    }

    #[tokio::test]
    async fn creates_solo_task_without_reviewer() {
        let root = tempfile::tempdir().unwrap();
        let (code, stdout, _) = invoke(&[
            "create", "--data-root", root.path().to_str().unwrap(), "--local", "--no-start",
            "--task-id", "solo-cli", "--prompt", "Work independently", "--implementer", "kimi",
            "--solo", "--json",
        ], root.path()).await;
        assert_eq!(code, 0, "{stdout}");
        let created: Value = serde_json::from_str(&stdout).unwrap();
        let store = BuddyStore::new(root.path());
        let detail = store
            .get_task_detail("solo-cli", created["workspace_key"].as_str().unwrap())
            .await
            .unwrap();
        assert_eq!(detail.settings.flow_policy, "solo");
        assert_eq!(detail.settings.implementer_actor.as_deref(), Some("kimi"));
        assert_eq!(detail.settings.reviewer_actor, None);
        assert_eq!(detail.state.next_actor, "kimi");

        let summary = result_summary(&detail, None, false, false);
        assert_eq!(summary["reviewer_actor"], Value::Null);
    }

    #[tokio::test]
    async fn status_and_list_filters() {
        let root = tempfile::tempdir().unwrap();
        let repo_a = root.path().join("repo-a");
        let repo_b = root.path().join("repo-b");
        let store = BuddyStore::new(root.path());
        let t1 = store.create_task(CreateTaskInput {
            task_id: "alpha".into(),
            repo_root: Some(repo_a.to_string_lossy().to_string()),
            task_text: Some("Alpha task".into()),
            context_text: None,
            settings: None,
            execution_mode: None,
        }).await.unwrap();
        store.create_task(CreateTaskInput {
            task_id: "beta".into(),
            repo_root: Some(repo_b.to_string_lossy().to_string()),
            task_text: Some("Beta task".into()),
            context_text: None,
            settings: None,
            execution_mode: Some(ExecutionMode::Queued),
        }).await.unwrap();
        let mut meta = Map::new();
        meta.insert("round".into(), json!(1));
        meta.insert("buddy_type".into(), json!("chat"));
        store.append_transcript("alpha", &t1.workspace_key, "claude", "Drafted alpha solution", meta).await.unwrap();
        store.update_task_state("alpha", &t1.workspace_key, |mut state| {
            state.round = 1;
            state.next_actor = "codex".into();
            state.pending_break = Some(crate::buddy::types::BreakMarker { actor: Some("claude".into()), round: Some(1) });
            state
        }).await.unwrap();

        let (code, stdout, _) = invoke(&["status", "alpha", "--data-root", root.path().to_str().unwrap(), "--local", "--json"], root.path()).await;
        assert_eq!(code, 0, "{stdout}");
        let status: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(status["status"], "READY");
        assert_eq!(status["round"], 1);
        assert_eq!(status["next_actor"], "codex");
        assert_eq!(status["latest_reply"]["content"], "Drafted alpha solution");
        assert_eq!(status["pending_break"]["actor"], "claude");

        let (code, text, _) = invoke(&["status", "alpha", "--data-root", root.path().to_str().unwrap(), "--local"], root.path()).await;
        assert_eq!(code, 0);
        assert!(text.contains("Task: alpha"));
        assert!(text.contains("Round: 1"));
        assert!(text.contains("Drafted alpha solution"));

        let (code, stdout, _) = invoke(&["list", "--data-root", root.path().to_str().unwrap(), "--local", "--repo", repo_a.to_str().unwrap(), "--json"], root.path()).await;
        assert_eq!(code, 0, "{stdout}");
        let listed: Vec<Value> = serde_json::from_str(&stdout).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["task_id"], "alpha");

        let (code, stdout, _) = invoke(&["list", "--data-root", root.path().to_str().unwrap(), "--local", "--status", "queued", "--json"], root.path()).await;
        assert_eq!(code, 0, "{stdout}");
        let queued: Vec<Value> = serde_json::from_str(&stdout).unwrap();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0]["task_id"], "beta");

        let home_repo = dirs::home_dir().unwrap().join("Code").join("sample-project");
        store.create_task(CreateTaskInput {
            task_id: "排查「任务派生」边界问题与修复测试".into(),
            repo_root: Some(home_repo.to_string_lossy().to_string()),
            task_text: Some("CJK alignment check".into()),
            context_text: None,
            settings: None,
            execution_mode: None,
        }).await.unwrap();
        let (code, text, _) = invoke(&["list", "--data-root", root.path().to_str().unwrap(), "--local"], root.path()).await;
        assert_eq!(code, 0, "{text}");
        assert!(text.contains("STATUS"));
        assert!(text.contains("ROUND"));
        assert!(text.contains("TASK"));
        assert!(text.contains("PROJECT"));
        assert!(text.contains("UPDATED"));
        assert!(text.contains("~/Code/sample-project"));
        assert!(text.contains("◌ READY"));
        assert!(text.contains("◌ QUEUED"));
        assert!(!text.contains("ws="));
        assert!(text.contains("Total: 3 tasks (1 queued, 2 ready)"));
    }

    #[tokio::test]
    async fn help_install_and_uninstall_do_not_clobber_foreign_binaries() {
        let (code, stdout, _) = invoke(&["--help"], Path::new("/tmp")).await;
        assert_eq!(code, 0);
        assert!(stdout.contains("支持的 Actor:"));
        assert!(stdout.contains("示例:"));
        assert!(stdout.contains("install-cli"));
        assert!(stdout.contains("wecode_claude"));

        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let home = root.path().join("home");
        let bin = root.path().join("bin");
        std::fs::create_dir_all(&home).unwrap();
        let installed = install_buddy_cli(&CliInstallerOptions {
            data_root: data.clone(),
            app_exec_path: std::env::current_exe().ok(),
            home_dir: home.clone(),
            path_env: "/usr/bin:/bin".into(),
            target_bin_dirs: vec![bin.clone()],
            update_shell_profile: true,
        }).unwrap();
        assert!(installed.installed);
        assert_eq!(installed.command_path.as_deref(), Some(bin.join("buddy").to_str().unwrap()));
        assert!(!installed.in_path);
        assert_eq!(installed.shell_profile_updated, Some(true));
        let profile = std::fs::read_to_string(installed.shell_profile_path.unwrap()).unwrap();
        assert!(profile.contains(&format!("export PATH=\"{}:$PATH\"", bin.display())));
        assert!(std::fs::symlink_metadata(bin.join("buddy")).unwrap().file_type().is_symlink());

        let status = get_cli_install_status(&CliInstallerOptions {
            data_root: data.clone(),
            app_exec_path: None,
            home_dir: home.clone(),
            path_env: format!("{}:/usr/bin:/bin", bin.display()),
            target_bin_dirs: vec![bin.clone()],
            update_shell_profile: false,
        });
        assert!(status.installed && status.in_path);

        uninstall_buddy_cli(&CliInstallerOptions {
            data_root: data.clone(),
            app_exec_path: None,
            home_dir: home.clone(),
            path_env: String::new(),
            target_bin_dirs: vec![bin.clone()],
            update_shell_profile: false,
        }).unwrap();
        assert!(!bin.join("buddy").exists());

        let foreign = root.path().join("foreign-bin");
        let fallback = root.path().join("fallback-bin");
        std::fs::create_dir_all(&foreign).unwrap();
        std::fs::write(foreign.join("buddy"), "#!/bin/sh\necho foreign\n").unwrap();
        let second = install_buddy_cli(&CliInstallerOptions {
            data_root: data.clone(),
            app_exec_path: None,
            home_dir: home.clone(),
            path_env: format!("{}:{}", foreign.display(), fallback.display()),
            target_bin_dirs: vec![foreign.clone(), fallback.clone()],
            update_shell_profile: false,
        }).unwrap();
        assert_eq!(second.command_path.as_deref(), Some(fallback.join("buddy").to_str().unwrap()));
        assert!(std::fs::read_to_string(foreign.join("buddy")).unwrap().contains("echo foreign"));

        let cli_bin = root.path().join("cli-bin");
        let (code, stdout, stderr) = invoke(&[
            "install-cli", "--data-root", data.to_str().unwrap(), "--bin-dir", cli_bin.to_str().unwrap(), "--json",
        ], root.path()).await;
        assert_eq!(code, 0, "{stdout} {stderr}");
        let body: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(body["installed"], true);
        assert!(cli_bin.join("buddy").exists());
        let (code, stdout, _) = invoke(&[
            "uninstall-cli", "--data-root", data.to_str().unwrap(), "--bin-dir", cli_bin.to_str().unwrap(), "--json",
        ], root.path()).await;
        assert_eq!(code, 0, "{stdout}");
        assert_eq!(serde_json::from_str::<Value>(&stdout).unwrap()["installed"], false);
        assert!(!cli_bin.join("buddy").exists());
        assert!(foreign.join("buddy").exists());
    }

    #[tokio::test]
    async fn local_run_and_ipc_control_round_trip() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let script = root.path().join("actor.sh");
        write_script(&script, r#"#!/bin/sh
actor="${BUDDY_ACTOR:-unknown}"
run="${BUDDY_RUN_ID:-}"
out="${BUDDY_OUTPUT_FILE:-}"
dir="${BUDDY_TASK_DIR:-/tmp}"
emit() { if [ -n "$out" ]; then printf '%s' "$1" > "$out"; fi; printf '%s\n' "$1"; }
case "$run" in ping_*) emit "{\"type\":\"chat\",\"content\":\"pong from $actor\"}"; exit 0 ;; esac
count="$dir/.turn-$actor"
turn=0
if [ -f "$count" ]; then turn=$(cat "$count"); fi
turn=$((turn + 1))
mkdir -p "$dir"
printf '%s' "$turn" > "$count"
if [ "$turn" -eq 1 ]; then
  if [ "$actor" = "claude" ]; then emit '{"type":"chat","content":"Round 1 implementation draft"}'; else emit '{"type":"chat","content":"Round 2 review: please add edge check"}'; fi
else
  if [ "$actor" = "claude" ]; then emit '{"type":"break","content":"Round 3 edge check added and verified"}'; else emit '{"type":"break","content":"Round 4 review approved (LGTM)"}'; fi
fi
"#);
        let service = Arc::new(BuddyCoreService::new(BuddyCoreServiceOptions::with_data_root(root.path())));
        let mut settings = service.read_global_settings().await.unwrap();
        let launcher = Launcher {
            protocol: None,
            command: format!("sh {}", script.display()),
            args: None,
            env: HashMap::new(),
            timeout_seconds: 15,
            model: None,
        };
        let mut launchers = settings.launchers.clone().unwrap_or_default();
        launchers.insert("claude".into(), launcher.clone());
        launchers.insert("codex".into(), launcher);
        settings.launchers = Some(launchers);
        settings.countdown_seconds = Some(1);
        service.update_global_settings(&settings).await.unwrap();

        let (code, stdout, stderr) = invoke(&[
            "run", "--data-root", root.path().to_str().unwrap(), "--local", "--task-id", "e2e-rotate",
            "--repo", repo.to_str().unwrap(), "--poll-interval", "25", "--json", "Implement and review feature",
        ], root.path()).await;
        assert_eq!(code, 0, "{stdout}\n{stderr}");
        let summary: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(summary["status"], "DONE");
        assert_eq!(summary["completed"], true);
        assert_eq!(summary["done_reason"], "dual_break_confirmed");
        assert_eq!(summary["round"], 4);
        assert_eq!(summary["actor_outputs"]["claude"]["content"], "Round 3 edge check added and verified");
        assert_eq!(summary["actor_outputs"]["codex"]["content"], "Round 4 review approved (LGTM)");

        let events = BuddyEventBus::new();
        let mut rx = events.subscribe();
        let ipc_service = Arc::new(BuddyCoreService::new(BuddyCoreServiceOptions {
            data_root: Some(root.path().to_path_buf()),
            events: Some(events.clone()),
            ..Default::default()
        }));
        ipc_service.update_global_settings(&settings).await.unwrap();
        let server = Arc::new(BuddyCliServer::new(ipc_service.clone(), Some(events)));
        server.start().await.unwrap();
        std::env::set_var("BUDDY_NO_AUTO_LAUNCH", "1");
        let (code, stdout, stderr) = invoke(&[
            "create", "--data-root", root.path().to_str().unwrap(), "--task-id", "ipc-task",
            "--repo", repo.to_str().unwrap(), "--prompt", "Execute via Buddy App IPC", "--json",
        ], root.path()).await;
        assert_eq!(code, 0, "{stdout}\n{stderr}");
        let created: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(created["mode"], "app");
        let mut saw_created = false;
        while let Ok(envelope) = rx.try_recv() {
            if envelope.task_id == "ipc-task" && envelope.event.event_type == "task.created" {
                saw_created = true;
            }
        }
        assert!(saw_created);
        server.close().await;
        assert!(!server.socket_path.exists());
        assert!(!server.discovery_path.exists());
    }

    async fn invoke_with_stdin(args: &[&str], cwd: &Path, stdin: &str) -> (i32, String, String) {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        let (mut io, stdout, stderr) = capture_io(cwd.to_path_buf());
        io.stdin_text = Some(stdin.to_string());
        let code = run_buddy_cli(&argv, io).await;
        let out = stdout.lock().unwrap().clone();
        let err = stderr.lock().unwrap().clone();
        (code, out, err)
    }

    #[tokio::test]
    async fn prompt_dash_and_send_dash_read_provided_stdin() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let (code, stdout, stderr) = invoke_with_stdin(
            &[
                "create",
                "--data-root",
                root.path().to_str().unwrap(),
                "--local",
                "--no-start",
                "--task-id",
                "from-stdin",
                "--repo",
                repo.to_str().unwrap(),
                "--prompt",
                "-",
                "--json",
            ],
            root.path(),
            "hello from pipe\n",
        )
        .await;
        assert_eq!(code, 0, "{stdout}\n{stderr}");
        let store = BuddyStore::new(root.path());
        let tasks = store.get_tasks().await;
        let task = tasks.iter().find(|task| task.task_id == "from-stdin").unwrap();
        let detail = store.get_task_detail("from-stdin", &task.workspace_key).await.unwrap();
        assert!(detail.task_text.contains("hello from pipe"));

        let (code, stdout, stderr) = invoke_with_stdin(
            &[
                "send",
                "from-stdin",
                "--data-root",
                root.path().to_str().unwrap(),
                "--local",
                "--workspace",
                &detail.workspace_key,
                "-",
                "--enqueue",
                "--json",
            ],
            root.path(),
            "follow-up from pipe\n",
        )
        .await;
        assert_eq!(code, 0, "{stdout}\n{stderr}");
        let queued: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(queued["action"], "enqueued");
        assert!(queued["item"]["content"].as_str().unwrap_or("").contains("follow-up from pipe"));
    }

    #[tokio::test]
    async fn install_skips_unwritable_candidates() {
        let root = tempfile::tempdir().unwrap();
        let blocked = root.path().join("blocked");
        std::fs::write(&blocked, "not-a-directory").unwrap();
        let denied = root.path().join("denied");
        std::fs::create_dir(&denied).unwrap();
        let mut perms = std::fs::metadata(&denied).unwrap().permissions();
        perms.set_mode(0o555);
        std::fs::set_permissions(&denied, perms).unwrap();
        let ok = root.path().join("okbin");
        let home = root.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let status = install_buddy_cli(&CliInstallerOptions {
            data_root: root.path().join("data"),
            app_exec_path: None,
            home_dir: home,
            path_env: String::new(),
            target_bin_dirs: vec![blocked, denied.clone(), ok.clone()],
            update_shell_profile: false,
        })
        .unwrap();
        assert_eq!(
            status.command_path.as_deref(),
            Some(ok.join("buddy").to_str().unwrap())
        );
        let mut perms = std::fs::metadata(&denied).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&denied, perms).unwrap();
    }
}
