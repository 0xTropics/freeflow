use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::DesktopError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopConfig {
    pub device_name: String,
    pub bind_addr: String,
    pub advertise_addr: Option<String>,
    pub clipboard_auto_clear_secs: u64,
    pub default_burn_ttl_secs: i64,
    pub default_burn_max_copies: u32,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        let device_name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "FreeFlow Desktop".to_string());
        let advertise_addr = detect_tailscale_ipv4().map(|ip| format!("{ip}:4433"));
        Self {
            device_name,
            bind_addr: "0.0.0.0:4433".to_string(),
            advertise_addr,
            clipboard_auto_clear_secs: 45,
            default_burn_ttl_secs: 3600,
            default_burn_max_copies: 3,
        }
    }
}

impl DesktopConfig {
    pub fn path_in(data_dir: &Path) -> PathBuf {
        data_dir.join("desktop-config.json")
    }

    pub fn load_or_default(data_dir: &Path) -> Result<Self, DesktopError> {
        let path = Self::path_in(data_dir);
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), DesktopError> {
        fs::create_dir_all(data_dir)?;
        let raw = serde_json::to_string_pretty(self)?;
        fs::write(Self::path_in(data_dir), raw)?;
        Ok(())
    }
}

/// Attempts to detect the machine's Tailscale IPv4 address via `tailscale ip -4`.
pub fn detect_tailscale_ipv4() -> Option<String> {
    let output = Command::new("tailscale").args(["ip", "-4"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    let first = stdout.lines().next()?.trim().to_string();
    if first.is_empty() { None } else { Some(first) }
}
