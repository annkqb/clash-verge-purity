pub mod country;
pub mod format;
pub mod ippure;
pub mod ping0;

use anyhow::{anyhow, Result};
use chrono::Local;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::checker::format::{format_node_tag, strip_tag, ReportBucket};
use crate::config::{save_last_report, AppSettings, LastReport, SourceMode};
use crate::mihomo::{pick_free_local_port, MihomoClient};
use crate::notify::send_system_notification;
use crate::verge::{
    build_isolated_test_yaml, discover_context, update_runtime_yaml, write_extend_script,
    TEST_GROUP_NAME,
};

const SKIP_KEYWORDS: &[&str] = &[
    "剩余", "重置", "到期", "有效期", "官网", "网址", "更新", "公告", "建议", "套餐", "流量",
];

#[derive(Debug, Clone, Serialize)]
pub struct ProgressEvent {
    pub done: usize,
    pub total: usize,
    pub current_node: String,
    pub last_tag: String,
    pub stage: String,
}

async fn restore_selections(
    client: &MihomoClient,
    prev_mode: &str,
    prev_selections: &HashMap<String, String>,
    rename_map: &HashMap<String, String>,
) {
    let _ = client.set_mode(prev_mode).await;
    let base_to_new: HashMap<String, String> = rename_map
        .values()
        .map(|new_name| (strip_tag(new_name), new_name.clone()))
        .collect();

    for (group, old_now) in prev_selections {
        let target = base_to_new
            .get(&strip_tag(old_now))
            .or_else(|| rename_map.get(old_now))
            .map(|s| s.as_str())
            .unwrap_or(old_now.as_str());
        let _ = client.switch_proxy(group, target).await;
    }
}

/// 一键清除当前订阅的所有纯净度标签并热重载 Clash Verge Rev
pub async fn clear_all_tags() -> Result<String> {
    let ctx = discover_context()?;
    let client = MihomoClient::new(&ctx.api_url, &ctx.secret)?;
    let (prev_mode, prev_selections) = client.snapshot_selections().await?;

    let empty = HashMap::new();
    write_extend_script(ctx.script_file.as_deref(), &empty)?;
    let (clean_yaml, rename_map) = update_runtime_yaml(&ctx.runtime_yaml, &empty)?;
    client.reload_payload(&clean_yaml).await?;
    tokio::time::sleep(Duration::from_millis(400)).await;
    restore_selections(&client, &prev_mode, &prev_selections, &rename_map).await;

    Ok(format!("已恢复 {} 的原始节点名称", ctx.profile_name))
}

