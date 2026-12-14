use anyhow::{anyhow, Context, Result};
use std::fs;
use std::process::Command;

use crate::config::{AppSettings, SchedulePeriod};

#[cfg(target_os = "macos")]
const LAUNCHD_LABEL: &str = "io.github.annkqb.clash-verge-purity";

#[cfg(target_os = "windows")]
const WIN_TASK_NAME: &str = "ClashVergePurity";

pub fn parse_hh_mm(time_str: &str) -> Result<(u32, u32)> {
    let parts: Vec<&str> = time_str.trim().split(':').collect();
    if parts.len() != 2 {
        return Err(anyhow!("时间格式应为 HH:MM，例如 03:50"));
    }
    let h: u32 = parts[0].parse().context("小时必须是数字")?;
    let m: u32 = parts[1].parse().context("分钟必须是数字")?;
    if h > 23 || m > 59 {
        return Err(anyhow!("时间范围需在 00:00 到 23:59 之间"));
    }
    Ok((h, m))
}

/// 根据设置同步系统原生定时任务（平时 0 常驻，到点系统拉起 `--scheduled`）
pub fn sync_system_schedule(settings: &AppSettings) -> Result<()> {
    if !settings.schedule_enabled {
        return remove_system_schedule();
    }
    let (hour, minute) = parse_hh_mm(&settings.schedule_time)?;
    let exe_path = std::env::current_exe().context("无法获取当前程序路径")?;
    let exe_str = exe_path.to_string_lossy().to_string();

    #[cfg(target_os = "macos")]
    {
        let home = dirs::home_dir().context("无法获取 Home 目录")?;
        let agents_dir = home.join("Library/LaunchAgents");
        fs::create_dir_all(&agents_dir)?;
        let plist_path = agents_dir.join(format!("{LAUNCHD_LABEL}.plist"));

        let calendar_block = match settings.schedule_period {
            SchedulePeriod::Daily => format!(
                "  <key>StartCalendarInterval</key>\n  <dict>\n    <key>Hour</key><integer>{hour}</integer>\n    <key>Minute</key><integer>{minute}</integer>\n  </dict>"
            ),
            SchedulePeriod::Weekly => format!(
                "  <key>StartCalendarInterval</key>\n  <dict>\n    <key>Weekday</key><integer>1</integer>\n    <key>Hour</key><integer>{hour}</integer>\n    <key>Minute</key><integer>{minute}</integer>\n  </dict>"
            ),
            SchedulePeriod::Every3Days => {
                let mut entries = String::new();
                for day in [1, 4, 7, 10, 13, 16, 19, 22, 25, 28] {
                    entries.push_str(&format!(
                        "    <dict>\n      <key>Day</key><integer>{day}</integer>\n      <key>Hour</key><integer>{hour}</integer>\n      <key>Minute</key><integer>{minute}</integer>\n    </dict>\n"
                    ));
                }
                format!("  <key>StartCalendarInterval</key>\n  <array>\n{entries}  </array>")
            }
        };

        let log_dir = crate::config::app_data_dir()?;
        let stdout_log = log_dir.join("scheduled.log");
        let stderr_log = log_dir.join("scheduled.err.log");

        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LAUNCHD_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe_str}</string>
    <string>--scheduled</string>
  </array>
{calendar_block}
  <key>StandardOutPath</key>
  <string>{}</string>
  <key>StandardErrorPath</key>
  <string>{}</string>
</dict>
</plist>
"#,
            stdout_log.display(),
            stderr_log.display()
        );

        let _ = Command::new("launchctl")
            .args(["unload", "-w", &plist_path.to_string_lossy()])
            .status();
        fs::write(&plist_path, plist)?;
        let status = Command::new("launchctl")
            .args(["load", "-w", &plist_path.to_string_lossy()])
            .status()
            .context("执行 launchctl load 失败")?;
        if !status.success() {
            return Err(anyhow!("注册 macOS launchd 定时任务失败"));
        }
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        let time_arg = format!("{hour:02}:{minute:02}");
        let tr_arg = format!("\"{exe_str}\" --scheduled");
        let mut args = vec![
            "/Create".to_string(),
            "/F".to_string(),
            "/TN".to_string(),
            WIN_TASK_NAME.to_string(),
            "/TR".to_string(),
            tr_arg,
            "/ST".to_string(),
            time_arg,
        ];
        match settings.schedule_period {
            SchedulePeriod::Daily => {
                args.extend(["/SC".into(), "DAILY".into(), "/MO".into(), "1".into()]);
            }
            SchedulePeriod::Every3Days => {
                args.extend(["/SC".into(), "DAILY".into(), "/MO".into(), "3".into()]);
            }
            SchedulePeriod::Weekly => {
                args.extend(["/SC".into(), "WEEKLY".into(), "/D".into(), "MON".into()]);
            }
        }

        let output = Command::new("schtasks")
            .args(&args)
            .output()
            .context("执行 schtasks 失败")?;
        if !output.status.success() {
            return Err(anyhow!(
                "注册 Windows 定时任务失败: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        return Ok(());
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (hour, minute, exe_str);
        Ok(())
    }
}

pub fn remove_system_schedule() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = dirs::home_dir() {
            let plist_path = home.join(format!("Library/LaunchAgents/{LAUNCHD_LABEL}.plist"));
            if plist_path.exists() {
                let _ = Command::new("launchctl")
                    .args(["unload", "-w", &plist_path.to_string_lossy()])
                    .status();
                let _ = fs::remove_file(&plist_path);
            }
        }
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("schtasks")
            .args(["/Delete", "/F", "/TN", WIN_TASK_NAME])
            .output();
        return Ok(());
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Ok(())
    }
}
