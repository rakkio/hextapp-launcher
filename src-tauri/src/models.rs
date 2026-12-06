use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SandboxBackendKind {
    Restricted,
    AppContainer,
    Vm,
}

impl Default for SandboxBackendKind {
    fn default() -> Self {
        Self::Restricted
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameMode {
    Single,
    Multi,
}

impl Default for GameMode {
    fn default() -> Self {
        Self::Single
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SandboxPermission {
    P2p,
    Mic,
    Sesion,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IsolationPolicy {
    #[serde(default)]
    pub backend: SandboxBackendKind,
    #[serde(default)]
    pub mode: GameMode,
    #[serde(default)]
    pub permissions: Vec<SandboxPermission>,
    #[serde(default)]
    pub max_processes: Option<u32>,
    #[serde(default)]
    pub verified_sha256: Option<String>,
}

impl Default for IsolationPolicy {
    fn default() -> Self {
        Self {
            backend: SandboxBackendKind::Restricted,
            mode: GameMode::Single,
            permissions: Vec::new(),
            max_processes: Some(64),
            verified_sha256: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxCapabilities {
    pub os: &'static str,
    pub vm_supported: bool,
    pub appcontainer_supported: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatSettings {
    #[serde(default)]
    pub dll_overrides: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExeReputationReport {
    pub sha256: String,
    pub file_size: u64,
    pub virustotal_url: String,
    pub requires_elevation_manifest: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub cover_url: Option<String>,
    pub item_type: String, // "pc" | "retro"
    pub console_slug: Option<String>,
    pub install_path: String,
    pub executable_path: Option<String>,
    pub is_installer: bool,
    pub status: String, // "installed" | "needs_exe_selection"
    pub installed_at: String,
    #[serde(default)]
    pub isolation: IsolationPolicy,
    #[serde(default)]
    pub compat: CompatSettings,
    #[serde(default)]
    pub playtime_seconds: u64,
    #[serde(default)]
    pub last_played_at: Option<u64>,
    #[serde(default)]
    pub is_favorite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutableCandidate {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub is_installer: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub task_id: String,
    pub item_id: String,
    #[serde(default)]
    pub title: String,
    pub stage: String, // "downloading" | "paused" | "extracting" | "done" | "cancelled" | "error"
    pub progress: f64, // 0.0 .. 100.0
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    #[serde(default)]
    pub speed_mbps: Option<f64>,
    #[serde(default)]
    pub can_pause: bool,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmulatorInputMode {
    Keyboard,
    Gamepad,
}

impl Default for EmulatorInputMode {
    fn default() -> Self {
        Self::Keyboard
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherSettings {
    pub games_dir: String,
    pub emulators_dir: String,
    pub delete_archive_after_extract: bool,
    #[serde(default)]
    pub emulator_input_mode: EmulatorInputMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorStatus {
    pub id: String,
    pub name: String,
    pub description: String,
    pub installed: bool,
    pub executable_path: Option<String>,
    pub requires_bios: bool,
    pub bios_files: Vec<String>,
    pub missing_bios: Vec<String>,
    pub supported_on_os: bool,
    pub download_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryRoot {
    pub emulators: HashMap<String, RegistryEmulator>,
    pub systems: HashMap<String, RegistrySystem>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryEmulator {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub requires_bios: bool,
    #[serde(default)]
    pub bios_files: Vec<String>,
    #[serde(default)]
    pub desktop: HashMap<String, RegistryDesktopTarget>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryDesktopTarget {
    pub download_url: String,
    pub archive_type: String,
    pub executable_rel_path: String,
    #[serde(default)]
    pub cores_dir_rel_path: Option<String>,
    #[serde(default)]
    pub bios_dir_rel_path: Option<String>,
    #[serde(default)]
    pub launch_args: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistrySystem {
    pub name: String,
    pub extensions: Vec<String>,
    pub emulator_id: String,
    #[serde(default)]
    pub retroarch_core: Option<String>,
    #[serde(default)]
    pub requires_bios: bool,
    #[serde(default)]
    pub bios_files: Vec<String>,
}
