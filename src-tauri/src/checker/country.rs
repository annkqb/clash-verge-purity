/// ISO 3166-1 alpha-2 -> 中文短名（落地不一致时显示中文，避免看不懂缩写）
pub fn country_zh(code: &str) -> Option<&'static str> {
    match code {
        "AD" => Some("安道尔"), "AE" => Some("阿联酋"), "AF" => Some("阿富汗"),
        "AG" => Some("安提瓜"), "AL" => Some("阿尔巴尼亚"), "AM" => Some("亚美尼亚"),
        "AO" => Some("安哥拉"), "AQ" => Some("南极洲"), "AR" => Some("阿根廷"),
        "AT" => Some("奥地利"), "AU" => Some("澳大利亚"), "AW" => Some("阿鲁巴"),
        "AZ" => Some("阿塞拜疆"), "BA" => Some("波黑"), "BB" => Some("巴巴多斯"),
        "BD" => Some("孟加拉"), "BE" => Some("比利时"), "BF" => Some("布基纳法索"),
        "BG" => Some("保加利亚"), "BH" => Some("巴林"), "BI" => Some("布隆迪"),
        "BJ" => Some("贝宁"), "BM" => Some("百慕大"), "BN" => Some("文莱"),
        "BO" => Some("玻利维亚"), "BR" => Some("巴西"), "BS" => Some("巴哈马"),
        "BT" => Some("不丹"), "BW" => Some("博茨瓦纳"), "BY" => Some("白俄罗斯"),
        "BZ" => Some("伯利兹"), "CA" => Some("加拿大"), "CD" => Some("刚果金"),
        "CF" => Some("中非"), "CG" => Some("刚果布"), "CH" => Some("瑞士"),
        "CI" => Some("科特迪瓦"), "CL" => Some("智利"), "CM" => Some("喀麦隆"),
        "CN" => Some("中国"), "CO" => Some("哥伦比亚"), "CR" => Some("哥斯达黎加"),
        "CU" => Some("古巴"), "CV" => Some("佛得角"), "CW" => Some("库拉索"),
        "CY" => Some("塞浦路斯"), "CZ" => Some("捷克"), "DE" => Some("德国"),
        "DJ" => Some("吉布提"), "DK" => Some("丹麦"), "DM" => Some("多米尼克"),
        "DO" => Some("多米尼加"), "DZ" => Some("阿尔及利亚"), "EC" => Some("厄瓜多尔"),
        "EE" => Some("爱沙尼亚"), "EG" => Some("埃及"), "ER" => Some("厄立特里亚"),
        "ES" => Some("西班牙"), "ET" => Some("埃塞俄比亚"), "FI" => Some("芬兰"),
        "FJ" => Some("斐济"), "FO" => Some("法罗群岛"), "FR" => Some("法国"),
        "GA" => Some("加蓬"), "GB" | "UK" => Some("英国"), "GD" => Some("格林纳达"),
        "GE" => Some("格鲁吉亚"), "GF" => Some("法属圭亚那"), "GG" => Some("根西"),
        "GH" => Some("加纳"), "GI" => Some("直布罗陀"), "GL" => Some("格陵兰"),
        "GM" => Some("冈比亚"), "GN" => Some("几内亚"), "GP" => Some("瓜德罗普"),
        "GQ" => Some("赤道几内亚"), "GR" => Some("希腊"), "GT" => Some("危地马拉"),
        "GU" => Some("关岛"), "GW" => Some("几内亚比绍"), "GY" => Some("圭亚那"),
        "HK" => Some("香港"), "HN" => Some("洪都拉斯"), "HR" => Some("克罗地亚"),
        "HT" => Some("海地"), "HU" => Some("匈牙利"), "ID" => Some("印尼"),
        "IE" => Some("爱尔兰"), "IL" => Some("以色列"), "IM" => Some("马恩岛"),
        "IN" => Some("印度"), "IQ" => Some("伊拉克"), "IR" => Some("伊朗"),
        "IS" => Some("冰岛"), "IT" => Some("意大利"), "JE" => Some("泽西"),
        "JM" => Some("牙买加"), "JO" => Some("约旦"), "JP" => Some("日本"),
        "KE" => Some("肯尼亚"), "KG" => Some("吉尔吉斯"), "KH" => Some("柬埔寨"),
        "KM" => Some("科摩罗"), "KN" => Some("圣基茨"), "KP" => Some("朝鲜"),
        "KR" => Some("韩国"), "KW" => Some("科威特"), "KY" => Some("开曼"),
        "KZ" => Some("哈萨克"), "LA" => Some("老挝"), "LB" => Some("黎巴嫩"),
        "LC" => Some("圣卢西亚"), "LI" => Some("列支敦士登"), "LK" => Some("斯里兰卡"),
        "LR" => Some("利比里亚"), "LS" => Some("莱索托"), "LT" => Some("立陶宛"),
        "LU" => Some("卢森堡"), "LV" => Some("拉脱维亚"), "LY" => Some("利比亚"),
        "MA" => Some("摩洛哥"), "MC" => Some("摩纳哥"), "MD" => Some("摩尔多瓦"),
        "ME" => Some("黑山"), "MG" => Some("马达加斯加"), "MK" => Some("北马其顿"),
        "ML" => Some("马里"), "MM" => Some("缅甸"), "MN" => Some("蒙古"),
        "MO" => Some("澳门"), "MQ" => Some("马提尼克"), "MR" => Some("毛里塔尼亚"),
        "MT" => Some("马耳他"), "MU" => Some("毛里求斯"), "MV" => Some("马尔代夫"),
        "MW" => Some("马拉维"), "MX" => Some("墨西哥"), "MY" => Some("马来西亚"),
        "MZ" => Some("莫桑比克"), "NA" => Some("纳米比亚"), "NC" => Some("新喀里多尼亚"),
        "NE" => Some("尼日尔"), "NG" => Some("尼日利亚"), "NI" => Some("尼加拉瓜"),
        "NL" => Some("荷兰"), "NO" => Some("挪威"), "NP" => Some("尼泊尔"),
        "NZ" => Some("新西兰"), "OM" => Some("阿曼"), "PA" => Some("巴拿马"),
        "PE" => Some("秘鲁"), "PF" => Some("波利尼西亚"), "PG" => Some("巴新"),
        "PH" => Some("菲律宾"), "PK" => Some("巴基斯坦"), "PL" => Some("波兰"),
        "PR" => Some("波多黎各"), "PS" => Some("巴勒斯坦"), "PT" => Some("葡萄牙"),
        "PY" => Some("巴拉圭"), "QA" => Some("卡塔尔"), "RE" => Some("留尼汪"),
        "RO" => Some("罗马尼亚"), "RS" => Some("塞尔维亚"), "RU" => Some("俄罗斯"),
        "RW" => Some("卢旺达"), "SA" => Some("沙特"), "SB" => Some("所罗门"),
        "SC" => Some("塞舌尔"), "SD" => Some("苏丹"), "SE" => Some("瑞典"),
        "SG" => Some("新加坡"), "SI" => Some("斯洛文尼亚"), "SK" => Some("斯洛伐克"),
        "SL" => Some("塞拉利昂"), "SM" => Some("圣马力诺"), "SN" => Some("塞内加尔"),
        "SO" => Some("索马里"), "SR" => Some("苏里南"), "SV" => Some("萨尔瓦多"),
        "SY" => Some("叙利亚"), "SZ" => Some("斯威士兰"), "TD" => Some("乍得"),
        "TG" => Some("多哥"), "TH" => Some("泰国"), "TJ" => Some("塔吉克"),
        "TL" => Some("东帝汶"), "TM" => Some("土库曼"), "TN" => Some("突尼斯"),
        "TO" => Some("汤加"), "TR" => Some("土耳其"), "TT" => Some("特立尼达"),
        "TW" => Some("台湾"), "TZ" => Some("坦桑尼亚"), "UA" => Some("乌克兰"),
        "UG" => Some("乌干达"), "US" => Some("美国"), "UY" => Some("乌拉圭"),
        "UZ" => Some("乌兹别克"), "VA" => Some("梵蒂冈"), "VE" => Some("委内瑞拉"),
        "VG" => Some("英属维尔京"), "VI" => Some("美属维尔京"), "VN" => Some("越南"),
        "YE" => Some("也门"), "ZA" => Some("南非"), "ZM" => Some("赞比亚"),
        "ZW" => Some("津巴布韦"),
        _ => None,
    }
}

