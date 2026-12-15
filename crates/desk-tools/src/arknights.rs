use desk_core::error::DeskError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ArknightsOperatorInfo {
    pub id: String,
    pub name_zh: String,
    pub name_en: String,
    pub rarity: u8,
    pub role: String,
    pub downloaded: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DownloadOperatorReq {
    pub char_id: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DownloadOperatorResp {
    pub ok: bool,
    pub resolved_id: String,
    pub name_zh: String,
}

const ARK_MODELS_HOSTS: &[&str] = &[
    "https://cdn.jsdelivr.net/gh/isHarryh/Ark-Models@main/models",
    "https://raw.githubusercontent.com/isHarryh/Ark-Models/main/models",
];

const ARK_INDEX_URLS: &[&str] = &[
    "https://cdn.jsdelivr.net/gh/isHarryh/Ark-Models@main/models_data.json",
    "https://raw.githubusercontent.com/isHarryh/Ark-Models/main/models_data.json",
];

const HOSTS: &[&str] = &[
    "https://raw.githubusercontent.com/fexli/ArknightsResource/main",
    "https://cdn.jsdelivr.net/gh/fexli/ArknightsResource@main",
];

pub fn cache_root() -> PathBuf {
    PathBuf::from("local_ark_cache")
}

pub fn is_valid_char_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn is_downloaded(char_id: &str) -> bool {
    let dir = cache_root().join(char_id);
    dir.join(format!("{char_id}.skel")).is_file()
        && dir.join(format!("{char_id}.atlas")).is_file()
        && dir.join(format!("{char_id}.png")).is_file()
}

/// Curated popular operators with common Chinese aliases / nicknames.
const CURATED_RAW: &[(&str, &str, &str, u8, &str, &str)] = &[
    (
        "char_002_amiya",
        "阿米娅",
        "Amiya",
        5,
        "术师 / 罗德岛领袖",
        "阿米亚 驴 兔兔",
    ),
    (
        "char_350_surtr",
        "史尔特尔",
        "Surtr",
        6,
        "近卫 / 莱瓦汀",
        "42 42姐 奶奶",
    ),
    (
        "char_1035_wisdel",
        "维什戴尔",
        "Wiš'adel",
        6,
        "狙击 / 投掷手",
        "维仕戴尔 ew w异格 异格w",
    ),
    (
        "char_103_angel",
        "能天使",
        "Exusiai",
        6,
        "狙击 / 企鹅物流",
        "阿能 苹果派",
    ),
    (
        "char_172_svrash",
        "银灰",
        "SilverAsh",
        6,
        "近卫 / 喀兰贸易",
        "银老板 真银斩",
    ),
    (
        "char_180_amgoat",
        "艾雅法拉",
        "Eyjafjalla",
        6,
        "术师 / 火山",
        "小羊 羊",
    ),
    (
        "char_293_thorns",
        "棘刺",
        "Thorns",
        6,
        "近卫 / 领主",
        "海胆",
    ),
    (
        "char_377_gdglow",
        "澄闪",
        "Goldenglow",
        6,
        "术师 / 驭械",
        "粉毛 澄闪闪",
    ),
    (
        "char_4064_mlynar",
        "玛恩纳",
        "Mlynar",
        6,
        "近卫 / 解放者",
        "叔叔 舅舅",
    ),
    ("char_113_cqbw", "W", "W", 6, "狙击 / 爆破", "w 达不溜"),
    (
        "char_263_skadi",
        "斯卡蒂",
        "Skadi",
        6,
        "近卫 / 深海猎人",
        "蒂蒂 虎鲸",
    ),
    (
        "char_1012_skadi2",
        "浊心斯卡蒂",
        "Skadi Alter",
        6,
        "辅助 / 吟游者",
        "红蒂 浊蒂",
    ),
    (
        "char_102_texas",
        "德克萨斯",
        "Texas",
        5,
        "先锋 / 企鹅物流",
        "德狗",
    ),
    (
        "char_1028_texas2",
        "缄默德克萨斯",
        "Texas Alter",
        6,
        "特种 / 处决者",
        "翼德 异格德克萨斯",
    ),
    (
        "char_140_whitew",
        "拉普兰德",
        "Lappland",
        5,
        "近卫 / 领主",
        "拉狗",
    ),
    (
        "char_010_chen",
        "陈",
        "Ch'en",
        6,
        "近卫 / 龙门近卫局",
        "陈sir 老陈",
    ),
    (
        "char_003_kalts",
        "凯尔希",
        "Kal'tsit",
        6,
        "医疗 / Mon3tr",
        "老女人 凯太后",
    ),
    (
        "char_311_mudrok",
        "泥岩",
        "Mudrock",
        6,
        "重装 / 绝食",
        "大锤",
    ),
    (
        "char_358_lisa",
        "铃兰",
        "Suzuran",
        6,
        "辅助 / 凝滞",
        "我们的光",
    ),
    (
        "char_202_demkni",
        "塞雷娅",
        "Saria",
        6,
        "重装 / 莱茵生命",
        "塞爹",
    ),
    ("char_2014_nian", "年", "Nian", 6, "重装 / 岁", "年糕"),
    ("char_2015_dusk", "夕", "Dusk", 6, "术师 / 岁", "小自在"),
    ("char_2023_ling", "令", "Ling", 6, "辅助 / 岁", "令姐"),
    ("char_2025_shu", "黍", "Shu", 6, "重装 / 岁", "黍姐 种田"),
    (
        "char_4133_logos",
        "逻各斯",
        "Logos",
        6,
        "术师 / 萨卡兹",
        "大弟 逻",
    ),
    (
        "char_4087_ines",
        "伊内丝",
        "Ines",
        6,
        "先锋 / 情报官",
        "影哨",
    ),
    (
        "char_2012_typhon",
        "提丰",
        "Typhon",
        6,
        "狙击 / 猎手",
        "大弓",
    ),
    (
        "char_472_pasngr",
        "异客",
        "Passenger",
        6,
        "术师 / 链术师",
        "神 雷电法王",
    ),
    (
        "char_264_f12yin",
        "山",
        "Mountain",
        6,
        "近卫 / 斗士",
        "白虎",
    ),
    ("char_017_huang", "煌", "Blaze", 6, "近卫 / 强攻", "电锯"),
    (
        "char_250_phatom",
        "傀影",
        "Phantom",
        6,
        "特种 / 处决者",
        "小莫",
    ),
    (
        "char_213_mostma",
        "莫斯提马",
        "Mostima",
        6,
        "术师 / 扩散",
        "蓝天使",
    ),
];

#[derive(Debug, Deserialize)]
struct ArkModelsIndex {
    data: BTreeMap<String, ArkModelsEntry>,
}

#[derive(Debug, Deserialize)]
struct ArkModelsEntry {
    #[serde(rename = "assetId")]
    asset_id: Option<String>,
    #[serde(rename = "type")]
    entry_type: Option<String>,
    name: Option<String>,
    appellation: Option<String>,
    #[serde(rename = "skinGroupName")]
    skin_group_name: Option<String>,
}

fn load_cached_full_index() -> Vec<ArknightsOperatorInfo> {
    let idx_path = cache_root().join("models_data.json");
    let Ok(text) = std::fs::read_to_string(&idx_path) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<ArkModelsIndex>(&text) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for entry in parsed.data.values() {
        if entry.entry_type.as_deref() != Some("Operator") {
            continue;
        }
        // Only default base operator skin so results stay clean
        if entry.skin_group_name.as_deref() != Some("默认服装") {
            continue;
        }
        let Some(asset_id) = entry.asset_id.as_deref() else {
            continue;
        };
        let char_id = asset_id.strip_prefix("build_").unwrap_or(asset_id);
        if !is_valid_char_id(char_id) || !seen.insert(char_id.to_string()) {
            continue;
        }
        let zh = entry.name.clone().unwrap_or_else(|| char_id.to_string());
        let en = entry.appellation.clone().unwrap_or_else(|| zh.clone());
        out.push(ArknightsOperatorInfo {
            id: char_id.to_string(),
            name_zh: zh,
            name_en: en,
            rarity: 6,
            role: "干员 / 宿舍 Q 版".to_string(),
            downloaded: is_downloaded(char_id),
        });
    }
    out
}

async fn ensure_full_index_cached() {
    let idx_path = cache_root().join("models_data.json");
    if idx_path.is_file() {
        return;
    }
    let Ok(client) = reqwest::Client::builder()
        .user_agent("LilycoDesk-IndexSync/1.0")
        .timeout(std::time::Duration::from_secs(12))
        .build()
    else {
        return;
    };
    for url in ARK_INDEX_URLS {
        if let Some(bytes) = fetch_bytes(&client, url).await {
            let _ = std::fs::create_dir_all(cache_root());
            let _ = std::fs::write(&idx_path, bytes);
            return;
        }
    }
}

pub fn curated_catalog() -> Vec<ArknightsOperatorInfo> {
    let mut list: Vec<ArknightsOperatorInfo> = CURATED_RAW
        .iter()
        .map(|(id, zh, en, rarity, role, _)| ArknightsOperatorInfo {
            id: (*id).to_string(),
            name_zh: (*zh).to_string(),
            name_en: (*en).to_string(),
            rarity: *rarity,
            role: (*role).to_string(),
            downloaded: is_downloaded(id),
        })
        .collect();

    if let Ok(entries) = std::fs::read_dir(cache_root()) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if is_downloaded(name) && !list.iter().any(|x| x.id == name) {
                    list.push(ArknightsOperatorInfo {
                        id: name.to_string(),
                        name_zh: name.to_string(),
                        name_en: name.to_string(),
                        rarity: 6,
                        role: "已下载干员".to_string(),
                        downloaded: true,
                    });
                }
            }
        }
    }

    list
}

