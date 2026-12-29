use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

use crate::config::append_log;

/// GUI 模式使用 Tauri 原生通知（归属 Clash Verge Purity 本身，不再走 macOS 脚本编辑器）
pub fn send_app_notification(app: &AppHandle, title: &str, body: &str) -> Result<(), String> {
    match app.notification().builder().title(title).body(body).show() {
        Ok(()) => Ok(()),
        Err(e) => {
            append_log(&format!("Tauri 原生通知发送失败，尝试系统兜底: {e}"));
            send_system_notification(title, body);
            Err(e.to_string())
        }
    }
}

/// 无头定时模式（--scheduled）或兜底使用的原生系统通知（macOS 直接绑定本应用 Bundle ID）
pub fn send_system_notification(title: &str, body: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = mac_notification_sys::set_application("io.github.annkqb.clash-verge-purity");
        if let Err(e) = mac_notification_sys::send_notification(title, None, body, None) {
            append_log(&format!("macOS 通知发送失败，尝试 osascript 兜底: {e}"));
            let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
            let script = format!(
                "display notification \"{}\" with title \"{}\"",
                esc(body),
                esc(title)
            );
            let _ = std::process::Command::new("osascript")
                .args(["-e", &script])
                .status();
        }
    }

    #[cfg(target_os = "windows")]
    {
        let esc = |s: &str| s.replace('\'', "''");
        let ps = format!(
            r#"[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null;
$template = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02);
$textNodes = $template.GetElementsByTagName('text');
$textNodes.Item(0).AppendChild($template.CreateTextNode('{}')) | Out-Null;
$textNodes.Item(1).AppendChild($template.CreateTextNode('{}')) | Out-Null;
$toast = [Windows.UI.Notifications.ToastNotification]::new($template);
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Clash Verge Purity').Show($toast);"#,
            esc(title),
            esc(body)
        );
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .status();
    }
}
