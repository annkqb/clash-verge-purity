use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde::Serialize;
use serde_yaml::{Mapping, Value};
use std::collections::HashMap;
use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::checker::format::{strip_tag, JS_SUFFIX_RE_PATTERN};
use crate::config::{has_tag_backup, load_all_profile_check_meta};
use crate::mihomo::MihomoClient;

pub const TEST_GROUP_NAME: &str = "__PURITY_CHECKER__";
pub const TEST_LISTENER_NAME: &str = "purity-checker-in";
pub const EXT_PROXY_PREFIX: &str = "__purity_ext__";

const MARKER_START: &str = "// === CLASH-VERGE-PURITY AUTO-RENAME START ===";
const MARKER_END: &str = "// === CLASH-VERGE-PURITY AUTO-RENAME END ===";

#[derive(Debug, Clone)]
pub struct VergeContext {
    pub data_dir: PathBuf,
    pub profile_uid: String,
    pub profile_name: String,
    pub is_active: bool,
    pub profile_file: PathBuf,
    pub script_file: Option<PathBuf>,
    pub runtime_yaml: PathBuf,
    pub api_url: String,
    pub secret: String,
    pub mixed_port: u16,
    pub controller_enabled_in_verge: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileSummary {
    pub uid: String,
    pub name: String,
    pub updated: i64,
    pub is_active: bool,
    pub node_count: usize,
    pub has_backup: bool,
    pub last_checked_at: Option<String>,
    pub last_check_kind: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VergeStatus {
    pub installed: bool,
    pub clash_running: bool,
    pub controller_enabled: bool,
    pub controller_connected: bool,
    pub api_url: String,
    pub active_uid: String,
    pub profile_name: String,
    pub node_count: usize,
    pub profiles: Vec<ProfileSummary>,
    pub message: String,
}

pub fn verge_data_dir() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let base = dirs::data_dir().context("无法获取 macOS Application Support 目录")?;
        return Ok(base.join("io.github.clash-verge-rev.clash-verge-rev"));
    }
    #[cfg(target_os = "windows")]
    {
        let base = dirs::config_dir().context("无法获取 Windows AppData 目录")?;
        return Ok(base.join("io.github.clash-verge-rev.clash-verge-rev"));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let base = dirs::config_dir().context("无法获取 Linux 配置目录")?;
        return Ok(base.join("io.github.clash-verge-rev.clash-verge-rev"));
    }
}

fn read_yaml_file(path: &Path) -> Result<Value> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("读取文件失败: {}", path.display()))?;
    let val: Value = serde_yaml::from_str(&text)
        .with_context(|| format!("解析 YAML 失败: {}", path.display()))?;
    Ok(val)
}

fn port_is_open(port: u16) -> bool {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok()
}

/// 精准行级替换 YAML 顶层标量键值，绝不重排注释、多行字符串或 test_list SVG
pub fn set_yaml_top_level_key(text: &str, key: &str, value: &str) -> String {
    let pattern = format!(r"(?m)^({}\s*:).*$", regex::escape(key));
    let re = Regex::new(&pattern).expect("valid yaml key regex");
    if re.is_match(text) {
        re.replace(text, format!("$1 {value}")).into_owned()
    } else {
        let mut out = text.to_string();
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("{key}: {value}\n"));
        out
    }
}

/// 去掉订阅名末尾可能残留的历史检测时间戳后缀（兼容旧版 v0.2.1–v0.2.3）
pub fn strip_profile_check_suffix(name: &str) -> String {
    let re = Regex::new(r"\s*\|\s*\d{4}-\d{2}-\d{2}\s+\d{2}[:：]\d{2}\s*(?:自动|手动)?检测\s*$")
        .expect("valid profile suffix regex");
    re.replace(name, "").trim().to_string()
}

fn atomic_write_file(dest: &Path, content: &str) -> Result<()> {
    let tmp = dest.with_extension("yaml.purity.tmp");
    fs::write(&tmp, content)?;
    if fs::rename(&tmp, dest).is_err() {
        // Windows 上若杀软或 Clash Verge 短暂占用句柄导致 rename 失败，回退为原地覆写
        let _ = fs::remove_file(&tmp);
        fs::write(dest, content)?;
    }
    Ok(())
}

