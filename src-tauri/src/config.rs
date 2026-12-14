use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::sensitive;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SourceMode {
    Ippure,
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
            schedule_time: "03:50".to_string(),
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
