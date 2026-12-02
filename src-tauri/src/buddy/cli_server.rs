//! Unix-socket IPC between the `buddy` CLI and a running desktop app.
//! Port of `cli-server.ts` plus the socket client in `cli-client.ts`.

use crate::buddy::events::BuddyEventBus;
use crate::buddy::service::BuddyCoreService;
use crate::buddy::types::{
    CountdownInput, CreateTaskInput, Event, ExecutionMode, SendMessageInput, StartTaskInput,
    TaskEventEnvelope,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::watch;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliServerDiscoveryInfo {
    pub pid: u32,
    pub socket_path: String,
    pub data_root: String,
    pub started_at: String,
}

pub fn socket_path_for_data_root(data_root: &Path) -> PathBuf {
    let digest = Sha256::digest(data_root.to_string_lossy().as_bytes());
    let hex: String = digest.iter().take(6).map(|byte| format!("{byte:02x}")).collect();
    std::env::temp_dir().join(format!("buddy-ipc-{hex}.sock"))
}

pub fn discovery_path_for_data_root(data_root: &Path) -> PathBuf {
    data_root.join("runtime").join("cli-server.json")
}

pub struct BuddyCliServer {
    pub socket_path: PathBuf,
    pub discovery_path: PathBuf,
    service: Arc<BuddyCoreService>,
    events: Option<BuddyEventBus>,
    shutdown: watch::Sender<bool>,
}

impl BuddyCliServer {
    pub fn new(service: Arc<BuddyCoreService>, events: Option<BuddyEventBus>) -> Self {
        let data_root = service.get_store().data_root.clone();
        let (shutdown, _) = watch::channel(false);
        BuddyCliServer {
            socket_path: socket_path_for_data_root(&data_root),
            discovery_path: discovery_path_for_data_root(&data_root),
            service,
            events,
            shutdown,
        }
    }

    pub async fn start(self: &Arc<Self>) -> Result<(), String> {
        if let Some(parent) = self.socket_path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| error.to_string())?;
        }
        if let Some(parent) = self.discovery_path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| error.to_string())?;
        }
        if self.socket_path.exists() {
            if socket_is_responsive(&self.socket_path).await {
                return Err(format!(
                    "Buddy CLI IPC socket already active at {}",
                    self.socket_path.display()
                ));
            }
            let _ = tokio::fs::remove_file(&self.socket_path).await;
        }
        let listener = UnixListener::bind(&self.socket_path).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.socket_path, std::fs::Permissions::from_mode(0o600));
        }
        let info = CliServerDiscoveryInfo {
            pid: std::process::id(),
            socket_path: self.socket_path.to_string_lossy().to_string(),
            data_root: self.service.get_store().data_root.to_string_lossy().to_string(),
            started_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        };
        atomic_write_json(&self.discovery_path, &info).await?;

        let server = Arc::clone(self);
        let mut shutdown = self.shutdown.subscribe();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown.changed() => break,
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, _)) => {
                                let server = Arc::clone(&server);
                                tokio::spawn(async move {
                                    let _ = handle_connection(server, stream).await;
                                });
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        });
        Ok(())
    }

    pub async fn close(&self) {
        let _ = self.shutdown.send(true);
        tokio::time::sleep(Duration::from_millis(20)).await;
        let _ = tokio::fs::remove_file(&self.socket_path).await;
        let _ = tokio::fs::remove_file(&self.discovery_path).await;
    }
}

/// Start the desktop app's CLI socket. Failures are logged by the caller.
pub fn spawn_app_server(service: Arc<BuddyCoreService>, events: Option<BuddyEventBus>) {
    tauri::async_runtime::spawn(async move {
        let server = Arc::new(BuddyCliServer::new(service, events));
        if let Err(error) = server.start().await {
            eprintln!("[buddy] CLI IPC server failed: {error}");
        }
    });
}

async fn socket_is_responsive(path: &Path) -> bool {
    match tokio::time::timeout(Duration::from_millis(300), UnixStream::connect(path)).await {
        Ok(Ok(stream)) => {
            drop(stream);
            true
        }
        _ => false,
    }
}

