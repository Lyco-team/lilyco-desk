use desk_core::error::DeskError;
use serde::{Deserialize, Serialize};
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

const ARK_MODELS_HOSTS: &[&str] = &[
    "https://cdn.jsdelivr.net/gh/isHarryh/Ark-Models@main/models",
    "https://raw.githubusercontent.com/isHarryh/Ark-Models/main/models",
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

pub fn curated_catalog() -> Vec<ArknightsOperatorInfo> {
    let raw: &[(&str, &str, &str, u8, &str)] = &[
        ("char_002_amiya", "阿米娅", "Amiya", 5, "术师 / 罗德岛领袖"),
        ("char_350_surtr", "史尔特尔 (42姐)", "Surtr", 6, "近卫 / 莱瓦汀"),
        ("char_103_angel", "能天使", "Exusiai", 6, "狙击 / 企鹅物流"),
        ("char_172_svrash", "银灰", "SilverAsh", 6, "近卫 / 喀兰贸易"),
        ("char_180_amgoat", "艾雅法拉", "Eyjafjalla", 6, "术师 / 火山"),
        ("char_293_thorns", "棘刺", "Thorns", 6, "近卫 / 领主"),
        ("char_377_gdglow", "澄闪", "Goldenglow", 6, "术师 / 驭械"),
        ("char_4064_mlynar", "玛恩纳", "Mlynar", 6, "近卫 / 解放者"),
        ("char_113_cqbw", "W", "W", 6, "狙击 / 爆破"),
        ("char_263_skadi", "斯卡蒂", "Skadi", 6, "近卫 / 深海猎人"),
        ("char_102_texas", "德克萨斯", "Texas", 5, "先锋 / 企鹅物流"),
        ("char_140_whitew", "拉普兰德", "Lappland", 5, "近卫 / 领主"),
        ("char_010_chen", "陈", "Ch'en", 6, "近卫 / 龙门近卫局"),
        ("char_003_kalts", "凯尔希", "Kal'tsit", 6, "医疗 / Mon3tr"),
        ("char_311_mudrok", "泥岩", "Mudrock", 6, "重装 / 绝食"),
        ("char_358_lisa", "铃兰", "Suzuran", 6, "辅助 / 凝滞"),
        ("char_1012_skadi2", "浊心斯卡蒂", "Skadi Alter", 6, "辅助 / 吟游者"),
        ("char_1028_texas2", "缄默德克萨斯", "Texas Alter", 6, "特种 / 处决者"),
        ("char_1035_wisdel", "维什戴尔", "Wiš'adel", 6, "狙击 / 投掷手"),
    ];

    let mut list: Vec<ArknightsOperatorInfo> = raw
        .iter()
        .map(|(id, zh, en, rarity, role)| ArknightsOperatorInfo {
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
                        role: "自定义已下载干员".to_string(),
                        downloaded: true,
                    });
                }
            }
        }
    }

    list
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
/// into local gitignored `local_ark_cache/` (prefixed Build/Front/Spine fallback).
pub async fn download_operator(char_id: &str) -> Result<PathBuf, DeskError> {
    if !is_valid_char_id(char_id) {
        return Err(DeskError::InvalidInput {
            field: "char_id".to_string(),
            reason: "Only ASCII alphanumeric, '_' and '-' allowed".to_string(),
        });
    }

    let dir = cache_root().join(char_id);
    if is_downloaded(char_id) {
        return Ok(dir);
    }

    let client = reqwest::Client::builder()
        .user_agent("LilycoDesk-LocalModSync/1.0")
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|e| DeskError::NetworkProbe {
            host: "fexli/ArknightsResource".to_string(),
            reason: format!("http client error: {e}"),
        })?;

    // 1. Prefer Dorm/Base chibi from isHarryh/Ark-Models (has Relax / Move / Sit / Sleep / Interact!)
    let short_id = char_id.strip_prefix("char_").unwrap_or(char_id);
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
            return Ok(dir);
        }
    }

    // 2. Fallback to combat skeleton from fexli/ArknightsResource
    let candidates = [format!("build_{char_id}"), char_id.to_string()];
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
                    return Ok(dir);
                }
            }
        }
    }

    Err(DeskError::InvalidInput {
        field: "char_id".to_string(),
        reason: format!(
            "Operator {char_id} not found on ArknightsResource mirror (try char_002_amiya / char_350_surtr / char_172_svrash)"
        ),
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
