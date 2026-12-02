//! Install `buddy` onto PATH. Port of `src/main/buddy/cli-installer.ts`.
//!
//! The wrapper execs this binary's `__cli` subcommand. It never replaces an
//! unrelated `buddy` executable.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const WRAPPER_MARKER: &str = "# buddy-cli-managed-wrapper";

#[derive(Debug, Clone)]
pub struct CliInstallerOptions {
    pub data_root: PathBuf,
    pub app_exec_path: Option<PathBuf>,
    pub home_dir: PathBuf,
    pub path_env: String,
    pub target_bin_dirs: Vec<PathBuf>,
    pub update_shell_profile: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CliInstallStatus {
    pub installed: bool,
    pub command_path: Option<String>,
    pub wrapper_path: String,
    pub in_path: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell_profile_updated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell_profile_path: Option<String>,
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn wrapper_path_for(data_root: &Path) -> PathBuf {
    data_root.join("bin").join("buddy")
}

fn path_entries(path_env: &str) -> Vec<PathBuf> {
    path_env
        .split(':')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn same_dir(left: &Path, right: &Path) -> bool {
    fs::canonicalize(left).unwrap_or_else(|_| left.to_path_buf())
        == fs::canonicalize(right).unwrap_or_else(|_| right.to_path_buf())
}

fn dir_in_path(dir: &Path, entries: &[PathBuf]) -> bool {
    entries.iter().any(|entry| same_dir(entry, dir))
}

fn is_writable_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".buddy-write-probe-{}", std::process::id()));
    match fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn default_inspect_dirs(home: &Path) -> Vec<PathBuf> {
    vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        home.join(".local").join("bin"),
        home.join("bin"),
    ]
}

pub fn build_wrapper_script(app_exec: Option<&Path>) -> String {
    let exec = app_exec
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_default();
    format!(
        "#!/usr/bin/env sh\n{marker}\nset -eu\n\nEXEC={exec}\n\nif [ -n \"$EXEC\" ] && [ -x \"$EXEC\" ]; then\n  exec \"$EXEC\" __cli \"$@\"\nfi\n\nAPP_PATH=\"\"\nfor candidate in \"${{BUDDY_APP_PATH:-}}\" \"/Applications/Buddy.app\" \"$HOME/Applications/Buddy.app\"; do\n  if [ -n \"$candidate\" ] && [ -d \"$candidate\" ]; then\n    APP_PATH=\"$candidate\"\n    break\n  fi\ndone\n\nif [ -n \"$APP_PATH\" ]; then\n  for name in Buddy buddy; do\n    APP_EXEC=\"$APP_PATH/Contents/MacOS/$name\"\n    if [ -x \"$APP_EXEC\" ]; then\n      exec \"$APP_EXEC\" __cli \"$@\"\n    fi\n  done\nfi\n\necho \"Buddy CLI runtime not found. Open Buddy.app or install the Tauri build.\" >&2\nexit 1\n",
        marker = WRAPPER_MARKER,
        exec = shell_quote(&exec),
    )
}

fn is_managed_target(target: &Path, wrapper: &Path) -> bool {
    let meta = match fs::symlink_metadata(target) {
        Ok(meta) => meta,
        Err(_) => return false,
    };
    if meta.file_type().is_symlink() {
        if let Ok(link) = fs::read_link(target) {
            let resolved = if link.is_absolute() {
                link
            } else {
                target.parent().unwrap_or(Path::new(".")).join(link)
            };
            if same_dir_file(&resolved, wrapper) {
                return true;
            }
        }
    }
    fs::read_to_string(target)
        .map(|content| content.contains(WRAPPER_MARKER))
        .unwrap_or(false)
}

fn same_dir_file(left: &Path, right: &Path) -> bool {
    fs::canonicalize(left).unwrap_or_else(|_| left.to_path_buf())
        == fs::canonicalize(right).unwrap_or_else(|_| right.to_path_buf())
}

fn resolve_install_dirs(options: &CliInstallerOptions) -> Vec<PathBuf> {
    if !options.target_bin_dirs.is_empty() {
        let mut dirs = Vec::new();
        for dir in &options.target_bin_dirs {
            let resolved = if dir.is_absolute() {
                dir.clone()
            } else {
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(dir)
            };
            if !dirs.iter().any(|seen: &PathBuf| seen == &resolved) {
                dirs.push(resolved);
            }
        }
        return dirs;
    }

    let entries = path_entries(&options.path_env);
    let local_bin = options.home_dir.join(".local").join("bin");
    let standard = [
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/opt/homebrew/bin"),
        local_bin.clone(),
        options.home_dir.join("bin"),
    ];
    let mut in_path = Vec::new();
    let mut fallback = Vec::new();
    for dir in standard {
        if dir == Path::new("/opt/homebrew/bin") && !dir_in_path(&dir, &entries) {
            continue;
        }
        if dir.exists() && is_writable_dir(&dir) {
            if dir_in_path(&dir, &entries) {
                in_path.push(dir);
            } else {
                fallback.push(dir);
            }
        }
    }
    let mut ordered = in_path;
    ordered.extend(fallback);
    if !ordered.iter().any(|dir| same_dir(dir, &local_bin)) {
        ordered.push(local_bin);
    }
    ordered
}