/// 列出 Clash Verge Rev 全部订阅（remote/local），严格按 Clash 订阅列表逆序（最新添加排最前）
pub fn list_profiles() -> Vec<ProfileSummary> {
    let Ok(data_dir) = verge_data_dir() else {
        return Vec::new();
    };
    let profiles_yaml = data_dir.join("profiles.yaml");
    let profiles_dir = data_dir.join("profiles");
    let Ok(val) = read_yaml_file(&profiles_yaml) else {
        return Vec::new();
    };
    let current_uid = val.get("current").and_then(|v| v.as_str()).unwrap_or("");
    let Some(items) = val.get("items").and_then(|v| v.as_sequence()) else {
        return Vec::new();
    };
    let check_meta_map = load_all_profile_check_meta();

    let mut list: Vec<ProfileSummary> = Vec::new();
    for item in items {
        let ptype = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if ptype != "remote" && ptype != "local" {
            continue;
        }
        let Some(uid) = item.get("uid").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(file_rel) = item.get("file").and_then(|v| v.as_str()) else {
            continue;
        };
        let full_path = profiles_dir.join(file_rel);
        if !full_path.is_file() {
            continue;
        }
        let raw_name = item.get("name").and_then(|v| v.as_str()).unwrap_or(uid);
        let name = strip_profile_check_suffix(raw_name);
        let updated = item.get("updated").and_then(|v| v.as_i64()).unwrap_or(0);
        let node_count = count_profile_nodes(&full_path);
        let active_meta = check_meta_map.get(uid).filter(|m| m.tags_active);

        list.push(ProfileSummary {
            uid: uid.to_string(),
            name,
            updated,
            is_active: uid == current_uid,
            node_count,
            has_backup: has_tag_backup(uid),
            last_checked_at: active_meta.map(|m| m.checked_at.clone()),
            last_check_kind: active_meta.map(|m| {
                if m.is_scheduled {
                    "自动测".to_string()
                } else {
                    "已测".to_string()
                }
            }),
        });
    }

    // 与 Clash Verge 订阅页顺序对齐：profiles.yaml 末尾是最新添加的，逆序后最新排最前
    list.reverse();
    list
}

pub fn discover_context() -> Result<VergeContext> {
    discover_profile_context(None)
}