async fn atomic_write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    let tmp = path.with_extension("json.tmp");
    tokio::fs::write(&tmp, text).await.map_err(|error| error.to_string())?;
    tokio::fs::rename(&tmp, path).await.map_err(|error| error.to_string())?;
    Ok(())
}

async fn handle_connection(server: Arc<BuddyCliServer>, stream: UnixStream) {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let response = dispatch_line(&server, line).await;
        let payload = match serde_json::to_string(&response) {
            Ok(text) => text,
            Err(error) => format!(
                "{{\"id\":null,\"ok\":false,\"error\":{}}}",
                serde_json::to_string(&error.to_string()).unwrap_or_else(|_| "\"encode\"".into())
            ),
        };
        if writer.write_all(format!("{payload}\n").as_bytes()).await.is_err() {
            break;
        }
        let _ = writer.flush().await;
    }
}

#[derive(Serialize)]
struct RpcResponse {
    id: Option<String>,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn dispatch_line(server: &BuddyCliServer, line: &str) -> RpcResponse {
    let parsed: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => {
            return RpcResponse {
                id: None,
                ok: false,
                result: None,
                error: Some("Invalid JSON request".to_string()),
            };
        }
    };
    let id = parsed.get("id").and_then(Value::as_str).map(str::to_string);
    let method = parsed.get("method").and_then(Value::as_str);
    let Some(method) = method else {
        return RpcResponse {
            id,
            ok: false,
            result: None,
            error: Some("Invalid RPC request: missing method".to_string()),
        };
    };
    let params = parsed.get("params").cloned().unwrap_or_else(|| json!({}));
    match dispatch(server, method, &params).await {
        Ok(result) => RpcResponse {
            id,
            ok: true,
            result: Some(result),
            error: None,
        },
        Err(error) => RpcResponse {
            id,
            ok: false,
            result: None,
            error: Some(error),
        },
    }
}

fn require_str(params: &Value, field: &str) -> Result<String, String> {
    params
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("Missing or invalid string parameter: {field}"))
}

fn require_obj(params: &Value, field: &str) -> Result<Value, String> {
    match params.get(field) {
        Some(value) if value.is_object() => Ok(value.clone()),
        _ => Err(format!("Missing or invalid object parameter: {field}")),
    }
}