fn fuzzy_score(query: &str, candidate: &str) -> u32 {
    let q = query.trim().to_lowercase();
    let c = candidate.trim().to_lowercase();
    if q.is_empty() || c.is_empty() {
        return 0;
    }
    if q == c {
        return 100;
    }
    if c.contains(&q) || q.contains(&c) {
        return 82;
    }
    // Character-overlap similarity (handles typos like "维仕戴尔" -> "维什戴尔" = 75!)
    let q_chars: Vec<char> = q.chars().collect();
    let c_chars: Vec<char> = c.chars().collect();
    let matched = q_chars.iter().filter(|ch| c_chars.contains(ch)).count();
    let denom = q_chars.len().max(c_chars.len()).max(1);
    let ratio = (matched * 100) / denom;
    if ratio >= 50 {
        ratio as u32
    } else {
        0
    }
}

/// Search operators by Chinese name, nickname, fuzzy typo (e.g. "维仕戴尔"), English name, or char_id.
pub async fn search_operators(query: &str) -> Vec<ArknightsOperatorInfo> {
    let q = query.trim();
    if q.is_empty() {
        return curated_catalog();
    }
    ensure_full_index_cached().await;

    let mut scored: Vec<(u32, ArknightsOperatorInfo)> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (id, zh, en, rarity, role, aliases) in CURATED_RAW {
        let mut best = fuzzy_score(q, id)
            .max(fuzzy_score(q, zh))
            .max(fuzzy_score(q, en));
        for alias in aliases.split_whitespace() {
            best = best.max(fuzzy_score(q, alias));
        }
        if best > 0 && seen.insert((*id).to_string()) {
            scored.push((
                best + 2, // slight priority for curated popular operators
                ArknightsOperatorInfo {
                    id: (*id).to_string(),
                    name_zh: (*zh).to_string(),
                    name_en: (*en).to_string(),
                    rarity: *rarity,
                    role: (*role).to_string(),
                    downloaded: is_downloaded(id),
                },
            ));
        }
    }

    for op in load_cached_full_index() {
        if seen.contains(&op.id) {
            continue;
        }
        let best = fuzzy_score(q, &op.id)
            .max(fuzzy_score(q, &op.name_zh))
            .max(fuzzy_score(q, &op.name_en));
        if best > 0 && seen.insert(op.id.clone()) {
            scored.push((best, op));
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    scored.into_iter().take(16).map(|(_, op)| op).collect()
}

/// Resolve any user input (Chinese name, typo like "维仕戴尔", English name, or char_xxx ID)
/// to `(char_id, name_zh)`.
pub async fn resolve_operator_query(input: &str) -> Result<(String, String), DeskError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "char_id".to_string(),
            reason: "请输入干员中文名或 ID（如：维什戴尔 / 银灰 / char_172_svrash）".to_string(),
        });
    }
    if trimmed.starts_with("char_") && is_valid_char_id(trimmed) {
        let found = curated_catalog().into_iter().find(|o| o.id == trimmed);
        let zh = found
            .map(|o| o.name_zh)
            .unwrap_or_else(|| trimmed.to_string());
        return Ok((trimmed.to_string(), zh));
    }

    let matches = search_operators(trimmed).await;
    if let Some(top) = matches.into_iter().next() {
        return Ok((top.id, top.name_zh));
    }

    Err(DeskError::InvalidInput {
        field: "char_id".to_string(),
        reason: format!(
            "未找到匹配「{trimmed}」的干员，请尝试中文名（如 维什戴尔 / 银灰 / 令）或完整 ID"
        ),
    })
}