/// 支持读取指定订阅（target_uid）或默认当前激活订阅的上下文
pub fn discover_profile_context(target_uid: Option<&str>) -> Result<VergeContext> {
    let data_dir = verge_data_dir()?;
    if !data_dir.is_dir() {
        return Err(anyhow!(
            "未检测到 Clash Verge Rev 配置目录: {}",
            data_dir.display()
        ));
    }

    let profiles_yaml = data_dir.join("profiles.yaml");
    let profiles_dir = data_dir.join("profiles");
    let runtime_yaml = data_dir.join("clash-verge.yaml");
    let base_config_yaml = data_dir.join("config.yaml");
    let verge_yaml = data_dir.join("verge.yaml");

    let profiles_val = read_yaml_file(&profiles_yaml)?;
    let current_uid = profiles_val
        .get("current")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("Clash Verge Rev 当前没有激活的订阅"))?
        .to_string();

    let resolved_uid = target_uid
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&current_uid)
        .to_string();

    let items = profiles_val
        .get("items")
        .and_then(|v| v.as_sequence())
        .ok_or_else(|| anyhow!("profiles.yaml 缺少 items 列表"))?;

    let target_item = items
        .iter()
        .find(|item| item.get("uid").and_then(|v| v.as_str()) == Some(resolved_uid.as_str()))
        .ok_or_else(|| anyhow!("找不到指定订阅 ({resolved_uid})"))?;

    let raw_profile_name = target_item
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(&resolved_uid);
    let profile_name = strip_profile_check_suffix(raw_profile_name);

    let profile_rel = target_item
        .get("file")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("该订阅缺少 file 字段"))?;
    let profile_file = profiles_dir.join(profile_rel);

    let script_uid = target_item
        .get("option")
        .and_then(|o| o.get("script"))
        .and_then(|s| s.as_str());
    let script_file = script_uid.and_then(|uid| {
        items
            .iter()
            .find(|item| item.get("uid").and_then(|v| v.as_str()) == Some(uid))
            .and_then(|item| item.get("file"))
            .and_then(|v| v.as_str())
            .map(|f| profiles_dir.join(f))
    });

    let mut api_url = "http://127.0.0.1:9097".to_string();
    let mut secret = String::new();
    let mut mixed_port: u16 = 7897;

    for candidate in [&runtime_yaml, &base_config_yaml] {
        if let Ok(cfg) = read_yaml_file(candidate) {
            if let Some(ec) = cfg.get("external-controller").and_then(|v| v.as_str()) {
                let ec = ec.trim();
                if !ec.is_empty() {
                    api_url = if ec.starts_with("http") {
                        ec.to_string()
                    } else {
                        format!("http://{ec}")
                    };
                }
            }
            if secret.is_empty() {
                if let Some(sec) = cfg.get("secret").and_then(|v| v.as_str()) {
                    secret = sec.to_string();
                }
            }
            if let Some(mp) = cfg.get("mixed-port").and_then(|v| v.as_u64()) {
                if mp > 0 && mp <= 65535 {
                    mixed_port = mp as u16;
                }
            }
        }
    }

    let controller_enabled_in_verge = read_yaml_file(&verge_yaml)
        .ok()
        .and_then(|v| v.get("enable_external_controller").and_then(|b| b.as_bool()))
        .unwrap_or(false);

    if let Ok(v) = read_yaml_file(&verge_yaml) {
        if let Some(mp) = v.get("verge_mixed_port").and_then(|x| x.as_u64()) {
            if mp > 0 && mp <= 65535 {
                mixed_port = mp as u16;
            }
        }
    }

    Ok(VergeContext {
        data_dir,
        profile_uid: resolved_uid.clone(),
        profile_name,
        is_active: resolved_uid == current_uid,
        profile_file,
        script_file,
        runtime_yaml,
        api_url,
        secret,
        mixed_port,
        controller_enabled_in_verge,
    })
}

pub fn count_profile_nodes(profile_file: &Path) -> usize {
    read_yaml_file(profile_file)
        .ok()
        .and_then(|v| v.get("proxies").and_then(|p| p.as_sequence()).map(|s| s.len()))
        .unwrap_or(0)
}

pub async fn inspect_status() -> VergeStatus {
    let ctx = match discover_context() {
        Ok(c) => c,
        Err(e) => {
            return VergeStatus {
                installed: false,
                clash_running: false,
                controller_enabled: false,
                controller_connected: false,
                api_url: "http://127.0.0.1:9097".to_string(),
                active_uid: String::new(),
                profile_name: String::new(),
                node_count: 0,
                profiles: Vec::new(),
                message: e.to_string(),
            };
        }
    };

    let profiles = list_profiles();
    let node_count = count_profile_nodes(&ctx.profile_file);
    let proxy_open = port_is_open(ctx.mixed_port);
    let api_ok = match MihomoClient::new(&ctx.api_url, &ctx.secret) {
        Ok(client) => client.get_config().await.is_ok(),
        Err(_) => false,
    };

    let clash_running = api_ok || proxy_open;
    let message = if api_ok {
        "已连接".to_string()
    } else if !clash_running {
        "未检测到 Clash Verge Rev 运行".to_string()
    } else if !ctx.controller_enabled_in_verge {
        "Clash Verge 外部控制器未开启".to_string()
    } else {
        "外部控制器尚未生效，请重启 Clash Verge Rev".to_string()
    };

    VergeStatus {
        installed: true,
        clash_running,
        controller_enabled: ctx.controller_enabled_in_verge || api_ok,
        controller_connected: api_ok,
        api_url: ctx.api_url,
        active_uid: ctx.profile_uid,
        profile_name: ctx.profile_name,
        node_count,
        profiles,
        message,
    }
}

