use regex::Regex;
use reqwest::{Client, Proxy};
use std::sync::OnceLock;
use std::time::Duration;

use crate::checker::country::infer_expected_country_code;
use crate::checker::format::SourceCheckResult;

fn re_loc() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?s)<div class="line line-loc">.*?<div class="content"[^>]*>(.*?)</div>"#)
            .unwrap()
    })
}

fn re_html_tags() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap())
}

fn re_ip() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"window\.ip\s*=\s*'([^']+)'").unwrap())
}

fn re_score() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"class="riskitem riskcurrent"[^>]*><span class="value">(\d+)%</span>"#)
            .unwrap()
    })
}

fn re_type() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?s)<div class="line line-iptype">.*?<span class="label[^>]*>(.*?)</span>"#)
            .unwrap()
    })
}

fn re_native() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?s)<div class="line line-nativeip">.*?<span class="label[^>]*>(.*?)</span>"#)
            .unwrap()
    })
}

pub async fn check_ping0(proxy_url: &str, timeout_secs: u64) -> SourceCheckResult {
    let Ok(proxy) = Proxy::all(proxy_url) else {
        return SourceCheckResult {
            error: Some("代理地址无效".to_string()),
            ..Default::default()
        };
    };

    let Ok(client) = Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36")
        .build()
    else {
        return SourceCheckResult {
            error: Some("创建 HTTP 客户端失败".to_string()),
            ..Default::default()
        };
    };

    let resp = match client
        .get("https://ping0.cc/")
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return SourceCheckResult {
                error: Some(e.to_string()),
                ..Default::default()
            }
        }
    };

    if !resp.status().is_success() {
        return SourceCheckResult {
            error: Some(format!("HTTP {}", resp.status().as_u16())),
            ..Default::default()
        };
    }

    let html = match resp.text().await {
        Ok(t) => t,
        Err(e) => {
            return SourceCheckResult {
                error: Some(e.to_string()),
                ..Default::default()
            }
        }
    };

    if html.contains("<title>Just a moment...</title>")
        || html.contains("challenge-platform")
        || html.contains("cf-turnstile")
    {
        return SourceCheckResult {
            error: Some("Cloudflare 验证拦截".to_string()),
            ..Default::default()
        };
    }

    let ip = re_ip()
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string());

    let score = re_score()
        .captures(&html)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<f64>().ok());

    let is_residential = re_type()
        .captures(&html)
        .and_then(|c| c.get(1))
        .and_then(|m| {
            let s = m.as_str();
            if s.contains("家庭") || s.contains("住宅") {
                Some(true)
            } else if s.contains("机房") || s.contains("IDC") {
                Some(false)
            } else {
                None
            }
        });

    let is_broadcast = re_native()
        .captures(&html)
        .and_then(|c| c.get(1))
        .and_then(|m| {
            let s = m.as_str();
            if s.contains("广播") {
                Some(true)
            } else if s.contains("原生") {
                Some(false)
            } else {
                None
            }
        });

    let country_code = re_loc()
        .captures(&html)
        .and_then(|c| c.get(1))
        .and_then(|m| {
            let plain = re_html_tags().replace_all(m.as_str(), " ");
            infer_expected_country_code(&plain)
        });

    if score.is_some() {
        SourceCheckResult {
            success: true,
            ip,
            country_code,
            score,
            is_residential,
            is_broadcast,
            error: None,
        }
    } else {
        SourceCheckResult {
            error: Some("未解析到 Ping0 分数".to_string()),
            ..Default::default()
        }
    }
}
