pub mod checker;
pub mod config;
pub mod mihomo;
pub mod notify;
pub mod scheduler;
pub mod sensitive;
pub mod verge;

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

use crate::checker::{clear_all_tags, run_full_check, ProgressEvent};
use crate::config::{
    app_data_dir, append_log, load_last_report, load_settings, save_settings, AppSettings,
    LastReport,
};
use crate::notify::{send_app_notification, send_system_notification};
use crate::scheduler::sync_system_schedule;
use crate::sensitive::SensitiveGroup;
use crate::verge::{
    enable_external_controller, inspect_status, launch_clash_verge, restart_clash_verge,
    VergeStatus,
};

pub struct RunnerState {
    pub is_running: Arc<AtomicBool>,
    pub cancel_flag: Arc<AtomicBool>,
}

impl Default for RunnerState {
    fn default() -> Self {
        Self {
            is_running: Arc::new(AtomicBool::new(false)),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[tauri::command]
async fn get_status() -> VergeStatus {
    inspect_status().await
}

#[tauri::command]
fn get_settings() -> AppSettings {
    load_settings()
}

#[tauri::command]
fn update_settings(settings: AppSettings) -> Result<AppSettings, String> {
    if settings.schedule_enabled {
        scheduler::parse_hh_mm(&settings.schedule_time).map_err(|e| e.to_string())?;
    }
    save_settings(&settings).map_err(|e| e.to_string())?;
    sync_system_schedule(&settings).map_err(|e| e.to_string())?;
    Ok(settings)
}

#[tauri::command]
fn get_last_report() -> Option<LastReport> {
    load_last_report()
}

#[tauri::command]
fn get_sensitive_groups() -> Vec<SensitiveGroup> {
    sensitive::list_groups()
}

#[tauri::command]
fn enable_controller() -> Result<String, String> {
    enable_external_controller().map_err(|e| e.to_string())
}

#[tauri::command]
fn restart_verge() -> Result<(), String> {
    restart_clash_verge().map_err(|e| e.to_string())
}

#[tauri::command]
fn launch_verge() -> Result<(), String> {
    launch_clash_verge().map_err(|e| e.to_string())
}

#[tauri::command]
async fn start_check(
    app: AppHandle,
    state: State<'_, RunnerState>,
) -> Result<LastReport, String> {
    if state
        .is_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("检测任务已在运行中".to_string());
    }

    state.cancel_flag.store(false, Ordering::SeqCst);
    let cancel = Arc::clone(&state.cancel_flag);
    let settings = load_settings();

    let result = run_full_check(&settings, cancel, |evt: ProgressEvent| {
        let _ = app.emit("check-progress", evt);
    })
    .await;

    state.is_running.store(false, Ordering::SeqCst);
    match result {
        Ok(report) => {
            if report.total > 0 {
                let _ = send_app_notification(
                    &app,
                    &report.notification_title(),
                    &report.notification_body(),
                );
            }
            Ok(report)
        }
        Err(e) => {
            append_log(&format!("检测异常: {e}"));
            Err(e.to_string())
        }
    }
}

#[tauri::command]
fn stop_check(state: State<'_, RunnerState>) -> Result<(), String> {
    state.cancel_flag.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
async fn clear_tags(state: State<'_, RunnerState>) -> Result<String, String> {
    if state.is_running.load(Ordering::SeqCst) {
        return Err("请先停止正在进行的检测".to_string());
    }
    clear_all_tags().await.map_err(|e| e.to_string())
}

#[tauri::command]
fn test_notification(app: AppHandle) -> Result<String, String> {
    let now = chrono::Local::now().format("%H:%M").to_string();
    let title = format!("{now} Clash 已检测 IP 纯净度");
    let body = "测试通知：系统通知栏简报已就绪。";
    send_app_notification(&app, &title, body).map_err(|e| {
        format!("通知发送失败({e})，请到「系统设置 → 通知 → Clash Verge Purity」开启允许通知")
    })?;
    Ok("已发送系统通知（若未弹窗，请检查系统设置 → 通知 → Clash Verge Purity）".to_string())
}

#[tauri::command]
fn open_log_dir() -> Result<(), String> {
    let dir = app_data_dir().map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Command::new("xdg-open")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 无头定时模式（由 macOS launchd / Windows Task Scheduler 拉起 `--scheduled`）
/// 运行完毕发送系统通知后立即退出，实现平时 0 常驻
pub fn run_scheduled_cli() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to start tokio runtime");

    rt.block_on(async {
        let status = inspect_status().await;
        if !status.controller_connected {
            append_log(&format!("定时跳过: {}", status.message));
            return;
        }
        let settings = load_settings();
        let cancel = Arc::new(AtomicBool::new(false));
        append_log(&format!(
            "定时任务触发: {}（共 {} 节点）",
            status.profile_name, status.node_count
        ));
        match run_full_check(&settings, cancel, |evt| {
            if evt.stage == "checking" && !evt.last_tag.is_empty() {
                println!(
                    "[{}/{}] {} {}",
                    evt.done, evt.total, evt.current_node, evt.last_tag
                );
            }
        })
        .await
        {
            Ok(report) => {
                if report.total > 0 {
                    send_system_notification(
                        &report.notification_title(),
                        &report.notification_body(),
                    );
                }
                println!(
                    "[Clash Verge Purity] 定时检测完成: {}",
                    report.notification_body()
                );
            }
            Err(e) => {
                append_log(&format!("定时检测失败: {e}"));
                eprintln!("[Clash Verge Purity] 定时检测失败: {e}");
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .manage(RunnerState::default())
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<RunnerState>();
                if state.is_running.load(Ordering::SeqCst) {
                    // 检测进行中拦截直接关闭：先触发停止并等待还原 Clash 配置后再退出
                    api.prevent_close();
                    state.cancel_flag.store(true, Ordering::SeqCst);
                    let _ = window.emit("closing-restore", true);
                    let is_running = Arc::clone(&state.is_running);
                    let win = window.clone();
                    tauri::async_runtime::spawn(async move {
                        for _ in 0..75 {
                            if !is_running.load(Ordering::SeqCst) {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                        let _ = win.destroy();
                    });
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            get_settings,
            update_settings,
            get_last_report,
            get_sensitive_groups,
            enable_controller,
            restart_verge,
            launch_verge,
            start_check,
            stop_check,
            clear_tags,
            test_notification,
            open_log_dir,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