const SPECIAL_OVERRIDES: &[(&str, &str)] = &[
    ("台湾", "TW"), ("台灣", "TW"), ("台北", "TW"), ("台中", "TW"), ("高雄", "TW"),
    ("香港", "HK"), ("澳门", "MO"), ("澳門", "MO"),
];

const REGION_KEYWORDS: &[(&str, &str)] = &[
    ("新加坡", "SG"), ("狮城", "SG"),
    ("日本", "JP"), ("东京", "JP"), ("大阪", "JP"), ("埼玉", "JP"),
    ("美国", "US"), ("美國", "US"), ("洛杉矶", "US"), ("圣何塞", "US"), ("西雅图", "US"),
    ("纽约", "US"), ("芝加哥", "US"), ("达拉斯", "US"), ("硅谷", "US"),
    ("韩国", "KR"), ("韓國", "KR"), ("首尔", "KR"), ("春川", "KR"),
    ("英国", "GB"), ("英國", "GB"), ("伦敦", "GB"),
    ("德国", "DE"), ("德國", "DE"), ("法兰克福", "DE"),
    ("法国", "FR"), ("法國", "FR"), ("巴黎", "FR"),
    ("荷兰", "NL"), ("荷蘭", "NL"), ("阿姆斯特丹", "NL"),
    ("加拿大", "CA"), ("多伦多", "CA"), ("温哥华", "CA"),
    ("澳大利亚", "AU"), ("澳洲", "AU"), ("悉尼", "AU"), ("墨尔本", "AU"),
    ("迪拜", "AE"), ("阿联酋", "AE"), ("奧地利", "AT"), ("奥地利", "AT"),
    ("拉脫维亚", "LV"), ("拉脱维亚", "LV"), ("乌茲別克", "UZ"), ("乌兹别克", "UZ"),
    ("印度尼西亚", "ID"), ("印尼", "ID"), ("沙特阿拉伯", "SA"), ("沙特", "SA"),
    ("蒙古国", "MN"), ("蒙古", "MN"), ("孟加拉国", "BD"), ("孟加拉", "BD"),
    ("格陵兰岛", "GL"), ("格陵兰", "GL"), ("俄罗斯", "RU"), ("土耳其", "TR"),
    ("菲律宾", "PH"), ("马来西亚", "MY"), ("泰国", "TH"), ("越南", "VN"),
    ("印度", "IN"), ("巴西", "BR"), ("阿根廷", "AR"), ("墨西哥", "MX"),
    ("瑞士", "CH"), ("瑞典", "SE"), ("意大利", "IT"), ("西班牙", "ES"),
    ("波兰", "PL"), ("爱尔兰", "IE"), ("以色列", "IL"), ("南非", "ZA"),
    ("新西兰", "NZ"), ("南极洲", "AQ"), ("朝鲜", "KP"),
];

