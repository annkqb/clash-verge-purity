use reqwest::{Client, Proxy};
use serde::Deserialize;
use std::time::Duration;

use crate::checker::format::SourceCheckResult;

#[derive(Debug, Deserialize)]
struct IpPureResponse {
    ip: Option<String>,
    #[serde(rename = "ipAddress")]
    ip_address: Option<String>,
    #[serde(rename = "countryCode")]
    country_code: Option<String>,
    #[serde(rename = "fraudScore")]
    fraud_score: Option<f64>,
    #[serde(rename = "isResidential")]
    is_residential: Option<bool>,
    #[serde(rename = "isBroadcast")]
    is_broadcast: Option<bool>,
}

const IPPURE_ENDPOINTS: &[&str] = &[
    "https://my.123169.xyz/v1/info",
    "https://my.ippure.com/v1/info",
];

pub async fn check_ippure(proxy_url: &str, timeout_secs: u64) -> SourceCheckResult {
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

    let mut last_err = None;
    for url in IPPURE_ENDPOINTS {
        match client.get(*url).send().await {
            Ok(resp) => {
                let status = resp.status();
                let body = match resp.text().await {
                    Ok(t) => t,
                    Err(e) => {
                        last_err = Some(e.to_string());
                        continue;
                    }
                };
                if body.contains("<title>Just a moment...</title>")
                    || body.contains("challenge-platform")
                    || body.contains("cf-turnstile")
                    || status.as_u16() == 403
                {
                    // Cloudflare 盾拦截针对的是当前节点出口 IP，换同源镜像一样会被拦，直接返回避免白等超时
                    return SourceCheckResult {
                        error: Some("Cloudflare 验证拦截".to_string()),
                        ..Default::default()
                    };
                }
                if !status.is_success() {
                    last_err = Some(format!("HTTP {}", status.as_u16()));
                    continue;
                }
                match serde_json::from_str::<IpPureResponse>(&body) {
                    Ok(data) if data.fraud_score.is_some() => {
                        return SourceCheckResult {
                            success: true,
                            ip: data.ip.or(data.ip_address),
                            country_code: data.country_code.map(|c| c.to_uppercase()),
                            score: data.fraud_score,
                            is_residential: data.is_residential,
                            is_broadcast: data.is_broadcast,
                            error: None,
                        };
                    }
                    Ok(_) => last_err = Some("响应缺少评分字段（可能走了 IPv6）".to_string()),
                    Err(e) => last_err = Some(format!("JSON 解析失败: {e}")),
                }
            }
            Err(e) => last_err = Some(e.to_string()),
        }
    }

    SourceCheckResult {
        error: last_err.or_else(|| Some("IPPure 请求失败".to_string())),
        ..Default::default()
    }
}
