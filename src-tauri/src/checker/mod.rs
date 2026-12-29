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
use crate::config::{append_log, save_last_report, AppSettings, LastReport, RunLockGuard, SourceMode};
use crate::mihomo::{pick_free_local_port, MihomoClient};
use crate::sensitive;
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
    let _lock = RunLockGuard::acquire()?;
    let ctx = discover_context()?;
    let client = MihomoClient::new(&ctx.api_url, &ctx.secret)?;
    let (prev_mode, prev_selections) = client.snapshot_selections().await?;

    let empty = HashMap::new();
    write_extend_script(ctx.script_file.as_deref(), &empty)?;
    let (clean_yaml, rename_map) = update_runtime_yaml(&ctx.runtime_yaml, &empty)?;
    client.reload_payload(&clean_yaml).await?;
    tokio::time::sleep(Duration::from_millis(400)).await;
    restore_selections(&client, &prev_mode, &prev_selections, &rename_map).await;

    append_log(&format!("已清除 {} 的全部纯净度标签", ctx.profile_name));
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
    let _lock = RunLockGuard::acquire()?;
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
    append_log(&format!(
        "开始检测: 订阅={}, 节点={}, 模式={:?}, 敏感禁网={}",
        ctx.profile_name, total, settings.source, settings.block_sensitive
    ));

    // 若启用敏感服务禁网，先通过本机 Clash 代理并发拉取/缓存规则（冷启动 3-5 秒，支持实时进度与立即中断）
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

    // 加载隔离测试配置（保持 rule 模式、挂载独立端口 listener，可选注入内联 REJECT 规则）
    let isolated_yaml = build_isolated_test_yaml(
        &original_runtime_text,
        &live_node_list,
        temp_port,
        &inline_reject_rules,
    )?;

    client.reload_payload(&isolated_yaml).await?;
    if !inline_reject_rules.is_empty() {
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
        append_log(&format!("检测完成: {}", report.notification_body()));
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

    /// 真机抽样冒烟测试（默认忽略，手动用 `cargo test smoke_live -- --ignored --nocapture` 执行）
    /// 验证：独立测速端口隔离 + rule 模式不切全局 + IPPure / Ping0 真实请求，测完无痕还原不改现有标签
    #[tokio::test]
    #[ignore]
    async fn smoke_live_isolated_listener() {
        use crate::mihomo::{pick_free_local_port, MihomoClient};
        use crate::verge::{build_isolated_test_yaml, discover_context, TEST_GROUP_NAME};

        let ctx = discover_context().expect("Clash Verge Rev context");
        let client = MihomoClient::new(&ctx.api_url, &ctx.secret).expect("client");
        let (prev_mode, prev_sel) = client.snapshot_selections().await.expect("snapshot");
        let orig_yaml = std::fs::read_to_string(&ctx.runtime_yaml).expect("read runtime yaml");

        let live_proxies = client.get_proxies().await.expect("proxies");
        let sample_nodes: Vec<String> = live_proxies
            .iter()
            .filter(|(_, v)| {
                !matches!(
                    v.get("type").and_then(|t| t.as_str()),
                    Some("Selector" | "URLTest" | "Fallback" | "LoadBalance" | "Direct" | "Reject" | "Compatible" | "Pass" | "RejectDrop")
                )
            })
            .map(|(k, _)| k.clone())
            .filter(|k| k.contains("家宽") || k.contains("香港 01"))
            .take(3)
            .collect();
        assert!(!sample_nodes.is_empty(), "need sample nodes");

        let temp_port = pick_free_local_port().expect("free port");
        let isolated = build_isolated_test_yaml(&orig_yaml, &sample_nodes, temp_port, &[])
            .expect("build isolated yaml");

        client.reload_payload(&isolated).await.expect("reload isolated");
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;

        let mode_during = client.get_config().await.expect("cfg").get("mode").and_then(|v| v.as_str()).unwrap_or("").to_string();
        println!("Mode during isolated test: {mode_during} (temp_port={temp_port})");
        assert_eq!(mode_during, "rule", "must stay in rule mode!");

        let proxy_url = format!("http://127.0.0.1:{temp_port}");
        let mut ippure_ok = 0usize;
        for node in &sample_nodes {
            client.switch_proxy(TEST_GROUP_NAME, node).await.expect("switch");
            tokio::time::sleep(std::time::Duration::from_millis(450)).await;
            let (ip_r, p0_r) = tokio::join!(
                super::ippure::check_ippure(&proxy_url, 7),
                super::ping0::check_ping0(&proxy_url, 6),
            );
            let base = strip_tag(node);
            let (tag_single, _) = format_node_tag(&base, &SourceMode::Ippure, &ip_r, None);
            let (tag_both, _) = format_node_tag(&base, &SourceMode::Both, &ip_r, Some(&p0_r));
            println!("  NODE: {base}");
            println!("    ippure: ok={} score={:?} cc={:?} res={:?} brd={:?} err={:?}", ip_r.success, ip_r.score, ip_r.country_code, ip_r.is_residential, ip_r.is_broadcast, ip_r.error);
            println!("    ping0 : ok={} score={:?} err={:?}", p0_r.success, p0_r.score, p0_r.error);
            println!("    single: {base}{tag_single}");
            println!("    both  : {base}{tag_both}");
            if ip_r.success {
                ippure_ok += 1;
            }
        }

        // 无痕恢复原始配置与选择
        client.reload_payload(&orig_yaml).await.expect("restore orig");
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        super::restore_selections(&client, &prev_mode, &prev_sel, &std::collections::HashMap::new()).await;
        assert!(ippure_ok >= 1, "expected at least 1 IPPure check to succeed through isolated listener");
    }
}