fn extract_flag_code(name: &str) -> Option<String> {
    let chars: Vec<char> = name.chars().collect();
    for pair in chars.windows(2) {
        let c1 = pair[0] as u32;
        let c2 = pair[1] as u32;
        if (0x1F1E6..=0x1F1FF).contains(&c1) && (0x1F1E6..=0x1F1FF).contains(&c2) {
            let a = char::from_u32(c1 - 0x1F1E6 + ('A' as u32))?;
            let b = char::from_u32(c2 - 0x1F1E6 + ('A' as u32))?;
            let mut code = String::with_capacity(2);
            code.push(a);
            code.push(b);
            if code == "UK" {
                return Some("GB".to_string());
            }
            return Some(code);
        }
    }
    None
}

pub fn normalize_country_code(code: Option<&str>) -> Option<String> {
    let c = code?.trim().to_uppercase();
    if c.is_empty() {
        return None;
    }
    if c == "UK" {
        Some("GB".to_string())
    } else {
        Some(c)
    }
}

pub fn infer_expected_country_code(base_name: &str) -> Option<String> {
    for &(kw, code) in SPECIAL_OVERRIDES {
        if base_name.contains(kw) {
            return Some(code.to_string());
        }
    }
    if let Some(flag) = extract_flag_code(base_name) {
        return Some(flag);
    }
    for &(kw, code) in REGION_KEYWORDS {
        if base_name.contains(kw) {
            return Some(code.to_string());
        }
    }
    None
}

/// 落地一致返回 "✓"；不一致返回中文国名；未获取到返回 "?"
pub fn format_location_segment(base_name: &str, actual_code: Option<&str>) -> String {
    let Some(actual) = normalize_country_code(actual_code) else {
        return "?".to_string();
    };
    if let Some(expected) = infer_expected_country_code(base_name) {
        if expected == actual {
            return "✓".to_string();
        }
    }
    country_zh(&actual)
        .map(|s| s.to_string())
        .unwrap_or(actual)
}
