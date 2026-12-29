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

#[cfg(target_os = "windows")]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// 生成支持“休眠唤醒补跑（StartWhenAvailable）”与“电池模式照常运行”的 Windows Task Scheduler XML
#[cfg(any(target_os = "windows", test))]
pub fn build_windows_task_xml(exe_str: &str, period: &SchedulePeriod, hour: u32, minute: u32) -> String {
    let start_boundary = format!("2026-01-01T{hour:02}:{minute:02}:00");
    let schedule_block = match period {
        SchedulePeriod::Daily => {
            "<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>".to_string()
        }
        SchedulePeriod::Every3Days => {
            "<ScheduleByDay><DaysInterval>3</DaysInterval></ScheduleByDay>".to_string()
        }
        SchedulePeriod::Weekly => {
            "<ScheduleByWeek><DaysOfWeek><Monday /></DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek>".to_string()
        }
    };

    #[cfg(target_os = "windows")]
    let escaped_exe = xml_escape(exe_str);
    #[cfg(not(target_os = "windows"))]
    let escaped_exe = exe_str
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Clash Verge Purity scheduled IP purity check</Description>
  </RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>{start_boundary}</StartBoundary>
      <Enabled>true</Enabled>
      {schedule_block}
    </CalendarTrigger>
  </Triggers>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>true</RunOnlyIfNetworkAvailable>
    <Enabled>true</Enabled>
    <Hidden>true</Hidden>
    <ExecutionTimeLimit>PT1H</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{escaped_exe}</Command>
      <Arguments>--scheduled</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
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
        if exe_str.starts_with("/Volumes/") {
            return Err(anyhow!(
                "请先将 Clash Verge Purity 拖入「应用程序（Applications）」文件夹后再开启定时任务"
            ));
        }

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
        let xml = build_windows_task_xml(&exe_str, &settings.schedule_period, hour, minute);
        let xml_path = crate::config::app_data_dir()?.join("schedule_task.xml");
        // Windows schtasks /XML 偏好 UTF-16LE 带 BOM，最兼容中文路径
        let mut utf16_bytes = vec![0xFFu8, 0xFEu8];
        for unit in xml.encode_utf16() {
            utf16_bytes.extend_from_slice(&unit.to_le_bytes());
        }
        fs::write(&xml_path, utf16_bytes)?;

        let output = Command::new("schtasks")
            .args([
                "/Create",
                "/F",
                "/TN",
                WIN_TASK_NAME,
                "/XML",
                &xml_path.to_string_lossy(),
            ])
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_windows_task_xml_has_wake_and_battery_flags() {
        let xml = build_windows_task_xml(
            r"C:\Program Files\Clash Verge Purity\clash-verge-purity.exe",
            &SchedulePeriod::Every3Days,
            3,
            50,
        );
        assert!(xml.contains("<StartWhenAvailable>true</StartWhenAvailable>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<DaysInterval>3</DaysInterval>"));
        assert!(xml.contains("2026-01-01T03:50:00"));
        assert!(xml.contains("<Arguments>--scheduled</Arguments>"));
    }
}
