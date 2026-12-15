//! Windows 构建时把 `assets/lilyco-desk.rc`（exe 图标 + 版本信息）编进 exe。
//!
//! 其他目标平台是空操作；版本号从 `CARGO_PKG_VERSION` 生成，避免资源脚本里
//! 硬编码版本导致属性面板漂移。

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=assets/lilyco-desk.rc");
    println!("cargo:rerun-if-changed=../../packaging/lilyco-desk.ico");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return Ok(());
    }

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let nums: Vec<u32> = version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok())
        .collect();
    let csv = format!(
        "{},{},{},0",
        nums.first().copied().unwrap_or(0),
        nums.get(1).copied().unwrap_or(0),
        nums.get(2).copied().unwrap_or(0)
    );

    let manifest_dir =
        std::env::var("CARGO_MANIFEST_DIR").map_err(|e| format!("CARGO_MANIFEST_DIR: {e}"))?;
    let icon_path = PathBuf::from(&manifest_dir).join("../../packaging/lilyco-desk.ico");
    let icon_path = match icon_path.canonicalize() {
        Ok(p) => p,
        Err(_) => icon_path,
    };
    let icon = icon_path.to_string_lossy().replace('\\', "/");

    let template = std::fs::read_to_string("assets/lilyco-desk.rc")?;
    let rc = template
        .replace("LD_ICON_PATH", &icon)
        .replace("LD_VERSION_CSV", &csv)
        .replace("LD_VERSION_STR", &version);

    let out_dir = PathBuf::from(std::env::var("OUT_DIR")?);
    let generated = out_dir.join("lilyco-desk.generated.rc");
    std::fs::write(&generated, rc)?;

    embed_resource::compile(&generated, embed_resource::NONE)
        .manifest_optional()
        .map_err(|e| format!("嵌入 Windows 资源失败: {e}"))?;
    Ok(())
}
