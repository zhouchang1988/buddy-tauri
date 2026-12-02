//! Buddy (Tauri edition) — application entry point.
//!
//! Final wiring, port of `src/main/index.ts` from the Electron edition:
//! fix_shell_path → construct BuddyEventBus/BuddyStore/BuddyRunner/
//! QueueCoordinator/BuddyCoreService → recover_interrupted_runs +
//! rebuild_and_reconcile_all → register all commands → forward the event bus
//! to the frontend as `buddy:event` emits → setup_menu → init_updater →
//! macOS window lifecycle (close hides, Dock reopen shows).

pub mod buddy;
pub mod commands;
pub mod menu;
pub mod updater;

use std::sync::Arc;

use tauri::{Emitter, Manager};

use buddy::events::BuddyEventBus;
use buddy::notifications::create_task_notifier;
use buddy::service::{BuddyCoreService, BuddyCoreServiceOptions};

/// Builds and runs the Tauri application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    buddy::shell_path::fix_shell_path();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // TS window-manager.ts: show the window on `ready-to-show`.
        .on_page_load(|window, _payload| {
            let _ = window.show();
        })
        .setup(|app| {
            let app_handle = app.handle().clone();

            // Core service: store + runner + queue coordinator + event bus
            // (TS: `new BuddyCoreService({ events: buddyEvents })`).
            let events = BuddyEventBus::new();
            let notifier_app = app_handle.clone();
            let service = Arc::new(BuddyCoreService::new(BuddyCoreServiceOptions {
                events: Some(events.clone()),
                notifier_factory: Some(Box::new(move |store| {
                    create_task_notifier(notifier_app.clone(), store)
                })),
                ..Default::default()
            }));

            let mut agent_inventory = service.agents().subscribe_inventory();
            let agent_emitter = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Ok(snapshot) = agent_inventory.recv().await {
                    let _ = agent_emitter.emit("buddy:agent-inventory", snapshot);
                }
            });
            let mut agent_updates = service.agents().subscribe_updates();
            let update_emitter = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Ok(snapshot) = agent_updates.recv().await {
                    let _ = update_emitter.emit("buddy:agent-update", snapshot);
                }
            });
            let mut model_catalog = service.subscribe_model_catalog();
            let model_emitter = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Ok(update) = model_catalog.recv().await {
                    let _ = model_emitter.emit("buddy:model-catalog", update);
                }
            });

            // Forward the event bus to the frontend (TS:
            // `buddyEvents.subscribe(e => win.webContents.send('buddy:event', e))`).
            // High-frequency `actor.stdout` chunks are coalesced for a short
            // window so each emit does not become a separate JS task on the
            // webview main thread (which made typing stutter during runs).
            let mut receiver = events.subscribe();
            let emitter = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut coalescer = buddy::coalesce::StdoutCoalescer::new();
                loop {
                    if coalescer.has_pending() {
                        tokio::select! {
                            recv = receiver.recv() => {
                                match recv {
                                    Ok(envelope) => {
                                        for ready in coalescer.push(envelope) {
                                            let _ = emitter.emit("buddy:event", ready);
                                        }
                                    }
                                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                        if let Some(pending) = coalescer.take_pending() {
                                            let _ = emitter.emit("buddy:event", pending);
                                        }
                                        break;
                                    }
                                }
                            }
                            _ = tokio::time::sleep(buddy::coalesce::COALESCE_WINDOW) => {
                                if let Some(pending) = coalescer.take_pending() {
                                    let _ = emitter.emit("buddy:event", pending);
                                }
                            }
                        }
                    } else {
                        match receiver.recv().await {
                            Ok(envelope) => {
                                for ready in coalescer.push(envelope) {
                                    let _ = emitter.emit("buddy:event", ready);
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                }
            });

            // Startup recovery + queue rebuild. The Electron edition awaits
            // this in `app.whenReady()` before creating the window; Tauri's
            // setup hook runs before the configured windows are created, so
            // blocking here preserves that ordering.
            if let Err(error) =
                tauri::async_runtime::block_on(service.recover_interrupted_runs())
            {
                eprintln!("[buddy] startup recovery failed: {error}");
            }

            if let Err(error) = tauri::async_runtime::block_on(service.initialize_agents()) {
                eprintln!("[buddy] Agent initialization failed: {error}");
            }
            buddy::cli_server::spawn_app_server(service.clone(), Some(events.clone()));
            app.manage(service);
            let agent_startup = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                agent_startup
                    .state::<Arc<BuddyCoreService>>()
                    .refresh_agents_on_startup()
                    .await;
            });

            menu::setup_menu(app.handle())?;
            updater::init_updater(app.handle());

            // Forward fullscreen transitions to the frontend (TS:
            // window-manager.ts `enter-full-screen`/`leave-full-screen` →
            // `window:fullScreenChange`). Tauri has no dedicated fullscreen
            // event, so poll the state on window resize.
            if let Some(window) = app.get_webview_window("main") {
                let _fullscreen_emitter = app_handle.clone();
                let was_fullscreen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                    window.is_fullscreen().unwrap_or(false),
                ));
                #[cfg(target_os = "macos")]
                let window_for_close = window.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::Resized(_) = event {
                        if let Some(win) =
                            _fullscreen_emitter.get_webview_window("main")
                        {
                            let is_fullscreen = win.is_fullscreen().unwrap_or(false);
                            if was_fullscreen
                                .swap(is_fullscreen, std::sync::atomic::Ordering::Relaxed)
                                != is_fullscreen
                            {
                                let _ = win.emit("window:fullScreenChange", is_fullscreen);
                            }
                        }
                    }
                    // TS index.ts `window-all-closed`: on macOS closing the
                    // window must not quit the app (actor runs continue in
                    // the background), so hide instead of destroying.
                    #[cfg(target_os = "macos")]
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = window_for_close.hide();
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::buddy_get_agent_inventory,
            commands::buddy_refresh_local_agents,
            commands::buddy_get_agent_update_state,
            commands::buddy_start_agent_updates,
            commands::buddy_list_cli_models,
            commands::buddy_list_local_agents,
            commands::buddy_configure_agent,
            commands::buddy_probe_local_agent,
            commands::buddy_check_agent_updates,
            commands::buddy_update_local_agents,
            commands::buddy_get_agent_update_jobs,
            commands::buddy_cancel_agent_updates,
            commands::buddy_get_library_snapshot,
            commands::buddy_refresh_library,
            commands::buddy_import_library_skills,
            commands::buddy_set_library_skill_assignment,
            commands::buddy_eject_library_skill,
            commands::buddy_eject_library_server,
            commands::buddy_add_library_server,
            commands::buddy_import_library_servers,
            commands::buddy_set_library_server_assignment,
            commands::buddy_open_library_auth_guidance,
            commands::buddy_open_library_dir,
            commands::buddy_open_library_backups_dir,
            commands::buddy_ensure_library_acp_home,
            commands::buddy_cli_install_status,
            commands::buddy_cli_install,
            commands::buddy_cli_uninstall,
            commands::buddy_check_health,
            commands::buddy_bootstrap,
            commands::buddy_get_tasks,
            commands::buddy_get_task_detail,
            commands::buddy_create_task,
            commands::buddy_delete_task,
            commands::buddy_start_task,
            commands::buddy_send_message,
            commands::buddy_skip_countdown,
            commands::buddy_pause_countdown,
            commands::buddy_interrupt,
            commands::buddy_cancel_task,
            commands::buddy_enqueue_instruction,
            commands::buddy_dequeue_instruction,
            commands::buddy_clear_instruction_queue,
            commands::buddy_interrupt_and_insert,
            commands::buddy_get_events,
            commands::buddy_get_round_events,
            commands::buddy_get_task_stats,
            commands::buddy_update_global_settings,
            commands::buddy_git_status,
            commands::buddy_git_stage_all,
            commands::buddy_git_stage_files,
            commands::buddy_git_commit_and_push,
            commands::buddy_git_diff_for_commit_message,
            commands::buddy_git_file_diff,
            commands::buddy_git_branches,
            commands::buddy_git_checkout,
            commands::buddy_git_create_branch,
            commands::buddy_git_push_availability,
            commands::buddy_git_push,
            commands::buddy_generate_commit_message,
            commands::buddy_cancel_generate_commit_message,
            commands::buddy_test_launcher,
            commands::buddy_detect_actor_models,
            commands::buddy_list_acp_models,
            commands::buddy_update_task_text,
            commands::buddy_update_task_launcher_model,
            commands::buddy_check_acp_global_adapters,
            commands::read_clipboard_file_paths,
            commands::save_attachment_buffer,
            commands::read_file_as_data_url,
            commands::update_menu_language,
            commands::updater_check,
            commands::updater_download,
            commands::updater_install,
            commands::updater_dismiss_error,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Buddy application")
        .run(|app, event| {
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
            // TS index.ts `activate`: clicking the Dock icon with no visible
            // window brings the main window back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } = event
            {
                if !has_visible_windows {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
            }
        });
}
