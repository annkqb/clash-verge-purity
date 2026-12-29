use reqwest::{Client, Proxy};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::time::{Duration, SystemTime};

use crate::config::{app_data_dir, append_log};

const SENSITIVE_JSON: &str = include_str!("../../rules/sensitive-groups.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensitiveGroup {
    pub id: String,
    pub name: String,
    pub category: String,
    pub inline_rules: Vec<String>,
    pub remote_rules: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct SensitiveConfigFile {
    groups: Vec<SensitiveGroup>,
}

pub fn list_groups() -> Vec<SensitiveGroup> {
    serde_json::from_str::<SensitiveConfigFile>(SENSITIVE_JSON)
        .map(|c| c.groups)
        .unwrap_or_default()
}

pub fn all_group_ids() -> Vec<String> {
    list_groups().into_iter().map(|g| g.id).collect()
}

/// 将单条 classical 规则标准化为 Mihomo 内联 REJECT 规则（忽略注释与不支持的规则类型）
pub fn normalize_rule_to_reject(raw_line: &str) -> Option<String> {
    let line = raw_line.trim();
    if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with("//") {
        return None;
    }

    // 处理 Loon 风格的复合规则 AND/OR/NOT
    if line.starts_with("AND,") || line.starts_with("OR,") || line.starts_with("NOT,") {
        let normalized = line.replace("(PROTOCOL,TCP)", "(NETWORK,TCP)");
        if normalized.ends_with(",REJECT") {
            return Some(normalized);
        }
        return Some(format!("{normalized},REJECT"));
    }

    let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
    if parts.len() < 2 {
        return None;
    }

    let kind = parts[0].to_uppercase();
    let value = parts[1];
    if value.is_empty() {
        return None;
    }

    let supported = matches!(
        kind.as_str(),
        "DOMAIN"
            | "DOMAIN-SUFFIX"
            | "DOMAIN-KEYWORD"
            | "DOMAIN-WILDCARD"
            | "DOMAIN-REGEX"
            | "IP-CIDR"
            | "IP-CIDR6"
            | "IP-ASN"
            | "PROCESS-NAME"
    );
    if !supported {
        return None;
    }

    let has_no_resolve = parts
        .iter()
        .skip(2)
        .any(|p| p.eq_ignore_ascii_case("no-resolve"));
    if has_no_resolve && (kind == "IP-CIDR" || kind == "IP-CIDR6" || kind == "IP-ASN") {
        Some(format!("{kind},{value},REJECT,no-resolve"))
    } else {
        Some(format!("{kind},{value},REJECT"))
    }
}

async fn fetch_or_load_cached_ruleset(
    cache_key: &str,
    url: &str,
    proxy_url: Option<&str>,
) -> Option<String> {
    let cache_dir = app_data_dir().ok()?.join("ruleset_cache");
    let _ = fs::create_dir_all(&cache_dir);
    let cache_path = cache_dir.join(format!("{cache_key}.list"));

    // 24 小时内命中本地缓存，直接秒读，零网络耗时
    if let Ok(meta) = fs::metadata(&cache_path) {
        if let Ok(modified) = meta.modified() {
            if SystemTime::now()
                .duration_since(modified)
                .unwrap_or(Duration::MAX)
                < Duration::from_secs(86400)
            {
                if let Ok(text) = fs::read_to_string(&cache_path) {
                    if !text.trim().is_empty() {
                        return Some(text);
                    }
                }
            }
        }
    }

    // 优先走本机 Clash 代理拉取 GitHub 规则集，失败则回退直连
    let mut attempts: Vec<Option<&str>> = Vec::new();
    if let Some(p) = proxy_url {
        attempts.push(Some(p));
    }
    attempts.push(None);

    for p in attempts {
        let mut builder = Client::builder()
            .timeout(Duration::from_secs(8))
            .user_agent("clash-verge-purity/0.1");
        if let Some(proxy_str) = p {
            if let Ok(prx) = Proxy::all(proxy_str) {
                builder = builder.proxy(prx);
            }
        } else {
            builder = builder.no_proxy();
        }
        if let Ok(client) = builder.build() {
            if let Ok(resp) = client.get(url).send().await {
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        if !text.trim().is_empty() {
                            let _ = fs::write(&cache_path, &text);
                            return Some(text);
                        }
                    }
                }
            }
        }
    }

    // 拉取失败时降级复用旧缓存（哪怕超过 24 小时）
    if let Ok(text) = fs::read_to_string(&cache_path) {
        if !text.trim().is_empty() {
            append_log(&format!("规则集拉取失败，已复用本地旧缓存: {cache_key}"));
            return Some(text);
        }
    }
    append_log(&format!("警告：规则集拉取失败且无本地缓存: {url}"));
    None
}

/// 预先拉取/读取缓存并展开为纯内存内联 Mihomo REJECT 规则（彻底避免 SAFE_PATHS 与重载超时）
pub async fn resolve_inline_reject_rules(
    selected_ids: &[String],
    clash_proxy_url: Option<&str>,
) -> Vec<String> {
    let selected: HashSet<&str> = selected_ids.iter().map(|s| s.as_str()).collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();

    for group in list_groups() {
        if !selected.contains(group.id.as_str()) {
            continue;
        }
        for raw_rule in &group.inline_rules {
            if let Some(r) = normalize_rule_to_reject(raw_rule) {
                if seen.insert(r.clone()) {
                    out.push(r);
                }
            }
        }
        for (idx, url) in group.remote_rules.iter().enumerate() {
            let safe_id: String = group
                .id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '_'
                    }
                })
                .collect();
            let key = format!("{safe_id}_{idx}");
            if let Some(text) = fetch_or_load_cached_ruleset(&key, url, clash_proxy_url).await {
                for line in text.lines() {
                    if let Some(r) = normalize_rule_to_reject(line) {
                        if seen.insert(r.clone()) {
                            out.push(r);
                        }
                    }
                }
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_rules() {
        assert_eq!(
            normalize_rule_to_reject("DOMAIN-SUFFIX,openai.com"),
            Some("DOMAIN-SUFFIX,openai.com,REJECT".to_string())
        );
        assert_eq!(
            normalize_rule_to_reject("IP-CIDR,1.2.3.0/24,no-resolve"),
            Some("IP-CIDR,1.2.3.0/24,REJECT,no-resolve".to_string())
        );
        assert_eq!(
            normalize_rule_to_reject("AND,((DOMAIN,youtubei-att.googleapis.com),(PROTOCOL,TCP))"),
            Some("AND,((DOMAIN,youtubei-att.googleapis.com),(NETWORK,TCP)),REJECT".to_string())
        );
        assert_eq!(normalize_rule_to_reject("# comment"), None);
        assert_eq!(normalize_rule_to_reject("USER-AGENT,Instagram*"), None);
    }
}