/// 从已有的订阅扩展脚本中提取 NODE_TAGS 映射（用于清除前自动备份）
pub fn read_existing_extend_script_tags(script_file: Option<&Path>) -> Option<HashMap<String, String>> {
    let path = script_file?;
    let text = fs::read_to_string(path).ok()?;
    let re = Regex::new(r"(?s)const\s+NODE_TAGS\s*=\s*(\{.*?\});").ok()?;
    let cap = re.captures(&text)?;
    let json_str = cap.get(1)?.as_str();
    let map: HashMap<String, String> = serde_json::from_str(json_str).ok()?;
    if map.is_empty() { None } else { Some(map) }
}

/// 一键自动开启外部控制器（采用精准行级替换，绝不破坏用户原有配置格式与注释）
pub fn enable_external_controller() -> Result<String> {
    let data_dir = verge_data_dir()?;
    let verge_yaml = data_dir.join("verge.yaml");
    let config_yaml = data_dir.join("config.yaml");

    if !verge_yaml.is_file() {
        return Err(anyhow!("未找到 verge.yaml，请先运行一次 Clash Verge Rev"));
    }

    let bak = data_dir.join("verge.yaml.purity.bak");
    if !bak.exists() {
        let _ = fs::copy(&verge_yaml, &bak);
    }
    let verge_text = fs::read_to_string(&verge_yaml)?;
    let updated_verge = set_yaml_top_level_key(&verge_text, "enable_external_controller", "true");
    fs::write(&verge_yaml, updated_verge)?;

    if config_yaml.is_file() {
        let cfg_val = read_yaml_file(&config_yaml)?;
        let ec_empty = cfg_val
            .get("external-controller")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().is_empty())
            .unwrap_or(true);
        if ec_empty {
            let cfg_bak = data_dir.join("config.yaml.purity.bak");
            if !cfg_bak.exists() {
                let _ = fs::copy(&config_yaml, &cfg_bak);
            }
            let cfg_text = fs::read_to_string(&config_yaml)?;
            let updated_cfg =
                set_yaml_top_level_key(&cfg_text, "external-controller", "127.0.0.1:9097");
            fs::write(&config_yaml, updated_cfg)?;
        }
    }

    Ok("外部控制器配置已写入，重启 Clash Verge Rev 后即可生效".to_string())
}

pub fn launch_clash_verge() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .args(["-a", "Clash Verge"])
            .spawn()
            .context("无法启动 Clash Verge")?;
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        let candidates = [
            PathBuf::from(r"C:\Program Files\Clash Verge\clash-verge.exe"),
            dirs::data_local_dir()
                .unwrap_or_default()
                .join(r"Programs\Clash Verge\clash-verge.exe"),
        ];
        for exe in candidates {
            if exe.is_file() {
                Command::new(exe).spawn().context("无法启动 Clash Verge")?;
                return Ok(());
            }
        }
        return Err(anyhow!("未找到 clash-verge.exe，请手动启动 Clash Verge Rev"));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Command::new("clash-verge")
            .spawn()
            .context("无法启动 clash-verge")?;
        Ok(())
    }
}

pub fn restart_clash_verge() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("osascript")
            .args(["-e", r#"tell application "Clash Verge" to quit"#])
            .status();
        std::thread::sleep(Duration::from_millis(1500));
        launch_clash_verge()?;
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("taskkill")
            .args(["/IM", "clash-verge.exe", "/F"])
            .status();
        std::thread::sleep(Duration::from_millis(1200));
        launch_clash_verge()?;
        return Ok(());
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = Command::new("pkill").arg("clash-verge").status();
        std::thread::sleep(Duration::from_millis(1200));
        launch_clash_verge()?;
        Ok(())
    }
}

