use anyhow::{anyhow, Context, Result};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileCheckMeta {
    pub checked_at: String,
    pub checked_hm: String,
    pub is_scheduled: bool,
    #[serde(default = "default_true")]
    pub tags_active: bool,
}

fn default_true() -> bool {
    true
}

pub fn load_all_profile_check_meta() -> std::collections::HashMap<String, ProfileCheckMeta> {
    let Ok(dir) = app_data_dir() else {
        return std::collections::HashMap::new();
    };
    let path = dir.join("profile_checks.json");
    let Ok(text) = fs::read_to_string(path) else {
        return std::collections::HashMap::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_profile_check_meta(profile_uid: &str, meta: ProfileCheckMeta) -> Result<()> {
    let dir = app_data_dir()?;
    let path = dir.join("profile_checks.json");
    let mut all = load_all_profile_check_meta();
    all.insert(profile_uid.to_string(), meta);
    let json = serde_json::to_string_pretty(&all)?;
    fs::write(path, json)?;
    Ok(())
}

pub fn set_profile_check_tags_active(profile_uid: &str, active: bool) -> Result<()> {
    let dir = app_data_dir()?;
    let path = dir.join("profile_checks.json");
    let mut all = load_all_profile_check_meta();
    if let Some(entry) = all.get_mut(profile_uid) {
        entry.tags_active = active;
        let json = serde_json::to_string_pretty(&all)?;
        fs::write(path, json)?;
    }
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

/// 跨进程防双开文件锁（采用操作系统内核级独占锁：Windows LockFileEx / macOS flock）
/// 即使进程崩溃或被强制结束，操作系统也会在 0 毫秒内自动释放锁，彻底杜绝残留 running.lock 卡死
pub struct RunLockGuard {
    _file: File,
}

impl RunLockGuard {
    pub fn acquire() -> Result<Self> {
        let dir = app_data_dir()?;
        Self::acquire_in(&dir)
    }

    pub fn acquire_in(dir: &std::path::Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join("running.lock");
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&path)
            .with_context(|| format!("无法打开任务锁文件: {}", path.display()))?;

        match file.try_lock() {
            Ok(()) => {
                let _ = file.set_len(0);
                let _ = file.seek(SeekFrom::Start(0));
                let _ = writeln!(file, "pid={}", std::process::id());
                let _ = file.flush();
                Ok(Self { _file: file })
            }
            Err(TryLockError::WouldBlock) => {
                Err(anyhow!("已有检测任务正在运行中，请等待其完成"))
            }
            Err(TryLockError::Error(e)) => {
                Err(anyhow!("获取任务锁失败: {e}"))
            }
        }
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

    #[test]
    fn test_run_lock_guard_acquires_blocks_and_releases() {
        let tmp = std::env::temp_dir().join(format!("purity_lock_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        {
            let _g1 = RunLockGuard::acquire_in(&tmp).expect("first lock should succeed");
            let g2 = RunLockGuard::acquire_in(&tmp);
            assert!(g2.is_err(), "second lock while held should fail");
        }
        // 释放后应立即可以重新获取，不留死锁
        let _g3 = RunLockGuard::acquire_in(&tmp).expect("re-acquire after drop should succeed");
        drop(_g3);
        let _ = fs::remove_dir_all(&tmp);
    }
}
