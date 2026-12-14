use regex::Regex;
use std::sync::OnceLock;

use crate::checker::country::format_location_segment;
use crate::config::SourceMode;

#[derive(Debug, Clone, Default)]
pub struct SourceCheckResult {
    pub success: bool,
    pub ip: Option<String>,
    pub country_code: Option<String>,
    pub score: Option<f64>,
    pub is_residential: Option<bool>,
    pub is_broadcast: Option<bool>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportBucket {
    ResidentialNative,
    ResidentialBroadcast,
    DatacenterNative,
    DatacenterBroadcast,
    Timeout,
}

/// 同时兼容旧版【...】标签与新版 |...|...|...（单球或双球）标签
pub const JS_SUFFIX_RE_PATTERN: &str = r"(?:\s*【[^】]*】|\s*\|[^|]+\|[🔵🟢🟡🟠🔴⚪][^|]*\|[🔵🟢🟡🟠🔴⚪](?:住宅原生|注册养号|AI日用|只流媒体|机房广播|超时|未知))+\s*$";

fn suffix_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(JS_SUFFIX_RE_PATTERN).expect("valid suffix regex"))
}

pub fn strip_tag(name: &str) -> String {
    suffix_regex().replace_all(name, "").trim().to_string()
}

pub fn format_score_token(res: Option<&SourceCheckResult>) -> String {
    let Some(r) = res else {
        return "⚪✕".to_string();
    };
    if !r.success {
        return "⚪✕".to_string();
    }
    let Some(val) = r.score else {
        return "⚪✕".to_string();
    };
    let num = val.round() as i64;
    let ball = if val <= 15.0 {
        "🔵"
    } else if val <= 30.0 {
        "🟢"
    } else if val <= 50.0 {
        "🟡"
    } else if val <= 70.0 {
        "🟠"
    } else {
        "🔴"
    };
    format!("{ball}{num}")
}

pub fn classify_bucket(
    ippure: &SourceCheckResult,
    ping0: Option<&SourceCheckResult>,
) -> ReportBucket {
    let picked = [Some(ippure), ping0]
        .into_iter()
        .flatten()
        .find_map(|entry| {
            if entry.success {
                match (entry.is_residential, entry.is_broadcast) {
                    (Some(res), Some(brd)) => Some((res, brd)),
                    _ => None,
                }
            } else {
                None
            }
        });

    match picked {
        Some((true, false)) => ReportBucket::ResidentialNative,
        Some((true, true)) => ReportBucket::ResidentialBroadcast,
        Some((false, false)) => ReportBucket::DatacenterNative,
        Some((false, true)) => ReportBucket::DatacenterBroadcast,
        None => ReportBucket::Timeout,
    }
}

pub fn clash_scene_label(bucket: ReportBucket) -> &'static str {
    match bucket {
        ReportBucket::ResidentialNative => "🟢住宅原生",
        ReportBucket::ResidentialBroadcast => "🟡注册养号",
        ReportBucket::DatacenterNative => "🟠只流媒体",
        ReportBucket::DatacenterBroadcast => "🔴机房广播",
        ReportBucket::Timeout => "⚪超时",
    }
}

/// 生成写入 Clash Verge 的节点后缀：
/// - 仅 IPPure 极速（默认，单球）： ` |✓|🔵4|🟢住宅原生`
/// - IPPure + Ping0 双源（双球）： ` |✓|🔵4 🔵10|🟢住宅原生`
pub fn format_node_tag(
    base_name: &str,
    mode: &SourceMode,
    ippure: &SourceCheckResult,
    ping0: Option<&SourceCheckResult>,
) -> (String, ReportBucket) {
    let loc = format_location_segment(base_name, ippure.country_code.as_deref());
    let ip_tok = format_score_token(Some(ippure));
    let bucket = classify_bucket(ippure, ping0);
    let scene = clash_scene_label(bucket);

    let scores = match mode {
        SourceMode::Ippure => ip_tok,
        SourceMode::Both => {
            let p0_tok = format_score_token(ping0);
            format!("{ip_tok} {p0_tok}")
        }
    };

    (format!(" |{loc}|{scores}|{scene}"), bucket)
}
