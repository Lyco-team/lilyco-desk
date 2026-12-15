use desk_core::error::DeskError;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MonitorSummary {
    pub id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScreenshotResult {
    pub monitor_name: String,
    pub width: u32,
    pub height: u32,
    pub data_url: String,
}

/// Cross-platform monitor enumeration via `xcap` (Windows + Linux X11/Wayland; graceful fallback on Android).
pub fn list_monitors() -> Result<Vec<MonitorSummary>, DeskError> {
    #[cfg(not(target_os = "android"))]
    {
        let monitors = xcap::Monitor::all().map_err(|e| DeskError::SidecarUnavailable {
            tool: "xcap".to_string(),
            hint: format!("Cannot enumerate monitors (headless/Wayland portal): {e}"),
        })?;
        let mut out = Vec::with_capacity(monitors.len());
        for (idx, m) in monitors.into_iter().enumerate() {
            let name = m.name().unwrap_or_else(|_| format!("Monitor {}", idx + 1));
            let width = m.width().unwrap_or(0);
            let height = m.height().unwrap_or(0);
            out.push(MonitorSummary {
                id: idx as u32,
                name,
                width,
                height,
            });
        }
        Ok(out)
    }
    #[cfg(target_os = "android")]
    {
        Ok(Vec::new())
    }
}

/// Real SnowShot-style screen capture returning a PNG data URL for instant Pin-to-Screen.
pub fn capture_monitor(monitor_index: usize) -> Result<ScreenshotResult, DeskError> {
    #[cfg(not(target_os = "android"))]
    {
        use base64::Engine;
        use image::{DynamicImage, ImageFormat};
        use std::io::Cursor;

        let monitors = xcap::Monitor::all().map_err(|e| DeskError::SidecarUnavailable {
            tool: "xcap".to_string(),
            hint: format!("Screen capture unavailable: {e}"),
        })?;
        let monitor =
            monitors
                .into_iter()
                .nth(monitor_index)
                .ok_or_else(|| DeskError::InvalidInput {
                    field: "monitor_index".to_string(),
                    reason: "monitor index out of range".to_string(),
                })?;

        let name = monitor
            .name()
            .unwrap_or_else(|_| format!("Monitor {}", monitor_index + 1));
        let rgba = monitor
            .capture_image()
            .map_err(|e| DeskError::SidecarUnavailable {
                tool: "xcap".to_string(),
                hint: format!("Capture frame failed: {e}"),
            })?;

        let width = rgba.width();
        let height = rgba.height();
        let mut png_bytes: Vec<u8> = Vec::new();
        DynamicImage::ImageRgba8(rgba)
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .map_err(|e| DeskError::Storage {
                reason: format!("PNG encode failed: {e}"),
            })?;

        let encoded = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
        Ok(ScreenshotResult {
            monitor_name: name,
            width,
            height,
            data_url: format!("data:image/png;base64,{encoded}"),
        })
    }
    #[cfg(target_os = "android")]
    {
        let _ = monitor_index;
        Err(DeskError::SidecarUnavailable {
            tool: "xcap".to_string(),
            hint: "Use Android MediaProjection / system gallery on mobile".to_string(),
        })
    }
}
