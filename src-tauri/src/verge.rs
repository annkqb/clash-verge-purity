use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use serde_yaml::{Mapping, Value};
use std::collections::HashMap;
use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::checker::format::{strip_tag, JS_SUFFIX_RE_PATTERN};
use crate::mihomo::MihomoClient;
use crate::sensitive;

pub const TEST_GROUP_NAME: &str = "__PURITY_CHECKER__";
pub const TEST_LISTENER_NAME: &str = "purity-checker-in";

const MARKER_START: &str = "// === CLASH-VERGE-PURITY AUTO-RENAME START ===";
const MARKER_END: &str = "// === CLASH-VERGE-PURITY AUTO-RENAME END ===";

#[derive(Debug, Clone)]
pub struct VergeContext {
    pub data_dir: PathBuf,
    pub profile_uid: String,
    pub profile_name: String,
    pub profile_file: PathBuf,
    pub script_file: Option<PathBuf>,
    pub runtime_yaml: PathBuf,
    pub api_url: String,
    pub secret: String,
    pub mixed_port: u16,
    pub controller_enabled_in_verge: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct VergeStatus {
    pub installed: bool,
    pub clash_running: bool,
    pub controller_enabled: bool,
    pub controller_connected: bool,
    pub api_url: String,
    pub profile_name: String,
    pub node_count: usize,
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

pub fn discover_context() -> Result<VergeContext> {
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

    let items = profiles_val
        .get("items")
        .and_then(|v| v.as_sequence())
        .ok_or_else(|| anyhow!("profiles.yaml 缺少 items 列表"))?;

    let current_item = items
        .iter()
        .find(|item| item.get("uid").and_then(|v| v.as_str()) == Some(current_uid.as_str()))
        .ok_or_else(|| anyhow!("找不到当前激活订阅 ({current_uid})"))?;

    let profile_name = current_item
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(&current_uid)
        .to_string();

    let profile_rel = current_item
        .get("file")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("当前订阅缺少 file 字段"))?;
    let profile_file = profiles_dir.join(profile_rel);

    let script_uid = current_item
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
        profile_uid: current_uid,
        profile_name,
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
                profile_name: String::new(),
                node_count: 0,
                message: e.to_string(),
            };
        }
    };

    let node_count = count_profile_nodes(&ctx.profile_file);
    let proxy_open = port_is_open(ctx.mixed_port);
    let api_ok = match MihomoClient::new(&ctx.api_url, &ctx.secret) {
        Ok(client) => client.get_config().await.is_ok(),
        Err(_) => false,
    };

    let clash_running = api_ok || proxy_open;
    let message = if api_ok {
        format!("已连接 · {}（{} 节点）", ctx.profile_name, node_count)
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
        profile_name: ctx.profile_name,
        node_count,
        message,
    }
}

/// 一键自动在 verge.yaml 与 config.yaml 中开启外部控制器（修改前自动 .bak 备份）
pub fn enable_external_controller() -> Result<String> {
    let data_dir = verge_data_dir()?;
    let verge_yaml = data_dir.join("verge.yaml");
    let config_yaml = data_dir.join("config.yaml");

    if !verge_yaml.is_file() {
        return Err(anyhow!("未找到 verge.yaml，请先运行一次 Clash Verge Rev"));
    }

    // 1. 备份并更新 verge.yaml
    let bak = data_dir.join("verge.yaml.purity.bak");
    if !bak.exists() {
        let _ = fs::copy(&verge_yaml, &bak);
    }
    let mut verge_val = read_yaml_file(&verge_yaml)?;
    if let Some(map) = verge_val.as_mapping_mut() {
        map.insert(
            Value::String("enable_external_controller".to_string()),
            Value::Bool(true),
        );
    }
    fs::write(&verge_yaml, serde_yaml::to_string(&verge_val)?)?;

    // 2. 确保 config.yaml 含有 external-controller: 127.0.0.1:9097
    if config_yaml.is_file() {
        let cfg_bak = data_dir.join("config.yaml.purity.bak");
        if !cfg_bak.exists() {
            let _ = fs::copy(&config_yaml, &cfg_bak);
        }
        let mut cfg_val = read_yaml_file(&config_yaml)?;
        if let Some(map) = cfg_val.as_mapping_mut() {
            let ec_empty = map
                .get(&Value::String("external-controller".to_string()))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().is_empty())
                .unwrap_or(true);
            if ec_empty {
                map.insert(
                    Value::String("external-controller".to_string()),
                    Value::String("127.0.0.1:9097".to_string()),
                );
            }
        }
        fs::write(&config_yaml, serde_yaml::to_string(&cfg_val)?)?;
    }

    Ok("外部控制器配置已写入，重启 Clash Verge Rev 后即可生效".to_string())
}