async fn fetch_bytes(client: &reqwest::Client, url: &str) -> Option<Vec<u8>> {
    let res = client.get(url).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let bytes = res.bytes().await.ok()?;
    if bytes.len() < 40 {
        return None;
    }
    Some(bytes.to_vec())
}

/// Download any Arknights operator Spine 3.8 model (.skel + .atlas + .png)
/// accepting Chinese name, fuzzy typo, English name, or raw `char_xxx` ID.
pub async fn download_operator(query_or_id: &str) -> Result<(String, String, PathBuf), DeskError> {
    let (char_id, name_zh) = resolve_operator_query(query_or_id).await?;
    let dir = cache_root().join(&char_id);
    if is_downloaded(&char_id) {
        return Ok((char_id, name_zh, dir));
    }

    let client = reqwest::Client::builder()
        .user_agent("LilycoDesk-LocalModSync/1.0")
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|e| DeskError::NetworkProbe {
            host: "isHarryh/Ark-Models".to_string(),
            reason: format!("http client error: {e}"),
        })?;

    // 1. Prefer Dorm/Base chibi from isHarryh/Ark-Models (Relax / Move / Sit / Sleep / Interact!)
    let short_id = char_id.strip_prefix("char_").unwrap_or(&char_id);
    for host in ARK_MODELS_HOSTS {
        let base = format!("{host}/{short_id}/build_{char_id}");
        let skel = fetch_bytes(&client, &format!("{base}.skel")).await;
        let atlas = fetch_bytes(&client, &format!("{base}.atlas")).await;
        let png = fetch_bytes(&client, &format!("{base}.png")).await;
        if let (Some(skel_b), Some(atlas_b), Some(png_b)) = (skel, atlas, png) {
            std::fs::create_dir_all(&dir).map_err(|e| DeskError::Storage {
                reason: format!("create cache dir: {e}"),
            })?;
            std::fs::write(dir.join(format!("{char_id}.skel")), skel_b).map_err(|e| {
                DeskError::Storage {
                    reason: format!("write skel: {e}"),
                }
            })?;
            std::fs::write(dir.join(format!("{char_id}.atlas")), atlas_b).map_err(|e| {
                DeskError::Storage {
                    reason: format!("write atlas: {e}"),
                }
            })?;
            std::fs::write(dir.join(format!("{char_id}.png")), png_b).map_err(|e| {
                DeskError::Storage {
                    reason: format!("write png: {e}"),
                }
            })?;
            return Ok((char_id, name_zh, dir));
        }
    }

    // 2. Fallback to combat skeleton from fexli/ArknightsResource
    let candidates = [format!("build_{char_id}"), char_id.clone()];
    let subdirs = ["Front", "Spine", "Back"];

    for host in HOSTS {
        for sub in subdirs {
            for file_stem in &candidates {
                let base = format!("{host}/spine/{char_id}/{char_id}/{sub}/{file_stem}");
                let skel = fetch_bytes(&client, &format!("{base}.skel")).await;
                let atlas = fetch_bytes(&client, &format!("{base}.atlas")).await;
                let png = fetch_bytes(&client, &format!("{base}.png")).await;

                if let (Some(skel_b), Some(atlas_b), Some(png_b)) = (skel, atlas, png) {
                    std::fs::create_dir_all(&dir).map_err(|e| DeskError::Storage {
                        reason: format!("create cache dir: {e}"),
                    })?;
                    std::fs::write(dir.join(format!("{char_id}.skel")), skel_b).map_err(|e| {
                        DeskError::Storage {
                            reason: format!("write skel: {e}"),
                        }
                    })?;
                    std::fs::write(dir.join(format!("{char_id}.atlas")), atlas_b).map_err(|e| {
                        DeskError::Storage {
                            reason: format!("write atlas: {e}"),
                        }
                    })?;
                    std::fs::write(dir.join(format!("{char_id}.png")), png_b).map_err(|e| {
                        DeskError::Storage {
                            reason: format!("write png: {e}"),
                        }
                    })?;
                    return Ok((char_id, name_zh, dir));
                }
            }
        }
    }

    Err(DeskError::InvalidInput {
        field: "char_id".to_string(),
        reason: format!("未能在镜像源找到 {name_zh} ({char_id}) 的骨骼资源"),
    })
}

pub fn safe_asset_path(char_id: &str, filename: &str) -> Option<PathBuf> {
    if !is_valid_char_id(char_id) {
        return None;
    }
    if filename.contains("..") || filename.contains('/') || filename.contains('\\') {
        return None;
    }
    let path = cache_root().join(char_id).join(filename);
    if Path::new(&path).is_file() {
        Some(path)
    } else {
        None
    }
}