async fn dispatch(server: &BuddyCliServer, method: &str, params: &Value) -> Result<Value, String> {
    let service = &server.service;
    match method {
        "ping" => Ok(json!({
            "ok": true,
            "pid": std::process::id(),
            "dataRoot": service.get_store().data_root,
            "mode": "app"
        })),
        "getTasks" => Ok(serde_json::to_value(service.get_tasks().await).map_err(|e| e.to_string())?),
        "getTaskDetail" => {
            let detail = service
                .get_task_detail(&require_str(params, "taskId")?, Some(&require_str(params, "workspaceKey")?))
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(detail).map_err(|e| e.to_string())?)
        }
        "getTaskStats" => {
            let stats = service
                .get_task_stats(&require_str(params, "taskId")?, Some(&require_str(params, "workspaceKey")?))
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(stats).map_err(|e| e.to_string())?)
        }
        "getEvents" => {
            let since = params.get("since").and_then(Value::as_u64).unwrap_or(0);
            let events = service
                .get_events(&require_str(params, "taskId")?, since, Some(&require_str(params, "workspaceKey")?))
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(events).map_err(|e| e.to_string())?)
        }
        "readGlobalSettings" => {
            let settings = service.read_global_settings().await.map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(settings).map_err(|e| e.to_string())?)
        }
        "createTask" => {
            let input: CreateTaskInput = serde_json::from_value(require_obj(params, "input")?).map_err(|e| e.to_string())?;
            let auto_start = params.get("autoStart").and_then(Value::as_bool).unwrap_or(true);
            let mode = input.execution_mode.unwrap_or(ExecutionMode::Immediate);
            let prompt = input.task_text.clone().unwrap_or_default();
            let created = service.create_task(input.clone()).await.map_err(|e| e.to_string())?;
            if let Some(events) = &server.events {
                events.publish(TaskEventEnvelope {
                    workspace_key: created.workspace_key.clone(),
                    task_id: created.task.clone(),
                    event: Event {
                        seq: 1,
                        task_id: Some(created.task.clone()),
                        event_type: "task.created".to_string(),
                        actor: None,
                        ts: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        run_id: None,
                        payload: serde_json::Map::new(),
                    },
                });
            }
            if auto_start && mode == ExecutionMode::Immediate && !prompt.trim().is_empty() {
                let task_id = created.task.clone();
                let workspace = created.workspace_key.clone();
                let before = kickoff_snapshot(service, &task_id, Some(&workspace)).await;
                let svc = Arc::clone(service);
                let tid = task_id.clone();
                let ws = workspace.clone();
                let run = tokio::spawn(async move {
                    svc.start_task(
                        &tid,
                        StartTaskInput {
                            workspace_key: Some(ws),
                            ..Default::default()
                        },
                    )
                    .await
                });
                await_kickoff(service, &task_id, Some(&workspace), before, run).await?;
            }
            Ok(serde_json::to_value(created).map_err(|e| e.to_string())?)
        }
        "startTask" => {
            let task_id = require_str(params, "taskId")?;
            let input: StartTaskInput = serde_json::from_value(require_obj(params, "input")?).map_err(|e| e.to_string())?;
            let background = params.get("background").and_then(Value::as_bool).unwrap_or(true);
            run_maybe_background(
                service,
                &task_id,
                input.workspace_key.clone(),
                background,
                {
                    let svc = Arc::clone(service);
                    let tid = task_id.clone();
                    let input = input.clone();
                    async move { svc.start_task(&tid, input).await }
                },
            )
            .await?;
            Ok(json!({ "started": true }))
        }
        "sendMessage" => {
            let task_id = require_str(params, "taskId")?;
            let input: SendMessageInput = serde_json::from_value(require_obj(params, "input")?).map_err(|e| e.to_string())?;
            let background = params.get("background").and_then(Value::as_bool).unwrap_or(true);
            run_maybe_background(
                service,
                &task_id,
                input.workspace_key.clone(),
                background,
                {
                    let svc = Arc::clone(service);
                    let tid = task_id.clone();
                    let input = input.clone();
                    async move { svc.send_message(&tid, input).await }
                },
            )
            .await?;
            Ok(json!({ "sent": true }))
        }
        "enqueueInstruction" => {
            let item = service
                .enqueue_instruction(
                    &require_str(params, "taskId")?,
                    &require_str(params, "workspaceKey")?,
                    &require_str(params, "content")?,
                    None,
                )
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(item).map_err(|e| e.to_string())?)
        }
        "skipCountdown" => {
            let task_id = require_str(params, "taskId")?;
            let input: CountdownInput = serde_json::from_value(require_obj(params, "input")?).map_err(|e| e.to_string())?;
            let background = params.get("background").and_then(Value::as_bool).unwrap_or(true);
            run_maybe_background(
                service,
                &task_id,
                input.workspace_key.clone(),
                background,
                {
                    let svc = Arc::clone(service);
                    let tid = task_id.clone();
                    let input = input.clone();
                    async move { svc.skip_countdown(&tid, input).await }
                },
            )
            .await?;
            Ok(json!({ "skipped": true }))
        }
        "pauseCountdown" => {
            let task_id = require_str(params, "taskId")?;
            let input: CountdownInput = serde_json::from_value(require_obj(params, "input")?).map_err(|e| e.to_string())?;
            service
                .pause_countdown(&task_id, input)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({ "paused": true }))
        }
        "interrupt" => {
            service
                .interrupt(&require_str(params, "taskId")?, Some(&require_str(params, "workspaceKey")?))
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({ "interrupted": true }))
        }
        "cancelTask" => {
            service
                .cancel_task(&require_str(params, "taskId")?, Some(&require_str(params, "workspaceKey")?))
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({ "cancelled": true }))
        }
        "deleteTask" => {
            service
                .delete_task(&require_str(params, "taskId")?, Some(&require_str(params, "workspaceKey")?))
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({ "deleted": true }))
        }
        other => Err(format!("Unknown RPC method: {other}")),
    }
}

