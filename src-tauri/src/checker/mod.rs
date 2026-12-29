pub mod country;
pub mod format;
pub mod ippure;
pub mod ping0;

use anyhow::{anyhow, Result};
use chrono::Local;
use serde::Serialize;
use serde_yaml::Value;
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::checker::format::{format_node_tag, strip_tag, ReportBucket};
use crate::config::{
    append_log, load_tag_backup, save_last_report, save_profile_check_meta, save_tag_backup,
    set_profile_check_tags_active, AppSettings, LastReport, ProfileCheckMeta, RunLockGuard,
    SourceMode,
};
use crate::mihomo::{pick_free_local_port, MihomoClient};
use crate::sensitive;
use crate::verge::{
    build_isolated_test_yaml, discover_profile_context, read_existing_extend_script_tags,
    update_runtime_yaml, write_extend_script, EXT_PROXY_PREFIX, TEST_GROUP_NAME,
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

/// 清除指定订阅（或当前订阅）的纯净度标签；清除前自动把已有标签备份到本地，支持一键恢复
pub async fn clear_all_tags(target_uid: Option<&str>) -> Result<String> {
    let _lock = RunLockGuard::acquire()?;
    let ctx = discover_profile_context(target_uid)?;

    // 清除前先自动留档，防止误点无法复原
    if let Some(existing) = read_existing_extend_script_tags(ctx.script_file.as_deref()) {
        let _ = save_tag_backup(&ctx.profile_uid, &existing);
    }

    let empty = HashMap::new();
    write_extend_script(ctx.script_file.as_deref(), &empty)?;
    let _ = set_profile_check_tags_active(&ctx.profile_uid, false);

    if ctx.is_active {
        let client = MihomoClient::new(&ctx.api_url, &ctx.secret)?;
        let (prev_mode, prev_selections) = client.snapshot_selections().await?;
        let (clean_yaml, rename_map) = update_runtime_yaml(&ctx.runtime_yaml, &empty)?;
        client.reload_payload(&clean_yaml).await?;
        tokio::time::sleep(Duration::from_millis(400)).await;
        restore_selections(&client, &prev_mode, &prev_selections, &rename_map).await;
    }

    append_log(&format!("已清除 {} 的全部纯净度标签（已保留本地恢复备份）", ctx.profile_name));
    Ok(format!("已清除「{}」的标签，可随时点「恢复标签」复原", ctx.profile_name))
}

/// 从本地备份秒级恢复指定订阅（或当前订阅）上次测好的纯净度标签，无需重新测速
pub async fn restore_saved_tags(target_uid: Option<&str>) -> Result<String> {
    let _lock = RunLockGuard::acquire()?;
    let ctx = discover_profile_context(target_uid)?;
    let tag_map = load_tag_backup(&ctx.profile_uid)
        .ok_or_else(|| anyhow!("订阅「{}」暂无本地可恢复的标签备份", ctx.profile_name))?;

    write_extend_script(ctx.script_file.as_deref(), &tag_map)?;
    let _ = set_profile_check_tags_active(&ctx.profile_uid, true);

    if ctx.is_active {
        let client = MihomoClient::new(&ctx.api_url, &ctx.secret)?;
        let (prev_mode, prev_selections) = client.snapshot_selections().await?;
        let (restored_yaml, rename_map) = update_runtime_yaml(&ctx.runtime_yaml, &tag_map)?;
        client.reload_payload(&restored_yaml).await?;
        tokio::time::sleep(Duration::from_millis(400)).await;
        restore_selections(&client, &prev_mode, &prev_selections, &rename_map).await;
    }

    append_log(&format!(
        "已从本地备份恢复 {} 的 {} 条节点标签",
        ctx.profile_name,
        tag_map.len()
    ));
    if ctx.is_active {
        Ok(format!(
            "已恢复「{}」的 {} 条节点标签并同步到 Clash Verge",
            ctx.profile_name,
            tag_map.len()
        ))
    } else {
        Ok(format!(
            "已恢复「{}」的 {} 条节点标签（在 Clash 切换到该订阅时即生效）",
            ctx.profile_name,
            tag_map.len()
        ))
    }
}

/// 全量隔离测速并自动同步进 Clash Verge Rev（支持直接测任意非当前激活的 B 订阅，零影响正在上网的 A 订阅）
pub async fn run_full_check<F>(
    settings: &AppSettings,
    target_uid: Option<&str>,
    is_scheduled: bool,
    cancel_flag: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<LastReport>
where
    F: FnMut(ProgressEvent),
{
    let _lock = RunLockGuard::acquire()?;
    let started = Instant::now();
    let ctx = discover_profile_context(target_uid)?;
    let client = MihomoClient::new(&ctx.api_url, &ctx.secret)?;

    let (prev_mode, prev_selections) = client.snapshot_selections().await?;
    let original_runtime_text = fs::read_to_string(&ctx.runtime_yaml)?;

    let raw_profile_text = fs::read_to_string(&ctx.profile_file)?;
    let raw_doc: Value = serde_yaml::from_str(&raw_profile_text)?;
    let raw_proxies = raw_doc
        .get("proxies")
        .and_then(|v| v.as_sequence())
        .ok_or_else(|| anyhow!("订阅「{}」未找到任何 proxies 节点", ctx.profile_name))?;

    // 区分：测试当前激活订阅 A（复用运行态节点） vs 测试其他订阅 B（临时带前缀注入内存，不影响 A 上网）
    let mut targets: Vec<(String, String)> = Vec::new();
    let mut extra_proxies: Vec<Value> = Vec::new();

    if ctx.is_active {
        let live_proxies = client.get_proxies().await?;
        let mut base_to_live: HashMap<String, String> = HashMap::new();
        for live_name in live_proxies.keys() {
            base_to_live.insert(strip_tag(live_name), live_name.clone());
        }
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
    } else {
        for (i, p) in raw_proxies.iter().enumerate() {
            let Some(raw_name) = p.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let base = strip_tag(raw_name);
            if SKIP_KEYWORDS.iter().any(|kw| base.contains(kw)) {
                continue;
            }
            let temp_name = format!("{EXT_PROXY_PREFIX}{i}_{base}");
            let mut cloned = p.clone();
            if let Some(m) = cloned.as_mapping_mut() {
                m.insert(Value::String("name".to_string()), Value::String(temp_name.clone()));
                extra_proxies.push(cloned);
                targets.push((base, temp_name));
            }
        }
    }

    if targets.is_empty() {
        return Err(anyhow!("订阅「{}」没有可检测的代理节点", ctx.profile_name));
    }

    let total = targets.len();
    append_log(&format!(
        "开始检测: 订阅={}(active={}), 节点={}, 模式={:?}, 敏感禁网={}",
        ctx.profile_name, ctx.is_active, total, settings.source, settings.block_sensitive
    ));

    let inline_reject_rules = if settings.block_sensitive && !settings.blocked_groups.is_empty() {
        let main_proxy = format!("http://127.0.0.1:{}", ctx.mixed_port);
        let rules = sensitive::resolve_inline_reject_rules(
            &settings.blocked_groups,
            Some(&main_proxy),
            Arc::clone(&cancel_flag),
            |done_r, total_r| {
                on_progress(ProgressEvent {
                    done: 0,
                    total,
                    current_node: format!("正在并发缓存防风控规则 ({done_r}/{total_r})..."),
                    last_tag: String::new(),
                    stage: "preparing".to_string(),
                });
            },
        )
        .await;
        if cancel_flag.load(Ordering::Relaxed) {
            append_log("在缓存敏感服务规则阶段被手动取消，未改动 Clash 配置");
            return Err(anyhow!("已取消检测"));
        }
        append_log(&format!("已加载 {} 条内联敏感服务 REJECT 规则", rules.len()));
        rules
    } else {
        Vec::new()
    };

    let test_node_names: Vec<String> = targets.iter().map(|(_, live)| live.clone()).collect();
    let temp_port = pick_free_local_port()?;
    let proxy_url = format!("http://127.0.0.1:{temp_port}");

    on_progress(ProgressEvent {
        done: 0,
        total,
        current_node: "正在初始化隔离测速通道...".to_string(),
        last_tag: String::new(),
        stage: "preparing".to_string(),
    });

    let isolated_yaml = build_isolated_test_yaml(
        &original_runtime_text,
        &test_node_names,
        &extra_proxies,
        temp_port,
        &inline_reject_rules,
    )?;

    client.reload_payload(&isolated_yaml).await?;
    if !inline_reject_rules.is_empty() {
        let _ = client.close_all_connections().await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;

    let identity_map = HashMap::new();
    restore_selections(&client, &prev_mode, &prev_selections, &identity_map).await;

    let mut tag_map: HashMap<String, String> = HashMap::new();
    let mut counts = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut cf_blocked_count = 0usize;
    let mut tested = 0usize;

    for (idx, (base_name, live_name)) in targets.iter().enumerate() {
        if cancel_flag.load(Ordering::Relaxed) {
            append_log(&format!("检测在 {idx}/{total} 处被中断，开始还原配置"));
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
                let ip_r = ippure::check_ippure(&proxy_url, 8).await;
                (Some(ip_r), None)
            }
            SourceMode::Ping0 => {
                let p0_r = ping0::check_ping0(&proxy_url, 8).await;
                (None, Some(p0_r))
            }
            SourceMode::Both => {
                let (ip_r, p0_r) = tokio::join!(
                    ippure::check_ippure(&proxy_url, 8),
                    ping0::check_ping0(&proxy_url, 8),
                );
                (Some(ip_r), Some(p0_r))
            }
        };

        let (tag, bucket) = format_node_tag(
            base_name,
            &settings.source,
            ip_res.as_ref(),
            p0_res.as_ref(),
        );
        match bucket {
            ReportBucket::ResidentialNative => counts.0 += 1,
            ReportBucket::ResidentialBroadcast => counts.1 += 1,
            ReportBucket::DatacenterNative => counts.2 += 1,
            ReportBucket::DatacenterBroadcast => counts.3 += 1,
            ReportBucket::Timeout => {
                counts.4 += 1;
                let ip_cf = ip_res
                    .as_ref()
                    .and_then(|r| r.error.as_deref())
                    .map(|e| e.contains("Cloudflare"))
                    .unwrap_or(false);
                let p0_cf = p0_res
                    .as_ref()
                    .and_then(|r| r.error.as_deref())
                    .map(|e| e.contains("Cloudflare"))
                    .unwrap_or(false);
                if ip_cf || p0_cf {
                    cf_blocked_count += 1;
                }
            }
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

    let now = Local::now();
    let finished_at = now.format("%Y-%m-%d %H:%M").to_string();
    let finished_hm = now.format("%H:%M").to_string();

    if tested > 0 {
        let _ = save_tag_backup(&ctx.profile_uid, &tag_map);
        let _ = save_profile_check_meta(
            &ctx.profile_uid,
            ProfileCheckMeta {
                checked_at: finished_at.clone(),
                checked_hm: finished_hm.clone(),
                is_scheduled,
                tags_active: true,
            },
        );
        write_extend_script(ctx.script_file.as_deref(), &tag_map)?;
        if ctx.is_active {
            let (clean_yaml, rename_map) = update_runtime_yaml(&ctx.runtime_yaml, &tag_map)?;
            client.reload_payload(&clean_yaml).await?;
            tokio::time::sleep(Duration::from_millis(450)).await;
            restore_selections(&client, &prev_mode, &prev_selections, &rename_map).await;
        } else {
            // 测试的是其他订阅 B：只需无痕还原正在上网的 A 订阅运行配置
            let _ = client.reload_payload(&original_runtime_text).await;
            tokio::time::sleep(Duration::from_millis(400)).await;
            restore_selections(&client, &prev_mode, &prev_selections, &identity_map).await;
        }
    } else {
        let _ = client.reload_payload(&original_runtime_text).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        restore_selections(&client, &prev_mode, &prev_selections, &identity_map).await;
    }

    let report = LastReport {
        finished_at,
        finished_hm,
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
        if cf_blocked_count > 0 {
            append_log(&format!(
                "检测完成: {}（其中 {} 个超时节点触发了测速站 Cloudflare 盾拦截，不代表节点不能用）",
                report.notification_body(),
                cf_blocked_count
            ));
        } else {
            append_log(&format!("检测完成: {}", report.notification_body()));
        }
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
        let (tag, bucket) = format_node_tag("🇭🇰 香港 14 家宽", &SourceMode::Ippure, Some(&ip), None);
        assert_eq!(tag, " |✓|🔵4|🟢住宅原生");
        assert_eq!(bucket, ReportBucket::ResidentialNative);
        assert_eq!(strip_tag(&format!("🇭🇰 香港 14 家宽{tag}")), "🇭🇰 香港 14 家宽");
    }

    #[test]
    fn test_single_ball_ping0_only_mode() {
        let p0 = SourceCheckResult {
            success: true,
            ip: Some("1.2.3.4".into()),
            country_code: Some("JP".into()),
            score: Some(18.0),
            is_residential: Some(true),
            is_broadcast: Some(false),
            error: None,
        };
        let (tag, bucket) = format_node_tag("🇯🇵 日本 08 家宽", &SourceMode::Ping0, None, Some(&p0));
        assert_eq!(tag, " |✓|🟢18|🟢住宅原生");
        assert_eq!(bucket, ReportBucket::ResidentialNative);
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
        let (tag, bucket) = format_node_tag("🇦🇶 南极洲", &SourceMode::Both, Some(&ip), Some(&p0));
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
        let (tag, bucket) = format_node_tag("🇨🇳 台湾 06 家宽", &SourceMode::Ippure, Some(&ip), None);
        assert_eq!(tag, " |✓|🟢26|🟡注册养号");
        assert_eq!(bucket, ReportBucket::ResidentialBroadcast);
    }

    #[test]
    fn test_timeout_and_legacy_strip() {
        let ip = SourceCheckResult::default();
        let (tag, bucket) = format_node_tag("🇨🇦 加拿大 01 家宽", &SourceMode::Ippure, Some(&ip), None);
        assert_eq!(tag, " |?|⚪✕|⚪超时");
        assert_eq!(bucket, ReportBucket::Timeout);
        assert_eq!(
            strip_tag("🇭🇰 香港 14 家宽【Ping0 10%｜IPPure 4%】"),
            "🇭🇰 香港 14 家宽"
        );
    }
}
