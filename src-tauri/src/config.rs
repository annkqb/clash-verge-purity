use anyhow::{anyhow, Context, Result};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crate::sensitive;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SourceMode {
    Ippure,
    Ping0,
    Both,
}

impl Default for SourceMode {
    fn default() -> Self {
        Self::Ippure
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SchedulePeriod {
    #[serde(rename = "daily")]
    Daily,
    #[serde(rename = "every_3_days")]
    Every3Days,
    #[serde(rename = "weekly")]
    Weekly,
}

impl Default for SchedulePeriod {
    fn default() -> Self {
        Self::Every3Days
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// 默认仅 IPPure 极速（单球显示），可选 both（IPPure + Ping0 双球）
    pub source: SourceMode,
    /// 定时自动检测开关（默认关；开启后写入系统原生调度器，平时 0 常驻）
    pub schedule_enabled: bool,
    /// 周期：每天 / 每三天 / 每一周
    pub schedule_period: SchedulePeriod,
    /// 执行时间 HH:MM（如 03:50）
    pub schedule_time: String,
    /// 测速时禁止敏感应用联网（默认关；底层始终采用独立端口隔离）
    pub block_sensitive: bool,
    /// 勾选要禁网的敏感服务分组 ID（来自 rules/sensitive-groups.json）
    pub blocked_groups: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            source: SourceMode::Ippure,
            schedule_enabled: false,
            schedule_period: SchedulePeriod::Every3Days,
            schedule_time: "04:00".to_string(),
            block_sensitive: false,
            blocked_groups: sensitive::all_group_ids(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LastReport {
    pub finished_at: String,
    pub finished_hm: String,
    pub duration_secs: u64,
    pub profile_name: String,
    pub total: usize,
    pub residential_native: usize,
    pub residential_broadcast: usize,
    pub datacenter_native: usize,
    pub datacenter_broadcast: usize,
    pub timeout: usize,
}

impl LastReport {
    pub fn notification_title(&self) -> String {
        format!("{} Clash 已检测 IP 纯净度", self.finished_hm)
    }

    pub fn notification_body(&self) -> String {
        format!(
            "{}({})｜🟢住宅原生 {} · 🟡住宅广播 {} · 🟠机房原生 {} · 🔴机房广播 {} · ⚪超时 {}",
            self.profile_name,
            self.total,
            self.residential_native,
            self.residential_broadcast,
            self.datacenter_native,
            self.datacenter_broadcast,
            self.timeout
        )
    }
}

pub fn app_data_dir() -> Result<PathBuf> {
    let base = dirs::config_dir()
        .or_else(dirs::home_dir)
        .context("无法定位本机用户配置目录")?;
    let dir = base.join("clash-verge-purity");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn load_settings() -> AppSettings {
    let Ok(dir) = app_data_dir() else {
        return AppSettings::default();
    };
    let path = dir.join("settings.json");
    let Ok(text) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_settings(settings: &AppSettings) -> Result<()> {
    let dir = app_data_dir()?;
    let path = dir.join("settings.json");
    let json = serde_json::to_string_pretty(settings)?;
    fs::write(path, json)?;
    Ok(())
}

pub fn load_last_report() -> Option<LastReport> {
    let dir = app_data_dir().ok()?;
    let path = dir.join("last_report.json");
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save_last_report(report: &LastReport) -> Result<()> {
    let dir = app_data_dir()?;
    let path = dir.join("last_report.json");
    let json = serde_json::to_string_pretty(report)?;
    fs::write(path, json)?;
    Ok(())
}

/// 按订阅 UID 备份 / 读取节点纯净度标签映射（用于误点「清除标签」后一键恢复）
pub fn save_tag_backup(profile_uid: &str, tag_map: &std::collections::HashMap<String, String>) -> Result<()> {
    if tag_map.is_empty() {
        return Ok(());
    }
    let dir = app_data_dir()?.join("tag_backups");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{profile_uid}.json"));
    let json = serde_json::to_string_pretty(tag_map)?;
    fs::write(path, json)?;
    Ok(())
}

pub fn load_tag_backup(profile_uid: &str) -> Option<std::collections::HashMap<String, String>> {
    let dir = app_data_dir().ok()?.join("tag_backups");
    let path = dir.join(format!("{profile_uid}.json"));
    let text = fs::read_to_string(path).ok()?;
    let map: std::collections::HashMap<String, String> = serde_json::from_str(&text).ok()?;
    if map.is_empty() { None } else { Some(map) }
}

pub fn has_tag_backup(profile_uid: &str) -> bool {
    load_tag_backup(profile_uid).is_some()
}

/// 写入精简诊断日志（自动控制体积不超过 ~512 KB）
pub fn append_log(message: &str) {
    let Ok(dir) = app_data_dir() else {
        return;
    };
    let path = dir.join("app.log");
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 512 * 1024 {
            let _ = fs::rename(&path, dir.join("app.log.prev"));
        }
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(file, "[{ts}] {message}");
    }
}

/// 跨进程防双开文件锁（防止手动检测与定时任务并发重载 Mihomo）
pub struct RunLockGuard {
    path: PathBuf,
}

impl RunLockGuard {
    pub fn acquire() -> Result<Self> {
        let dir = app_data_dir()?;
        let path = dir.join("running.lock");

        // 清理超过 2 小时的陈旧锁（例如极端断电残留）
        if let Ok(meta) = fs::metadata(&path) {
            if let Ok(modified) = meta.modified() {
                if SystemTime::now()
                    .duration_since(modified)
                    .unwrap_or(Duration::ZERO)
                    > Duration::from_secs(7200)
                {
                    let _ = fs::remove_file(&path);
                }
            }
        }

        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                let _ = writeln!(f, "pid={}", std::process::id());
                Ok(Self { path })
            }
            Err(_) => Err(anyhow!("已有检测任务正在运行中，请等待其完成")),
        }
    }
}

impl Drop for RunLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_json_serialization() {
        let s = AppSettings::default();
        let val = serde_json::to_value(&s).unwrap();
        assert_eq!(val["source"], "ippure");
        assert_eq!(val["schedule_period"], "every_3_days");
        assert_eq!(val["block_sensitive"], false);
    }
}
