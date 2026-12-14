use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::TcpListener;
use std::time::Duration;

#[derive(Clone)]
pub struct MihomoClient {
    api_url: String,
    secret: String,
    client: Client,
}

impl MihomoClient {
    pub fn new(api_url: &str, secret: &str) -> Result<Self> {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            api_url: api_url.trim_end_matches('/').to_string(),
            secret: secret.to_string(),
            client,
        })
    }

    fn auth_header(&self) -> String {
        format!("Bearer {}", self.secret)
    }

    pub async fn get_config(&self) -> Result<Value> {
        let url = format!("{}/configs", self.api_url);
        let resp = self
            .client
            .get(&url)
            .header("Authorization", self.auth_header())
            .send()
            .await
            .with_context(|| format!("无法连接 Clash API: {url}"))?;

        if !resp.status().is_success() {
            return Err(anyhow!("Clash API 返回 HTTP {}", resp.status().as_u16()));
        }
        Ok(resp.json().await?)
    }

    pub async fn get_proxies(&self) -> Result<HashMap<String, Value>> {
        let url = format!("{}/proxies", self.api_url);
        let resp = self
            .client
            .get(&url)
            .header("Authorization", self.auth_header())
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(anyhow!("获取代理列表失败 HTTP {}", resp.status().as_u16()));
        }
        let data: Value = resp.json().await?;
        let map = data
            .get("proxies")
            .and_then(|v| v.as_object())
            .ok_or_else(|| anyhow!("Clash API 返回缺少 proxies 字段"))?;
        Ok(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
    }

    pub async fn snapshot_selections(&self) -> Result<(String, HashMap<String, String>)> {
        let cfg = self.get_config().await?;
        let mode = cfg
            .get("mode")
            .and_then(|v| v.as_str())
            .unwrap_or("rule")
            .to_string();
        let proxies = self.get_proxies().await?;
        let mut selections = HashMap::new();
        for (name, info) in proxies {
            let is_selector = info
                .get("type")
                .and_then(|v| v.as_str())
                .map(|t| t == "Selector")
                .unwrap_or(false);
            if is_selector {
                if let Some(now) = info.get("now").and_then(|v| v.as_str()) {
                    selections.insert(name, now.to_string());
                }
            }
        }
        Ok((mode, selections))
    }

    pub async fn switch_proxy(&self, selector: &str, proxy_name: &str) -> Result<()> {
        let encoded = urlencoding::encode(selector);
        let url = format!("{}/proxies/{encoded}", self.api_url);
        let resp = self
            .client
            .put(&url)
            .header("Authorization", self.auth_header())
            .json(&json!({ "name": proxy_name }))
            .send()
            .await?;

        if resp.status().as_u16() == 204 || resp.status().is_success() {
            Ok(())
        } else {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            Err(anyhow!("切换代理组 {selector} -> {proxy_name} 失败 (HTTP {status}): {body}"))
        }
    }

    pub async fn set_mode(&self, mode: &str) -> Result<()> {
        let url = format!("{}/configs", self.api_url);
        let resp = self
            .client
            .patch(&url)
            .header("Authorization", self.auth_header())
            .json(&json!({ "mode": mode }))
            .send()
            .await?;

        if resp.status().as_u16() == 204 || resp.status().is_success() {
            Ok(())
        } else {
            Err(anyhow!("切换模式失败 HTTP {}", resp.status().as_u16()))
        }
    }

    /// 使用 payload 模式热重载配置，兼容 Clash Verge Rev Service Mode 的 SAFE_PATHS 限制
    pub async fn reload_payload(&self, yaml_text: &str) -> Result<()> {
        let url = format!("{}/configs?force=true", self.api_url);
        let resp = self
            .client
            .put(&url)
            .header("Authorization", self.auth_header())
            .timeout(Duration::from_secs(20))
            .json(&json!({ "path": "", "payload": yaml_text }))
            .send()
            .await?;

        if resp.status().as_u16() == 204 || resp.status().is_success() {
            Ok(())
        } else {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            Err(anyhow!("Mihomo 热重载失败 (HTTP {status}): {body}"))
        }
    }

    /// 启用敏感服务禁网时，切断已有长连接防止后台心跳继续复用旧连接
    pub async fn close_all_connections(&self) -> Result<()> {
        let url = format!("{}/connections", self.api_url);
        let _ = self
            .client
            .delete(&url)
            .header("Authorization", self.auth_header())
            .send()
            .await;
        Ok(())
    }
}

/// 分配一个当前本机空闲的环回端口用于 Mihomo 隔离测速 listener
pub fn pick_free_local_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(port)
}