async fn kickoff_snapshot(service: &BuddyCoreService, task_id: &str, workspace: Option<&str>) -> Option<(u32, String)> {
    let workspace = workspace?;
    let detail = service.get_task_detail(task_id, Some(workspace)).await.ok()?;
    Some((detail.state.round, detail.state.updated_at.clone().unwrap_or_default()))
}

async fn await_kickoff(
    service: &BuddyCoreService,
    task_id: &str,
    workspace: Option<&str>,
    before: Option<(u32, String)>,
    run: tokio::task::JoinHandle<Result<(), crate::buddy::service::ServiceError>>,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        if run.is_finished() {
            return match run.await {
                Ok(Ok(())) => Ok(()),
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            };
        }
        if let Some(workspace) = workspace {
            if let Ok(detail) = service.get_task_detail(task_id, Some(workspace)).await {
                let status = detail.state.status.as_str();
                let round_changed = before
                    .as_ref()
                    .map(|(round, _)| detail.state.round != *round)
                    .unwrap_or(false);
                if status == "PINGING" || status.starts_with("RUNNING_") || round_changed {
                    return Ok(());
                }
            }
        }
        if Instant::now() >= deadline {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn run_maybe_background<F>(
    service: &Arc<BuddyCoreService>,
    task_id: &str,
    workspace: Option<String>,
    background: bool,
    fut: F,
) -> Result<(), String>
where
    F: std::future::Future<Output = Result<(), crate::buddy::service::ServiceError>> + Send + 'static,
{
    if background {
        let before = kickoff_snapshot(service, task_id, workspace.as_deref()).await;
        let run = tokio::spawn(fut);
        await_kickoff(service, task_id, workspace.as_deref(), before, run).await
    } else {
        fut.await.map_err(|error| error.to_string())
    }
}

pub async fn rpc_call(socket_path: &Path, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
    let mut stream = tokio::time::timeout(timeout, UnixStream::connect(socket_path))
        .await
        .map_err(|_| format!("Buddy IPC request timed out ({method})"))?
        .map_err(|error| error.to_string())?;
    let id = format!(
        "{:x}",
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    );
    let request = json!({ "id": id, "method": method, "params": params });
    let line = format!("{}\n", request);
    tokio::time::timeout(timeout, stream.write_all(line.as_bytes()))
        .await
        .map_err(|_| format!("Buddy IPC request timed out ({method})"))?
        .map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(stream);
    let mut response = String::new();
    tokio::time::timeout(timeout, reader.read_line(&mut response))
        .await
        .map_err(|_| format!("Buddy IPC request timed out ({method})"))?
        .map_err(|_| format!("Buddy IPC connection closed before response ({method})"))?;
    if response.trim().is_empty() {
        return Err(format!("Buddy IPC connection closed before response ({method})"));
    }
    let parsed: Value = serde_json::from_str(response.trim()).map_err(|error| error.to_string())?;
    if parsed.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(parsed.get("result").cloned().unwrap_or(Value::Null))
    } else {
        Err(parsed
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("IPC error")
            .to_string())
    }
}

pub async fn resolve_socket_path(data_root: &Path) -> PathBuf {
    let discovery = discovery_path_for_data_root(data_root);
    if let Ok(text) = tokio::fs::read_to_string(&discovery).await {
        if let Ok(parsed) = serde_json::from_str::<CliServerDiscoveryInfo>(&text) {
            let path = PathBuf::from(&parsed.socket_path);
            if path.exists() {
                return path;
            }
        }
    }
    socket_path_for_data_root(data_root)
}