/// 构造内存中的隔离测试 YAML：
/// - 保持 mode: rule（绝不切全局！）
/// - 可传入 extra_proxies（当用户在使用 A 订阅时直接测 B 订阅，将 B 的节点带前缀临时注入内存，完全不影响 A）
/// - 新增独立策略组 __PURITY_CHECKER__ 与独立本地监听端口
/// - 可选在顶部直接内联追加解析好的 REJECT 规则
pub fn build_isolated_test_yaml(
    runtime_yaml_text: &str,
    test_node_names: &[String],
    extra_proxies: &[Value],
    temp_port: u16,
    inline_reject_rules: &[String],
) -> Result<String> {
    let mut doc: Value = serde_yaml::from_str(runtime_yaml_text)?;
    let map = doc
        .as_mapping_mut()
        .ok_or_else(|| anyhow!("clash-verge.yaml 顶层结构异常"))?;

    map.insert(
        Value::String("mode".to_string()),
        Value::String("rule".to_string()),
    );

    // 若测试非当前激活的 B 订阅，将 B 的节点临时追加到内存 proxies 中；
    // 同时修复跨订阅 DNS 陷阱：若当前订阅 A 的 proxy-server-nameserver 指向本机 fake-ip（如 127.0.0.1:7874），
    // 会导致订阅 B 的节点服务器域名被解析成 198.18.x.x 假 IP 而全部超时，因此临时放行并走公共直连 DNS。
    if !extra_proxies.is_empty() {
        let mut extra_hosts: Vec<String> = Vec::new();
        let proxies_key = Value::String("proxies".to_string());
        let proxies = map
            .entry(proxies_key)
            .or_insert_with(|| Value::Sequence(Vec::new()));
        if let Some(seq) = proxies.as_sequence_mut() {
            seq.retain(|p| {
                !p.get("name")
                    .and_then(|v| v.as_str())
                    .map(|n| n.starts_with(EXT_PROXY_PREFIX))
                    .unwrap_or(false)
            });
            for ep in extra_proxies {
                if let Some(srv) = ep.get("server").and_then(|v| v.as_str()) {
                    let host = srv.trim();
                    if !host.is_empty()
                        && host.parse::<std::net::IpAddr>().is_err()
                        && !extra_hosts.iter().any(|h| h == host)
                    {
                        extra_hosts.push(host.to_string());
                    }
                }
                seq.push(ep.clone());
            }
        }

        if let Some(dns_map) = map
            .get_mut(&Value::String("dns".to_string()))
            .and_then(|v| v.as_mapping_mut())
        {
            if !extra_hosts.is_empty() {
                let filter_key = Value::String("fake-ip-filter".to_string());
                let filters = dns_map
                    .entry(filter_key)
                    .or_insert_with(|| Value::Sequence(Vec::new()));
                if let Some(seq) = filters.as_sequence_mut() {
                    for host in &extra_hosts {
                        let v = Value::String(host.clone());
                        if !seq.contains(&v) {
                            seq.push(v);
                        }
                    }
                }
            }

            let psn_key = Value::String("proxy-server-nameserver".to_string());
            let has_loopback_psn = dns_map
                .get(&psn_key)
                .and_then(|v| v.as_sequence())
                .map(|seq| {
                    seq.iter().any(|item| {
                        item.as_str()
                            .map(|s| {
                                s.contains("127.0.0.1")
                                    || s.contains("localhost")
                                    || s.contains("[::1]")
                                    || s.contains("0.0.0.0")
                            })
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);

            if has_loopback_psn {
                dns_map.insert(
                    psn_key,
                    Value::Sequence(vec![
                        Value::String("223.5.5.5".to_string()),
                        Value::String("119.29.29.29".to_string()),
                    ]),
                );
            }
        }
    }

    let mut test_group = Mapping::new();
    test_group.insert(
        Value::String("name".to_string()),
        Value::String(TEST_GROUP_NAME.to_string()),
    );
    test_group.insert(
        Value::String("type".to_string()),
        Value::String("select".to_string()),
    );
    let proxies_seq: Vec<Value> = test_node_names
        .iter()
        .map(|n| Value::String(n.clone()))
        .collect();
    test_group.insert(
        Value::String("proxies".to_string()),
        Value::Sequence(proxies_seq),
    );

    let groups_key = Value::String("proxy-groups".to_string());
    let groups = map
        .entry(groups_key)
        .or_insert_with(|| Value::Sequence(Vec::new()));
    if let Some(seq) = groups.as_sequence_mut() {
        seq.retain(|g| {
            g.get("name").and_then(|v| v.as_str()) != Some(TEST_GROUP_NAME)
        });
        seq.push(Value::Mapping(test_group));
    }

    let mut listener = Mapping::new();
    listener.insert(
        Value::String("name".to_string()),
        Value::String(TEST_LISTENER_NAME.to_string()),
    );
    listener.insert(
        Value::String("type".to_string()),
        Value::String("mixed".to_string()),
    );
    listener.insert(
        Value::String("port".to_string()),
        Value::Number(temp_port.into()),
    );
    listener.insert(
        Value::String("listen".to_string()),
        Value::String("127.0.0.1".to_string()),
    );
    listener.insert(
        Value::String("proxy".to_string()),
        Value::String(TEST_GROUP_NAME.to_string()),
    );

    let listeners_key = Value::String("listeners".to_string());
    let listeners = map
        .entry(listeners_key)
        .or_insert_with(|| Value::Sequence(Vec::new()));
    if let Some(seq) = listeners.as_sequence_mut() {
        seq.retain(|l| {
            l.get("name").and_then(|v| v.as_str()) != Some(TEST_LISTENER_NAME)
        });
        seq.push(Value::Mapping(listener));
    }

    if !inline_reject_rules.is_empty() {
        let rules_key = Value::String("rules".to_string());
        let existing = map
            .remove(&rules_key)
            .and_then(|v| v.as_sequence().cloned())
            .unwrap_or_default();
        let mut merged: Vec<Value> = inline_reject_rules
            .iter()
            .map(|r| Value::String(r.clone()))
            .collect();
        merged.extend(existing);
        map.insert(rules_key, Value::Sequence(merged));
    }

    Ok(serde_yaml::to_string(&doc)?)
}

pub fn build_extend_script(tag_map: &HashMap<String, String>) -> Result<String> {
    if tag_map.is_empty() {
        return Ok(
            "// Define main function (script entry)\n\nfunction main(config, profileName) {\n  return config;\n}\n"
                .to_string(),
        );
    }
    let tags_json = serde_json::to_string_pretty(tag_map)?;
    Ok(format!(
        r#"{MARKER_START}
// 由 Clash Verge Purity 自动生成，订阅更新或重启 Clash Verge 后自动生效
function main(config, profileName) {{
  const NODE_TAGS = {tags_json};
  const SUFFIX_RE = /{JS_SUFFIX_RE_PATTERN}/;

  const proxies = Array.isArray(config.proxies) ? config.proxies : [];
  const renameMap = Object.create(null);

  for (const p of proxies) {{
    if (!p || !p.name) continue;
    const oldName = String(p.name);
    const baseName = oldName.replace(SUFFIX_RE, '').trim();
    const tag = NODE_TAGS[baseName];
    if (tag) {{
      const newName = baseName + tag;
      renameMap[oldName] = newName;
      p.name = newName;
    }}
  }}

  const groups = Array.isArray(config['proxy-groups']) ? config['proxy-groups'] : [];
  for (const g of groups) {{
    if (!g || !Array.isArray(g.proxies)) continue;
    g.proxies = g.proxies.map((name) => renameMap[name] || name);
  }}

  return config;
}}
{MARKER_END}
"#
    ))
}

pub fn write_extend_script(script_file: Option<&Path>, tag_map: &HashMap<String, String>) -> Result<()> {
    let Some(path) = script_file else {
        return Ok(());
    };
    if path.is_file() {
        let bak = path.with_extension("js.purity.bak");
        if !bak.exists() {
            let _ = fs::copy(path, &bak);
        }
    }
    let content = build_extend_script(tag_map)?;
    fs::write(path, content)?;
    Ok(())
}

pub fn update_runtime_yaml(
    runtime_yaml: &Path,
    tag_map: &HashMap<String, String>,
) -> Result<(String, HashMap<String, String>)> {
    let mut doc = read_yaml_file(runtime_yaml)?;
    let mut rename_map = HashMap::new();

    if let Some(proxies) = doc.get_mut("proxies").and_then(|v| v.as_sequence_mut()) {
        proxies.retain(|p| {
            !p.get("name")
                .and_then(|v| v.as_str())
                .map(|n| n.starts_with(EXT_PROXY_PREFIX))
                .unwrap_or(false)
        });
        for p in proxies.iter_mut() {
            if let Some(m) = p.as_mapping_mut() {
                let name_key = Value::String("name".to_string());
                if let Some(old_name) = m.get(&name_key).and_then(|v| v.as_str()).map(|s| s.to_string()) {
                    let base = strip_tag(&old_name);
                    let new_name = match tag_map.get(&base) {
                        Some(tag) if !tag.is_empty() => format!("{base}{tag}"),
                        _ => base,
                    };
                    rename_map.insert(old_name, new_name.clone());
                    m.insert(name_key, Value::String(new_name));
                }
            }
        }
    }

    if let Some(groups) = doc.get_mut("proxy-groups").and_then(|v| v.as_sequence_mut()) {
        groups.retain(|g| g.get("name").and_then(|v| v.as_str()) != Some(TEST_GROUP_NAME));
        for g in groups.iter_mut() {
            if let Some(gp) = g.get_mut("proxies").and_then(|v| v.as_sequence_mut()) {
                for item in gp.iter_mut() {
                    if let Some(old) = item.as_str() {
                        if let Some(new_name) = rename_map.get(old) {
                            *item = Value::String(new_name.clone());
                        }
                    }
                }
            }
        }
    }

    if let Some(listeners) = doc.get_mut("listeners").and_then(|v| v.as_sequence_mut()) {
        listeners.retain(|l| l.get("name").and_then(|v| v.as_str()) != Some(TEST_LISTENER_NAME));
    }

    let serialized = serde_yaml::to_string(&doc)?;
    atomic_write_file(runtime_yaml, &serialized)?;
    Ok((serialized, rename_map))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_line_level_yaml_edit_preserves_multiline_and_comments() {
        let sample = "# keep comment\nverge_mixed_port: 7897\nenable_external_controller: false\npac_file_content: |\n  function FindProxyForURL() {\n    return \"DIRECT\";\n  }\n";
        let out = set_yaml_top_level_key(sample, "enable_external_controller", "true");
        assert!(out.contains("# keep comment\n"));
        assert!(out.contains("enable_external_controller: true\n"));
        assert!(out.contains("function FindProxyForURL()"));
    }

    #[test]
    fn test_line_level_yaml_appends_missing_key() {
        let sample = "verge_mixed_port: 7897\n";
        let out = set_yaml_top_level_key(sample, "enable_external_controller", "true");
        assert_eq!(out, "verge_mixed_port: 7897\nenable_external_controller: true\n");
    }

    #[test]
    fn test_profile_name_suffix_strip() {
        assert_eq!(
            strip_profile_check_suffix("MESL |2027-01-05 05:50 自动检测"),
            "MESL"
        );
        assert_eq!(
            strip_profile_check_suffix("吹雪云 | 2026-12-29 19:15 手动检测"),
            "吹雪云"
        );
    }

    #[test]
    fn test_cross_profile_extra_proxies_bypass_fake_ip_dns() {
        let runtime_yaml = r#"
mode: rule
dns:
  enable: true
  enhanced-mode: fake-ip
  fake-ip-filter:
    - '*.lan'
  proxy-server-nameserver:
    - udp://127.0.0.1:7874
proxies: []
proxy-groups: []
rules: []
"#;
        let extra: Value = serde_yaml::from_str(
            "name: __purity_ext__0_hk\ntype: vless\nserver: chuixuevl9.blowingsnowclouds.cc\nport: 443\n",
        )
        .unwrap();
        let out = build_isolated_test_yaml(
            runtime_yaml,
            &["__purity_ext__0_hk".to_string()],
            &[extra],
            18888,
            &[],
        )
        .unwrap();
        let parsed: Value = serde_yaml::from_str(&out).unwrap();
        let dns = parsed.get("dns").unwrap();
        let filters: Vec<&str> = dns
            .get("fake-ip-filter")
            .unwrap()
            .as_sequence()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(filters.contains(&"chuixuevl9.blowingsnowclouds.cc"));
        let psn: Vec<&str> = dns
            .get("proxy-server-nameserver")
            .unwrap()
            .as_sequence()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(!psn.iter().any(|s| s.contains("127.0.0.1")));
        assert!(psn.contains(&"223.5.5.5"));
    }
}