/// 全量隔离测速并自动同步进 Clash Verge Rev
pub async fn run_full_check<F>(
    settings: &AppSettings,
    cancel_flag: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<LastReport>
where
    F: FnMut(ProgressEvent),
{
    let started = Instant::now();
    let ctx = discover_context()?;
    let client = MihomoClient::new(&ctx.api_url, &ctx.secret)?;

    let (prev_mode, prev_selections) = client.snapshot_selections().await?;
    let original_runtime_text = fs::read_to_string(&ctx.runtime_yaml)?;

    // 读取原始订阅节点名并映射到当前运行态节点名
    let raw_profile_text = fs::read_to_string(&ctx.profile_file)?;
    let raw_doc: serde_yaml::Value = serde_yaml::from_str(&raw_profile_text)?;
    let raw_proxies = raw_doc
        .get("proxies")
        .and_then(|v| v.as_sequence())
        .ok_or_else(|| anyhow!("当前订阅未找到任何 proxies 节点"))?;

    let live_proxies = client.get_proxies().await?;
    let mut base_to_live: HashMap<String, String> = HashMap::new();
    for live_name in live_proxies.keys() {
        base_to_live.insert(strip_tag(live_name), live_name.clone());
    }

    let mut targets: Vec<(String, String)> = Vec::new();
    for p in raw_proxies {
        let Some(raw_name) = p.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let base = strip_tag(raw_name);
        if SKIP_KEYWORDS.iter().any(|kw| base.contains(kw)) {
            continue;
        }
        if let Some(live_name) = base_to_live.get(&base) {
            targets.push((base, live_name.clone()));
        }
    }

    if targets.is_empty() {
        return Err(anyhow!("当前订阅没有可检测的代理节点"));
    }

    let total = targets.len();
    let live_node_list: Vec<String> = targets.iter().map(|(_, live)| live.clone()).collect();
    let temp_port = pick_free_local_port()?;
    let proxy_url = format!("http://127.0.0.1:{temp_port}");

    on_progress(ProgressEvent {
        done: 0,
        total,
        current_node: "正在初始化隔离测速通道...".to_string(),
        last_tag: String::new(),
        stage: "preparing".to_string(),
    });

    // 加载隔离测试配置（保持 rule 模式、挂载独立端口 listener，可选注入 18 组敏感服务 REJECT）
    let isolated_yaml = build_isolated_test_yaml(
        &original_runtime_text,
        &live_node_list,
        temp_port,
        settings.block_sensitive,
        &settings.blocked_groups,
    )?;

    client.reload_payload(&isolated_yaml).await?;
    if settings.block_sensitive && !settings.blocked_groups.is_empty() {
        let _ = client.close_all_connections().await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;

    // 恢复原本各策略组选择（隔离配置重载后立即还原，保证本机业务全程零漂移）
    let identity_map = HashMap::new();
    restore_selections(&client, &prev_mode, &prev_selections, &identity_map).await;

    let mut tag_map: HashMap<String, String> = HashMap::new();
    let mut counts = (0usize, 0usize, 0usize, 0usize, 0usize); // rn, rb, dn, db, timeout
    let mut tested = 0usize;

    for (idx, (base_name, live_name)) in targets.iter().enumerate() {
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }

        on_progress(ProgressEvent {
            done: idx,
            total,
            current_node: base_name.clone(),
            last_tag: String::new(),
            stage: "checking".to_string(),
        });

        if client.switch_proxy(TEST_GROUP_NAME, live_name).await.is_err() {
            continue;
        }
        tokio::time::sleep(Duration::from_millis(450)).await;

        let (ip_res, p0_res) = match settings.source {
            SourceMode::Ippure => {
                let ip_r = ippure::check_ippure(&proxy_url, 7).await;
                (ip_r, None)
            }
            SourceMode::Both => {
                let (ip_r, p0_r) = tokio::join!(
                    ippure::check_ippure(&proxy_url, 6),
                    ping0::check_ping0(&proxy_url, 6),
                );
                (ip_r, Some(p0_r))
            }
        };

        let (tag, bucket) = format_node_tag(base_name, &settings.source, &ip_res, p0_res.as_ref());
        match bucket {
            ReportBucket::ResidentialNative => counts.0 += 1,
            ReportBucket::ResidentialBroadcast => counts.1 += 1,
            ReportBucket::DatacenterNative => counts.2 += 1,
            ReportBucket::DatacenterBroadcast => counts.3 += 1,
            ReportBucket::Timeout => counts.4 += 1,
        }
        tag_map.insert(base_name.clone(), tag.clone());
        tested += 1;

        on_progress(ProgressEvent {
            done: idx + 1,
            total,
            current_node: base_name.clone(),
            last_tag: tag.trim().to_string(),
            stage: "checking".to_string(),
        });
    }

    on_progress(ProgressEvent {
        done: tested,
        total,
        current_node: "正在同步至 Clash Verge 并恢复配置...".to_string(),
        last_tag: String::new(),
        stage: "syncing".to_string(),
    });

    // 无论是否中断，确保彻底拆除隔离端口与临时 REJECT 规则并写回结果
    if tested > 0 {
        write_extend_script(ctx.script_file.as_deref(), &tag_map)?;
        let (clean_yaml, rename_map) = update_runtime_yaml(&ctx.runtime_yaml, &tag_map)?;
        client.reload_payload(&clean_yaml).await?;
        tokio::time::sleep(Duration::from_millis(450)).await;
        restore_selections(&client, &prev_mode, &prev_selections, &rename_map).await;
    } else {
        // 未测任何节点，直接还原原始配置
        let _ = client.reload_payload(&original_runtime_text).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        restore_selections(&client, &prev_mode, &prev_selections, &identity_map).await;
    }

    let now = Local::now();
    let report = LastReport {
        finished_at: now.format("%Y-%m-%d %H:%M").to_string(),
        finished_hm: now.format("%H:%M").to_string(),
        duration_secs: started.elapsed().as_secs(),
        profile_name: ctx.profile_name,
        total: tested,
        residential_native: counts.0,
        residential_broadcast: counts.1,
        datacenter_native: counts.2,
        datacenter_broadcast: counts.3,
        timeout: counts.4,
    };

    if tested > 0 {
        let _ = save_last_report(&report);
        send_system_notification(&report.notification_title(), &report.notification_body());
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::format::{format_node_tag, strip_tag, ReportBucket, SourceCheckResult};
    use crate::config::SourceMode;

    #[test]
    fn test_single_ball_ippure_mode() {
        let ip = SourceCheckResult {
            success: true,
            ip: Some("1.2.3.4".into()),
            country_code: Some("HK".into()),
            score: Some(4.0),
            is_residential: Some(true),
            is_broadcast: Some(false),
            error: None,
        };
        let (tag, bucket) = format_node_tag("🇭🇰 香港 14 家宽", &SourceMode::Ippure, &ip, None);
        assert_eq!(tag, " |✓|🔵4|🟢住宅原生");
        assert_eq!(bucket, ReportBucket::ResidentialNative);
        assert_eq!(strip_tag(&format!("🇭🇰 香港 14 家宽{tag}")), "🇭🇰 香港 14 家宽");
    }

    #[test]
    fn test_dual_ball_and_mismatch_chinese_country() {
        let ip = SourceCheckResult {
            success: true,
            ip: Some("1.2.3.4".into()),
            country_code: Some("US".into()),
            score: Some(61.0),
            is_residential: Some(false),
            is_broadcast: Some(false),
            error: None,
        };
        let p0 = SourceCheckResult::default();
        let (tag, bucket) = format_node_tag("🇦🇶 南极洲", &SourceMode::Both, &ip, Some(&p0));
        assert_eq!(tag, " |美国|🟠61 ⚪✕|🟠只流媒体");
        assert_eq!(bucket, ReportBucket::DatacenterNative);
        assert_eq!(strip_tag(&format!("🇦🇶 南极洲{tag}")), "🇦🇶 南极洲");
    }

    #[test]
    fn test_taiwan_override_and_broadcast_scene() {
        let ip = SourceCheckResult {
            success: true,
            ip: Some("5.6.7.8".into()),
            country_code: Some("TW".into()),
            score: Some(26.0),
            is_residential: Some(true),
            is_broadcast: Some(true),
            error: None,
        };
        let (tag, bucket) = format_node_tag("🇨🇳 台湾 06 家宽", &SourceMode::Ippure, &ip, None);
        assert_eq!(tag, " |✓|🟢26|🟡注册养号");
        assert_eq!(bucket, ReportBucket::ResidentialBroadcast);
    }

    #[test]
    fn test_timeout_and_legacy_strip() {
        let ip = SourceCheckResult::default();
        let (tag, bucket) = format_node_tag("🇨🇦 加拿大 01 家宽", &SourceMode::Ippure, &ip, None);
        assert_eq!(tag, " |?|⚪✕|⚪超时");
        assert_eq!(bucket, ReportBucket::Timeout);
        assert_eq!(
            strip_tag("🇭🇰 香港 14 家宽【Ping0 10%｜IPPure 4%】"),
            "🇭🇰 香港 14 家宽"
        );
    }
}