/// 启动 Clash Verge Rev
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

/// 轻确认后重启 Clash Verge Rev 使外部控制器立即生效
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
/// - 新增独立策略组 __PURITY_CHECKER__ 与独立本地监听端口
/// - 可选在顶部追加 18 组敏感服务 REJECT 规则
pub fn build_isolated_test_yaml(
    runtime_yaml_text: &str,
    live_nodes: &[String],
    temp_port: u16,
    block_sensitive: bool,
    blocked_groups: &[String],
) -> Result<String> {
    let mut doc: Value = serde_yaml::from_str(runtime_yaml_text)?;
    let map = doc
        .as_mapping_mut()
        .ok_or_else(|| anyhow!("clash-verge.yaml 顶层结构异常"))?;

    // 1. 保持 rule 分流模式
    map.insert(
        Value::String("mode".to_string()),
        Value::String("rule".to_string()),
    );

    // 2. 添加独立测试策略组 __PURITY_CHECKER__
    let mut test_group = Mapping::new();
    test_group.insert(
        Value::String("name".to_string()),
        Value::String(TEST_GROUP_NAME.to_string()),
    );
    test_group.insert(
        Value::String("type".to_string()),
        Value::String("select".to_string()),
    );
    let proxies_seq: Vec<Value> = live_nodes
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

    // 3. 添加独立测速监听端口 listeners（所有发往此端口的流量直达 __PURITY_CHECKER__，与本机流量 100% 物理隔离）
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

    // 4. 若用户开启了“测速时禁止敏感应用联网”，追加对应 REJECT 规则与 rule-providers
    if block_sensitive && !blocked_groups.is_empty() {
        let additions = sensitive::build_mihomo_reject_additions(blocked_groups);

        if !additions.providers.is_empty() {
            let rp_key = Value::String("rule-providers".to_string());
            let rp = map
                .entry(rp_key)
                .or_insert_with(|| Value::Mapping(Mapping::new()));
            if let Some(rp_map) = rp.as_mapping_mut() {
                for (name, url) in additions.providers {
                    let mut p = Mapping::new();
                    p.insert(Value::String("type".to_string()), Value::String("http".to_string()));
                    p.insert(
                        Value::String("behavior".to_string()),
                        Value::String("classical".to_string()),
                    );
                    p.insert(
                        Value::String("format".to_string()),
                        Value::String("text".to_string()),
                    );
                    p.insert(Value::String("url".to_string()), Value::String(url));
                    p.insert(
                        Value::String("path".to_string()),
                        Value::String(format!("./ruleset/{name}.list")),
                    );
                    p.insert(
                        Value::String("interval".to_string()),
                        Value::Number(86400u64.into()),
                    );
                    rp_map.insert(Value::String(name), Value::Mapping(p));
                }
            }
        }

        if !additions.rules.is_empty() {
            let rules_key = Value::String("rules".to_string());
            let existing = map
                .remove(&rules_key)
                .and_then(|v| v.as_sequence().cloned())
                .unwrap_or_default();
            let mut merged: Vec<Value> = additions
                .rules
                .into_iter()
                .map(Value::String)
                .collect();
            merged.extend(existing);
            map.insert(rules_key, Value::Sequence(merged));
        }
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

/// 原地更新 clash-verge.yaml 的节点名与策略组引用，同时确保剥离任何临时测试组/监听端口
pub fn update_runtime_yaml(
    runtime_yaml: &Path,
    tag_map: &HashMap<String, String>,
) -> Result<(String, HashMap<String, String>)> {
    let mut doc = read_yaml_file(runtime_yaml)?;
    let mut rename_map = HashMap::new();

    if let Some(proxies) = doc.get_mut("proxies").and_then(|v| v.as_sequence_mut()) {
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
    let tmp = runtime_yaml.with_extension("yaml.purity.tmp");
    fs::write(&tmp, &serialized)?;
    fs::rename(&tmp, runtime_yaml)?;
    Ok((serialized, rename_map))
}
