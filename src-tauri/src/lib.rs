#[tauri::command]
fn health_check() -> String {
    "Clash Verge Purity 引擎就绪 (v0.1.0)".to_string()
}

pub fn run_scheduled_cli() {
    println!("[Clash Verge Purity] Scheduled headless runner placeholder.");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![health_check])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