fn maybe_update_shell_profile(home: &Path, installed_dir: &Path) -> io::Result<(bool, Option<PathBuf>)> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    let shell_name = Path::new(&shell)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("zsh")
        .to_ascii_lowercase();
    let profile_name = if shell_name.contains("bash") {
        ".bashrc"
    } else {
        ".zshrc"
    };
    let profile_path = home.join(profile_name);
    let local_bin = home.join(".local").join("bin");
    let export_dir = if same_dir(installed_dir, &local_bin) {
        "$HOME/.local/bin".to_string()
    } else {
        installed_dir.to_string_lossy().to_string()
    };
    let existing = match fs::read_to_string(&profile_path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    if existing.contains(&export_dir) || existing.contains(&installed_dir.to_string_lossy().as_ref()) {
        return Ok((false, Some(profile_path)));
    }
    let prefix = if !existing.is_empty() && !existing.ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let snippet = format!("{prefix}\n# Added by Buddy\nexport PATH=\"{export_dir}:$PATH\"\n");
    fs::create_dir_all(home)?;
    fs::write(&profile_path, existing + &snippet)?;
    Ok((true, Some(profile_path)))
}

pub fn get_cli_install_status(options: &CliInstallerOptions) -> CliInstallStatus {
    let wrapper = wrapper_path_for(&options.data_root);
    let entries = path_entries(&options.path_env);
    let dirs = if !options.target_bin_dirs.is_empty() {
        options.target_bin_dirs.clone()
    } else {
        default_inspect_dirs(&options.home_dir)
    };
    for dir in dirs {
        let candidate = dir.join("buddy");
        if is_managed_target(&candidate, &wrapper) {
            return CliInstallStatus {
                installed: true,
                command_path: Some(candidate.to_string_lossy().to_string()),
                wrapper_path: wrapper.to_string_lossy().to_string(),
                in_path: dir_in_path(&dir, &entries),
                shell_profile_updated: None,
                shell_profile_path: None,
            };
        }
    }
    CliInstallStatus {
        installed: false,
        command_path: None,
        wrapper_path: wrapper.to_string_lossy().to_string(),
        in_path: false,
        shell_profile_updated: None,
        shell_profile_path: None,
    }
}

fn place_cli_command(wrapper: &Path, target: &Path, script: &str) -> bool {
    #[cfg(unix)]
    {
        if std::os::unix::fs::symlink(wrapper, target).is_ok() {
            return true;
        }
        if fs::write(target, script).is_err() {
            return false;
        }
        use std::os::unix::fs::PermissionsExt;
        if fs::set_permissions(target, fs::Permissions::from_mode(0o755)).is_err() {
            let _ = fs::remove_file(target);
            return false;
        }
        true
    }
    #[cfg(not(unix))]
    {
        let _ = wrapper;
        fs::write(target, script).is_ok()
    }
}

pub fn install_buddy_cli(options: &CliInstallerOptions) -> io::Result<CliInstallStatus> {
    let wrapper = wrapper_path_for(&options.data_root);
    if let Some(parent) = wrapper.parent() {
        fs::create_dir_all(parent)?;
    }
    let script = build_wrapper_script(options.app_exec_path.as_deref());
    fs::write(&wrapper, &script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755))?;
    }

    let entries = path_entries(&options.path_env);
    let mut installed: Option<PathBuf> = None;
    for dir in resolve_install_dirs(options) {
        if fs::create_dir_all(&dir).is_err() {
            continue;
        }
        let target = dir.join("buddy");
        if target.symlink_metadata().is_ok() {
            if !is_managed_target(&target, &wrapper) {
                continue;
            }
            if fs::remove_file(&target).is_err() {
                continue;
            }
        }
        if place_cli_command(&wrapper, &target, &script) {
            installed = Some(target);
            break;
        }
    }

    let installed = installed.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Could not install buddy command into any writable bin directory (an unrelated \"buddy\" binary may already exist).",
        )
    })?;
    let installed_dir = installed.parent().unwrap_or(Path::new(".")).to_path_buf();
    let in_path = dir_in_path(&installed_dir, &entries);
    let (shell_profile_updated, shell_profile_path) = if !in_path && options.update_shell_profile {
        maybe_update_shell_profile(&options.home_dir, &installed_dir)?
    } else {
        (false, None)
    };
    Ok(CliInstallStatus {
        installed: true,
        command_path: Some(installed.to_string_lossy().to_string()),
        wrapper_path: wrapper.to_string_lossy().to_string(),
        in_path,
        shell_profile_updated: Some(shell_profile_updated),
        shell_profile_path: shell_profile_path.map(|path| path.to_string_lossy().to_string()),
    })
}

pub fn uninstall_buddy_cli(options: &CliInstallerOptions) -> io::Result<CliInstallStatus> {
    let wrapper = wrapper_path_for(&options.data_root);
    let dirs = if !options.target_bin_dirs.is_empty() {
        options.target_bin_dirs.clone()
    } else {
        default_inspect_dirs(&options.home_dir)
    };
    for dir in dirs {
        let candidate = dir.join("buddy");
        if is_managed_target(&candidate, &wrapper) {
            let _ = fs::remove_file(&candidate);
        }
    }
    if is_managed_target(&wrapper, &wrapper) {
        let _ = fs::remove_file(&wrapper);
    }
    Ok(CliInstallStatus {
        installed: false,
        command_path: None,
        wrapper_path: wrapper.to_string_lossy().to_string(),
        in_path: false,
        shell_profile_updated: None,
        shell_profile_path: None,
    })
}
