//! Real CLI process checks. In-process threads die with the parent, so background
//! work has to be a detached `_worker` and stdin has to come from the process.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use buddy_lib::buddy::service::{BuddyCoreService, BuddyCoreServiceOptions};
use buddy_lib::buddy::types::Launcher;

struct WorkerGuard {
    data_root: std::path::PathBuf,
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        let dir = self.data_root.join("runtime").join("tasks");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            if let Some(pid) = value.get("pid").and_then(|pid| pid.as_u64()) {
                unsafe {
                    extern "C" {
                        fn kill(pid: i32, sig: i32) -> i32;
                    }
                    let _ = kill(pid as i32, 15);
                }
            }
        }
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn write_slow_launchers(data_root: &Path, script: &Path) {
    let rt = runtime();
    rt.block_on(async {
        let service = BuddyCoreService::new(BuddyCoreServiceOptions::with_data_root(data_root));
        let mut settings = service.read_global_settings().await.unwrap();
        let launcher = Launcher {
            protocol: None,
            command: format!("sh {}", script.display()),
            args: None,
            env: std::collections::HashMap::new(),
            timeout_seconds: 30,
            model: None,
        };
        let mut launchers = settings.launchers.clone().unwrap_or_default();
        launchers.insert("claude".into(), launcher.clone());
        launchers.insert("codex".into(), launcher);
        settings.launchers = Some(launchers);
        settings.countdown_seconds = Some(1);
        service.update_global_settings(&settings).await.unwrap();
    });
}

#[test]
fn detached_worker_continues_after_parent_exits() {
    let bin = env!("CARGO_BIN_EXE_buddy");
    let root = tempfile::tempdir().unwrap();
    let _guard = WorkerGuard {
        data_root: root.path().to_path_buf(),
    };
    let repo = root.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let marker = root.path().join("worker-done");
    let script = root.path().join("actor.sh");
    std::fs::write(
        &script,
        format!(
            r#"#!/bin/sh
run="${{BUDDY_RUN_ID:-}}"
out="${{BUDDY_OUTPUT_FILE:-}}"
emit() {{ if [ -n "$out" ]; then printf '%s' "$1" > "$out"; fi; printf '%s\n' "$1"; }}
case "$run" in
  ping_*) emit '{{"type":"chat","content":"pong"}}'; exit 0 ;;
esac
sleep 1
printf 'done\n' > "{marker}"
emit '{{"type":"break","content":"worker lived"}}'
"#,
            marker = marker.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    write_slow_launchers(root.path(), &script);

    let mut child = Command::new(bin)
        .args([
            "create",
            "--local",
            "--json",
            "--data-root",
            root.path().to_str().unwrap(),
            "--repo",
            repo.to_str().unwrap(),
            "--task-id",
            "detach-me",
            "keep going after exit",
        ])
        .env("BUDDY_NO_AUTO_LAUNCH", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let created: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(created["started"], true);
    assert!(
        !marker.exists(),
        "the actor must still be running after the CLI process exits"
    );

    let deadline = Instant::now() + Duration::from_secs(25);
    while Instant::now() < deadline && !marker.exists() {
        thread::sleep(Duration::from_millis(100));
    }
    assert!(
        marker.exists(),
        "worker did not keep running after the parent CLI exited"
    );
}

#[test]
fn real_cli_reads_piped_stdin_for_prompt_and_implicit_input() {
    let bin = env!("CARGO_BIN_EXE_buddy");
    let root = tempfile::tempdir().unwrap();
    let repo = root.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();

    let mut explicit = Command::new(bin)
        .args([
            "create",
            "--local",
            "--no-start",
            "--json",
            "--data-root",
            root.path().to_str().unwrap(),
            "--repo",
            repo.to_str().unwrap(),
            "--task-id",
            "piped",
            "--prompt",
            "-",
        ])
        .env("BUDDY_NO_AUTO_LAUNCH", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    explicit
        .stdin
        .take()
        .unwrap()
        .write_all(b"hello from pipe\n")
        .unwrap();
    let output = explicit.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let mut implicit = Command::new(bin)
        .args([
            "create",
            "--local",
            "--no-start",
            "--json",
            "--data-root",
            root.path().to_str().unwrap(),
            "--repo",
            repo.to_str().unwrap(),
            "--task-id",
            "auto-stdin",
        ])
        .env("BUDDY_NO_AUTO_LAUNCH", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    implicit
        .stdin
        .take()
        .unwrap()
        .write_all(b"auto body from pipe\n")
        .unwrap();
    let output = implicit.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let rt = runtime();
    rt.block_on(async {
        let service = BuddyCoreService::new(BuddyCoreServiceOptions::with_data_root(root.path()));
        let tasks = service.get_tasks().await;
        let piped_ws = tasks
            .iter()
            .find(|task| task.task_id == "piped")
            .unwrap()
            .workspace_key
            .clone();
        let auto_ws = tasks
            .iter()
            .find(|task| task.task_id == "auto-stdin")
            .unwrap()
            .workspace_key
            .clone();
        let piped = service.get_task_detail("piped", Some(&piped_ws)).await.unwrap();
        let auto = service.get_task_detail("auto-stdin", Some(&auto_ws)).await.unwrap();
        assert!(piped.task_text.contains("hello from pipe"));
        assert!(auto.task_text.contains("auto body from pipe"));
    });
}
