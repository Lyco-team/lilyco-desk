//! 运行时数据目录解析与配置播种（桌面安装版 / Android 与开发仓库共用）。
//!
//! 开发模式（当前目录存在 `config/desk.toml`）保持 cwd 不变，直接读写仓库内配置；
//! 安装版（AppImage / MSI / DMG / APK）没有仓库目录，统一落到
//! `DESK_HOME` → `$XDG_CONFIG_HOME/lilyco-desk` → `~/.config/lilyco-desk`，
//! 并把内嵌的 `config/desk.toml`、`config/voice.toml`、`config/providers/*.toml`
//! 播种进去，保证所有相对路径（`local_models`、`local_ark_cache`、provider 目录）
//! 落在同一个可写数据目录里。

use crate::DeskError;
use std::path::{Path, PathBuf};

const DESK_TOML: &str = include_str!("../../../config/desk.toml");
const VOICE_TOML: &str = include_str!("../../../config/voice.toml");

const PROVIDER_SEEDS: &[(&str, &str)] = &[
    (
        "cloud_market.toml",
        include_str!("../../../config/providers/cloud_market.toml"),
    ),
    (
        "knowledge_hub.toml",
        include_str!("../../../config/providers/knowledge_hub.toml"),
    ),
    (
        "lyblive.toml",
        include_str!("../../../config/providers/lyblive.toml"),
    ),
    (
        "lyco_music.toml",
        include_str!("../../../config/providers/lyco_music.toml"),
    ),
    (
        "moji.toml",
        include_str!("../../../config/providers/moji.toml"),
    ),
];

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn xdg_config_home() -> Option<PathBuf> {
    env_non_empty("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            env_non_empty("HOME")
                .or_else(|| env_non_empty("USERPROFILE"))
                .map(|h| PathBuf::from(h).join(".config"))
        })
}

/// 判断当前是否处于源码开发目录（cwd 下有 `config/desk.toml`）。
pub fn is_dev_cwd() -> bool {
    Path::new("config/desk.toml").is_file()
}

/// 选择应用数据目录：`DESK_HOME` 优先；开发目录返回 `None` 表示沿用 cwd。
pub fn resolve_desk_home() -> Option<PathBuf> {
    if let Some(custom) = env_non_empty("DESK_HOME") {
        return Some(PathBuf::from(custom));
    }
    if is_dev_cwd() {
        return None;
    }
    xdg_config_home().map(|base| base.join("lilyco-desk"))
}

fn absolutize(path: PathBuf) -> Result<PathBuf, DeskError> {
    if path.is_absolute() {
        return Ok(path);
    }
    let cwd = std::env::current_dir().map_err(|e| DeskError::Storage {
        reason: format!("resolve cwd failed: {e}"),
    })?;
    Ok(cwd.join(path))
}

fn write_if_missing(path: &Path, content: &str) -> Result<(), DeskError> {
    if path.is_file() {
        return Ok(());
    }
    std::fs::write(path, content).map_err(|e| DeskError::Storage {
        reason: format!("seed config {} failed: {e}", path.display()),
    })
}

fn ensure_dir(path: &Path) -> Result<(), DeskError> {
    std::fs::create_dir_all(path).map_err(|e| DeskError::Storage {
        reason: format!("create data dir {} failed: {e}", path.display()),
    })
}

/// 把内嵌默认配置播种到数据目录（已存在的文件不覆盖，保留用户修改）。
pub fn seed_home_config(home: &Path) -> Result<(), DeskError> {
    let config = home.join("config");
    let providers = config.join("providers");
    ensure_dir(&providers)?;
    ensure_dir(&home.join("local_models"))?;
    ensure_dir(&home.join("local_ark_cache"))?;
    write_if_missing(&config.join("desk.toml"), DESK_TOML)?;
    write_if_missing(&config.join("voice.toml"), VOICE_TOML)?;
    for (name, body) in PROVIDER_SEEDS {
        write_if_missing(&providers.join(name), body)?;
    }
    Ok(())
}

/// 启动服务前的准备：确定数据目录、播种配置，并把 cwd 切到数据目录。
///
/// 返回切换后的 `cwd`（开发模式下即当前目录）；同时把 `opts` 里的相对路径
/// （dist / config / db）先转成绝对路径，避免切目录后失联。
pub fn prepare_runtime_dir(opts: &mut crate::Options) -> Result<PathBuf, DeskError> {
    if let Some(ref p) = opts.config_path {
        opts.config_path = Some(absolutize(p.clone())?);
    }
    if let Some(ref db) = opts.db_path {
        if db != ":memory:" && !Path::new(db).is_absolute() {
            let abs = absolutize(PathBuf::from(db))?;
            opts.db_path = Some(abs.to_string_lossy().to_string());
        }
    }
    let dist_abs = absolutize(opts.dist.clone())?;
    opts.dist = dist_abs;

    let Some(home) = resolve_desk_home() else {
        let cwd = std::env::current_dir().map_err(|e| DeskError::Storage {
            reason: format!("resolve cwd failed: {e}"),
        })?;
        return Ok(cwd);
    };
    ensure_dir(&home)?;
    seed_home_config(&home)?;
    std::env::set_current_dir(&home).map_err(|e| DeskError::Storage {
        reason: format!("chdir {} failed: {e}", home.display()),
    })?;
    Ok(home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_seeds_parse_as_toml() {
        assert!(toml::from_str::<toml::Value>(DESK_TOML).is_ok());
        assert!(toml::from_str::<toml::Value>(VOICE_TOML).is_ok());
        for (name, body) in PROVIDER_SEEDS {
            let parsed = toml::from_str::<toml::Value>(body);
            assert!(parsed.is_ok(), "provider seed {name} must be valid TOML");
        }
    }
}
