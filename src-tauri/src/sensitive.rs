use serde::{Deserialize, Serialize};
use std::collections::HashSet;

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

#[derive(Debug, Clone)]
pub struct MihomoRejectAdditions {
    /// (provider_name, url)
    pub providers: Vec<(String, String)>,
    /// 完整的 Mihomo 规则行（均以 ,REJECT 结尾）
    pub rules: Vec<String>,
}

/// 将用户勾选的 Loon 通用底座敏感策略组转换为 Mihomo 临时 REJECT 规则与 rule-providers
pub fn build_mihomo_reject_additions(selected_ids: &[String]) -> MihomoRejectAdditions {
    let selected: HashSet<&str> = selected_ids.iter().map(|s| s.as_str()).collect();
    let mut providers = Vec::new();
    let mut rules = Vec::new();

    for group in list_groups() {
        if !selected.contains(group.id.as_str()) {
            continue;
        }
        for raw_rule in &group.inline_rules {
            let normalized = raw_rule.replace("(PROTOCOL,TCP)", "(NETWORK,TCP)");
            rules.push(format!("{normalized},REJECT"));
        }
        for (idx, url) in group.remote_rules.iter().enumerate() {
            let safe_id: String = group
                .id
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
                .collect();
            let provider_name = format!("__purity_reject_{safe_id}_{idx}__");
            providers.push((provider_name.clone(), url.clone()));
            rules.push(format!("RULE-SET,{provider_name},REJECT"));
        }
    }

    MihomoRejectAdditions { providers, rules }
}
