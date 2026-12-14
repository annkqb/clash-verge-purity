// Prevents additional console window on Windows in release
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--scheduled") {
        // 无头定时模式入口（里程碑 3 接入完整检测与通知流程）
        clash_verge_purity_lib::run_scheduled_cli();
        return;
    }
    clash_verge_purity_lib::run();
}
