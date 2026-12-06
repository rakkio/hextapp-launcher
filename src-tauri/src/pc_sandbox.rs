use crate::models::{
    ExeReputationReport, GameMode, IsolationPolicy, LibraryItem, SandboxBackendKind,
    SandboxCapabilities, SandboxPermission,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

/// Spawns helper CLI commands (`icacls`, `netsh`) with `CREATE_NO_WINDOW`
/// so Windows never flashes black CMD windows on the desktop.
fn cmd_hidden<S: AsRef<OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(target_os = "windows")]
fn build_sorted_env_block(clean_env: &HashMap<String, String>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let mut pairs: Vec<(&String, &String)> = clean_env.iter().collect();
    // Win32 CreateProcessW / CreateProcessAsUserW requires case-insensitive sorted keys.
    pairs.sort_by(|(a, _), (b, _)| a.to_ascii_uppercase().cmp(&b.to_ascii_uppercase()));
    let mut env_block: Vec<u16> = Vec::new();
    for (k, v) in pairs {
        env_block.extend(OsStr::new(&format!("{k}={v}")).encode_wide());
        env_block.push(0);
    }
    env_block.push(0);
    env_block
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxLaunchResult {
    pub backend_used: String,
    pub mode: GameMode,
    pub permissions_active: Vec<SandboxPermission>,
    pub saves_dir: String,
    pub ephemeral_dir: String,
    pub firewall_applied: bool,
    pub restricted_token_applied: bool,
    pub low_integrity_applied: bool,
    pub ui_limits_applied: bool,
    pub warnings: Vec<String>,
}

pub fn get_sandbox_capabilities() -> SandboxCapabilities {
    let vm_supported = if cfg!(target_os = "windows") {
        Path::new("C:\\Windows\\System32\\WindowsSandbox.exe").exists()
    } else {
        false
    };
    SandboxCapabilities {
        os: std::env::consts::OS,
        vm_supported,
        appcontainer_supported: cfg!(target_os = "windows"),
    }
}

pub struct SandboxLaunchContext<'a> {
    pub item: &'a LibraryItem,
    pub exe_path: &'a Path,
    pub work_dir: &'a Path,
    pub data_dir: &'a Path,
    pub on_exit: Option<Arc<dyn Fn(u32, u64) + Send + Sync>>,
}

pub trait SandboxBackend {
    fn name(&self) -> &'static str;
    fn launch(&self, ctx: &SandboxLaunchContext<'_>) -> Result<SandboxLaunchResult, String>;
}

/// Computes SHA-256 hash and basic manifest metadata without uploading the binary anywhere.
pub fn compute_exe_reputation(exe_path: &Path) -> Result<ExeReputationReport, String> {
    let meta = fs::metadata(exe_path)
        .map_err(|e| format!("Failed to inspect executable {}: {e}", exe_path.display()))?;
    let file = File::open(exe_path)
        .map_err(|e| format!("Failed to open executable {}: {e}", exe_path.display()))?;

    let mut reader = BufReader::with_capacity(1024 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut requires_elevation_manifest = false;
    let needle = b"requireAdministrator";

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Failed to hash executable: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        if !requires_elevation_manifest && buf[..n].windows(needle.len()).any(|w| w == needle) {
            requires_elevation_manifest = true;
        }
    }

    let digest = hasher.finalize();
    let sha256: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let virustotal_url = format!("https://www.virustotal.com/gui/file/{sha256}");

    Ok(ExeReputationReport {
        sha256,
        file_size: meta.len(),
        virustotal_url,
        requires_elevation_manifest,
    })
}

pub fn sandbox_root_dir(data_dir: &Path, item_id: &str) -> PathBuf {
    let safe_id: String = item_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    data_dir.join("sandbox").join(safe_id)
}

pub fn prepare_sandbox_dirs(
    data_dir: &Path,
    item: &LibraryItem,
) -> Result<(PathBuf, PathBuf, Option<PathBuf>), String> {
    let root = sandbox_root_dir(data_dir, &item.id);
    let saves_dir = root.join("saves");
    let ephemeral_dir = root.join("ephemeral");

    // Ephemeral profile/temp is wiped on every launch so malware cannot persist there.
    if ephemeral_dir.exists() {
        let _ = fs::remove_dir_all(&ephemeral_dir);
    }
    fs::create_dir_all(&saves_dir)
        .map_err(|e| format!("Failed to create saves sandbox dir: {e}"))?;
    let _ = fs::create_dir_all(saves_dir.join("Documents").join("My Games"));
    let _ = fs::create_dir_all(saves_dir.join("Saved Games"));
    let _ = fs::create_dir_all(saves_dir.join("AppData").join("Roaming"));
    let _ = fs::create_dir_all(saves_dir.join("AppData").join("Local"));
    let _ = fs::create_dir_all(saves_dir.join("AppData").join("LocalLow"));
    let _ = fs::create_dir_all(saves_dir.join("ProgramData"));
    let _ = fs::create_dir_all(saves_dir.join("Public").join("Documents"));
    fs::create_dir_all(ephemeral_dir.join("temp"))
        .map_err(|e| format!("Failed to create ephemeral temp dir: {e}"))?;

    let session_dir = if item.isolation.mode == GameMode::Multi
        && item.isolation.permissions.contains(&SandboxPermission::Sesion)
    {
        let dir = root.join("session");
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create session dir: {e}"))?;
        Some(dir)
    } else {
        None
    };

    Ok((saves_dir, ephemeral_dir, session_dir))
}

/// Builds a sanitized environment map: strips tokens/SSH keys and redirects profile paths
/// into the game's isolated sandbox folders instead of the user's real %USERPROFILE%.
pub fn installer_output_dir(install_path: &Path) -> PathBuf {
    install_path.join("installed")
}

pub fn build_clean_env(
    saves_dir: &Path,
    ephemeral_dir: &Path,
    session_dir: Option<&Path>,
    work_dir: Option<&Path>,
    offline: bool,
    installer_dest: Option<&Path>,
) -> HashMap<String, String> {
    let mut env = HashMap::new();
    let keep_vars = [
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
        "PATH",
        "SYSTEMDRIVE",
        "OS",
        "PROCESSOR_ARCHITECTURE",
        "NUMBER_OF_PROCESSORS",
        "USERNAME",
        "USERDOMAIN",
        "COMMONPROGRAMFILES",
        "COMMONPROGRAMFILES(X86)",
        "COMMONPROGRAMW6432",
    ];
    for key in keep_vars {
        if let Ok(val) = std::env::var(key) {
            env.insert(key.to_string(), val);
        }
    }
    if let Some(wd) = work_dir {
        let wd_str = wd.to_string_lossy().to_string();
        let existing_path = env.get("PATH").cloned().unwrap_or_default();
        if existing_path.is_empty() {
            env.insert("PATH".to_string(), wd_str);
        } else {
            env.insert("PATH".to_string(), format!("{wd_str};{existing_path}"));
        }
    }

    let profile_path = session_dir
        .unwrap_or(saves_dir)
        .to_string_lossy()
        .to_string();
    let appdata = saves_dir.join("AppData").join("Roaming").to_string_lossy().to_string();
    let localappdata = saves_dir.join("AppData").join("Local").to_string_lossy().to_string();
    let programdata = saves_dir.join("ProgramData").to_string_lossy().to_string();
    let public_dir = saves_dir.join("Public").to_string_lossy().to_string();
    let temp = ephemeral_dir.join("temp").to_string_lossy().to_string();

    if let Some((drive, rest)) = profile_path.split_once('\\') {
        if drive.ends_with(':') {
            env.insert("HOMEDRIVE".to_string(), drive.to_string());
            env.insert("HOMEPATH".to_string(), format!("\\{rest}"));
        }
    }
    env.insert("USERPROFILE".to_string(), profile_path.clone());
    env.insert("HOME".to_string(), profile_path);
    env.insert("APPDATA".to_string(), appdata);
    env.insert("LOCALAPPDATA".to_string(), localappdata);
    env.insert("PROGRAMDATA".to_string(), programdata.clone());
    env.insert("ALLUSERSPROFILE".to_string(), programdata);
    env.insert("PUBLIC".to_string(), public_dir);
    env.insert("TEMP".to_string(), temp.clone());
    env.insert("TMP".to_string(), temp);
    // Force installers/games with requireAdministrator manifests to run inside our
    // sandbox without requesting UAC elevation (prevents Error 740).
    env.insert("__COMPAT_LAYER".to_string(), "RunAsInvoker".to_string());
    if let Some(dest) = installer_dest {
        // Redirect default Program Files targets for installers so even non-Inno/non-NSIS
        // wizards default to `<install_path>\installed` instead of `C:\Program Files`.
        let dest_str = dest.to_string_lossy().to_string();
        env.insert("PROGRAMFILES".to_string(), dest_str.clone());
        env.insert("PROGRAMFILES(X86)".to_string(), dest_str.clone());
        env.insert("PROGRAMW6432".to_string(), dest_str);
    }
    if offline {
        // Dead-sink proxy for offline/singleplayer mode so HTTP/HTTPS telemetry is
        // blocked cleanly even when the launcher runs without Administrator firewall rights.
        env.insert("HTTP_PROXY".to_string(), "http://127.0.0.1:9".to_string());
        env.insert("HTTPS_PROXY".to_string(), "http://127.0.0.1:9".to_string());
        env.insert("ALL_PROXY".to_string(), "http://127.0.0.1:9".to_string());
        env.insert("NO_PROXY".to_string(), String::new());
    }
    env.insert("HEXTAPP_SANDBOX".to_string(), "1".to_string());
    env.insert(
        "HEXTAPP_SAVES_DIR".to_string(),
        saves_dir.to_string_lossy().to_string(),
    );
    env.insert(
        "SAVED_GAMES".to_string(),
        saves_dir.join("Saved Games").to_string_lossy().to_string(),
    );

    env
}

/// Best-effort per-executable Windows Firewall policy.
/// Singleplayer: blocks outbound (and inbound). Multiplayer: allows outbound, blocks inbound unless P2P is granted.
fn apply_firewall_policy(
    item_id: &str,
    exe_path: &Path,
    policy: &IsolationPolicy,
) -> (bool, Option<String>) {
    if !cfg!(target_os = "windows") {
        return (false, None);
    }

    let safe_id: String = item_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let out_rule = format!("HextappSandbox_{safe_id}_Out");
    let in_rule = format!("HextappSandbox_{safe_id}_In");
    let exe_str = exe_path.to_string_lossy().to_string();

    // Remove previous rules for this item first (ignore errors if not present)
    let _ = cmd_hidden("netsh")
        .args(["advfirewall", "firewall", "delete", "rule", &format!("name={out_rule}")])
        .output();
    let _ = cmd_hidden("netsh")
        .args(["advfirewall", "firewall", "delete", &format!("name={in_rule}")])
        .output();

    let out_action = match policy.mode {
        GameMode::Single => "block",
        GameMode::Multi => "allow",
    };

    let out_res = cmd_hidden("netsh")
        .args([
            "advfirewall",
            "firewall",
            "add",
            "rule",
            &format!("name={out_rule}"),
            "dir=out",
            &format!("action={out_action}"),
            &format!("program={exe_str}"),
            "enable=yes",
        ])
        .output();

    let in_action = if policy.mode == GameMode::Multi
        && policy.permissions.contains(&SandboxPermission::P2p)
    {
        "allow"
    } else {
        "block"
    };

    let in_res = cmd_hidden("netsh")
        .args([
            "advfirewall",
            "firewall",
            "add",
            "rule",
            &format!("name={in_rule}"),
            "dir=in",
            &format!("action={in_action}"),
            &format!("program={exe_str}"),
            "enable=yes",
        ])
        .output();

    match (out_res, in_res) {
        (Ok(o), Ok(i)) if o.status.success() && i.status.success() => (true, None),
        // Non-admin launches rely on Low-Integrity token + Job Object + dead-sink proxy;
        // don't alarm the user with a warning toast on every single game start.
        _ => (false, None),
    }
}

/// Best-effort cleanup of leftover HextappSandbox_* firewall rules on startup.
pub fn cleanup_orphan_firewall_rules(item_ids: &[String]) {
    if !cfg!(target_os = "windows") {
        return;
    }
    for item_id in item_ids {
        let safe_id: String = item_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        for suffix in ["Out", "In"] {
            let rule = format!("HextappSandbox_{safe_id}_{suffix}");
            let _ = cmd_hidden("netsh")
                .args(["advfirewall", "firewall", "delete", "rule", &format!("name={rule}")])
                .output();
        }
    }
}

pub fn default_installer_target_dir(title: &str) -> PathBuf {
    let safe_title: String = title
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .to_string();
    let folder = if safe_title.is_empty() {
        "Game".to_string()
    } else {
        safe_title
    };
    PathBuf::from("C:\\Games").join(folder)
}

fn apply_sandbox_acls(
    title: &str,
    install_path: &Path,
    exe_dir: &Path,
    is_installer: bool,
    saves_dir: &Path,
    ephemeral_dir: &Path,
    session_dir: Option<&Path>,
    warnings: &mut Vec<String>,
) {
    if !cfg!(target_os = "windows") {
        return;
    }

    // Allow Modify (M) on install_path/exe_dir at Medium integrity so games that store
    // local saves, configs, or INI files beside their executable can save properly
    // without breaking DLL loading on Windows 11.
    let install_grant = "*S-1-5-32-545:(OI)(CI)M";
    let res_install = cmd_hidden("icacls")
        .arg(install_path)
        .args(["/grant", install_grant, "/Q"])
        .output();
    if !matches!(res_install, Ok(o) if o.status.success()) {
        warnings.push("No se pudo aplicar ACL a la carpeta de instalación.".to_string());
    }
    let _ = cmd_hidden("icacls")
        .arg(install_path)
        .args(["/setintegritylevel", "(OI)(CI)Medium", "/Q"])
        .output();

    if exe_dir != install_path && exe_dir.exists() {
        let _ = cmd_hidden("icacls")
            .arg(exe_dir)
            .args(["/grant", install_grant, "/Q"])
            .output();
        let _ = cmd_hidden("icacls")
            .arg(exe_dir)
            .args(["/setintegritylevel", "(OI)(CI)Medium", "/Q"])
            .output();
    }

    if is_installer {
        let target_dir = default_installer_target_dir(title);
        if fs::create_dir_all(&target_dir).is_ok() {
            let _ = cmd_hidden("icacls")
                .arg(&target_dir)
                .args(["/grant", "*S-1-5-32-545:(OI)(CI)F", "/Q"])
                .output();
            let _ = cmd_hidden("icacls")
                .arg(&target_dir)
                .args(["/setintegritylevel", "(OI)(CI)Low", "/Q"])
                .output();
        }
    }

    let writable_dirs: Vec<&Path> = std::iter::once(saves_dir)
        .chain(std::iter::once(ephemeral_dir))
        .chain(session_dir)
        .collect();

    for dir in writable_dirs {
        let res = cmd_hidden("icacls")
            .arg(dir)
            .args(["/grant", "*S-1-5-32-545:(OI)(CI)F", "/Q"])
            .output();
        if !matches!(res, Ok(o) if o.status.success()) {
            warnings.push(format!("No se pudo aplicar ACL de escritura en {}", dir.display()));
        }
        let _ = cmd_hidden("icacls")
            .arg(dir)
            .args(["/setintegritylevel", "(OI)(CI)Low", "/Q"])
            .output();
    }

    // Allow Low-Integrity writes strictly inside Windows' dedicated game-save subfolders
    // (`Documents\My Games` and `Saved Games`), leaving `Documents` root, `Desktop`,
    // `Downloads`, `.ssh`, browsers, and system folders protected at Medium/High integrity.
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let user_root = PathBuf::from(profile);
        for game_save_dir in [
            user_root.join("Documents").join("My Games"),
            user_root.join("Saved Games"),
        ] {
            if fs::create_dir_all(&game_save_dir).is_ok() {
                let _ = cmd_hidden("icacls")
                    .arg(&game_save_dir)
                    .args(["/setintegritylevel", "(OI)(CI)Low", "/Q"])
                    .output();
            }
        }
    }

    if is_installer {
        let _ = cmd_hidden("icacls")
            .arg(install_path)
            .args(["/setintegritylevel", "(OI)(CI)Low", "/Q"])
            .output();
    }
}

/// Ensures a game's isolated saves directory exists and has Low-Integrity ACLs
/// so imported save files are immediately readable/writable by the sandboxed game.
pub fn ensure_game_saves_dir(data_dir: &Path, item_id: &str) -> Result<PathBuf, String> {
    let saves_dir = sandbox_root_dir(data_dir, item_id).join("saves");
    fs::create_dir_all(&saves_dir)
        .map_err(|e| format!("Failed to create saves dir: {e}"))?;
    let _ = fs::create_dir_all(saves_dir.join("Documents").join("My Games"));
    let _ = fs::create_dir_all(saves_dir.join("Saved Games"));
    let _ = fs::create_dir_all(saves_dir.join("AppData").join("Roaming"));
    let _ = fs::create_dir_all(saves_dir.join("AppData").join("Local"));
    let _ = fs::create_dir_all(saves_dir.join("AppData").join("LocalLow"));
    if cfg!(target_os = "windows") {
        let _ = cmd_hidden("icacls")
            .arg(&saves_dir)
            .args(["/grant", "*S-1-5-32-545:(OI)(CI)F", "/Q"])
            .output();
        let _ = cmd_hidden("icacls")
            .arg(&saves_dir)
            .args(["/setintegritylevel", "(OI)(CI)Low", "/Q"])
            .output();
    }
    Ok(saves_dir)
}

/// Restores Medium integrity + Read/Execute (RX) on a game's installation folder
/// when its process exits so no other Low-Integrity game can infect or modify it.
pub fn harden_install_dir(install_path: &Path, exe_dir: Option<&Path>) {
    if !cfg!(target_os = "windows") {
        return;
    }
    let mut dirs = Vec::new();
    if install_path.exists() {
        dirs.push(install_path);
    }
    if let Some(ed) = exe_dir {
        if ed != install_path && ed.exists() {
            dirs.push(ed);
        }
    }
    for dir in dirs {
        let _ = cmd_hidden("icacls")
            .arg(dir)
            .args(["/remove:g", "*S-1-5-32-545", "/Q"])
            .output();
        let _ = cmd_hidden("icacls")
            .arg(dir)
            .args(["/grant", "*S-1-5-32-545:(OI)(CI)RX", "/Q"])
            .output();
        let _ = cmd_hidden("icacls")
            .arg(dir)
            .args(["/setintegritylevel", "(OI)(CI)Medium", "/Q"])
            .output();
    }
}

pub struct WindowsRestrictedBackend;

impl SandboxBackend for WindowsRestrictedBackend {
    fn name(&self) -> &'static str {
        "restricted"
    }

    fn launch(&self, ctx: &SandboxLaunchContext<'_>) -> Result<SandboxLaunchResult, String> {
        let (saves_dir, ephemeral_dir, session_dir) = prepare_sandbox_dirs(ctx.data_dir, ctx.item)?;
        let install_root = Path::new(&ctx.item.install_path);
        let installer_dest = if ctx.item.is_installer {
            let dest = installer_output_dir(install_root);
            let _ = fs::create_dir_all(&dest);
            Some(dest)
        } else {
            None
        };
        let installer_args = installer_dest.as_deref().and_then(|dest| {
            let dest_str = dest.to_string_lossy();
            match crate::detector::detect_installer_kind(ctx.exe_path) {
                crate::detector::InstallerKind::InnoSetup => Some(format!(
                    "/SILENT /NORESTART /NOICONS /SP- /SUPPRESSMSGBOXES \"/DIR={dest_str}\""
                )),
                crate::detector::InstallerKind::Nsis => Some(format!("/S /D={dest_str}")),
                crate::detector::InstallerKind::InstallShield
                | crate::detector::InstallerKind::Generic => None,
            }
        });
        let clean_env = build_clean_env(
            &saves_dir,
            &ephemeral_dir,
            session_dir.as_deref(),
            Some(ctx.work_dir),
            ctx.item.isolation.mode == GameMode::Single,
            installer_dest.as_deref(),
        );
        let mut warnings = Vec::new();

        apply_sandbox_acls(
            &ctx.item.title,
            install_root,
            ctx.work_dir,
            ctx.item.is_installer,
            &saves_dir,
            &ephemeral_dir,
            session_dir.as_deref(),
            &mut warnings,
        );

        let (fw_ok, fw_warn) =
            apply_firewall_policy(&ctx.item.id, ctx.exe_path, &ctx.item.isolation);
        if let Some(w) = fw_warn {
            warnings.push(w);
        }

        let max_procs = ctx.item.isolation.max_processes.unwrap_or(64).max(4);
        #[cfg(target_os = "windows")]
        let flags = launch_windows_restricted(
            install_root,
            ctx.exe_path,
            ctx.work_dir,
            &clean_env,
            installer_args.as_deref(),
            max_procs,
            ctx.on_exit.clone(),
            &mut warnings,
        )?;
        #[cfg(target_os = "windows")]
        let (restricted_ok, low_il_ok, ui_limits_ok) =
            (flags.restricted_token, flags.low_integrity, flags.ui_limits);

        #[cfg(not(target_os = "windows"))]
        {
            let _ = (clean_env, max_procs, &mut warnings);
            return Err("WindowsRestrictedBackend solo está disponible en Windows.".to_string());
        }

        Ok(SandboxLaunchResult {
            backend_used: self.name().to_string(),
            mode: ctx.item.isolation.mode,
            permissions_active: ctx.item.isolation.permissions.clone(),
            saves_dir: saves_dir.to_string_lossy().to_string(),
            ephemeral_dir: ephemeral_dir.to_string_lossy().to_string(),
            firewall_applied: fw_ok,
            restricted_token_applied: restricted_ok,
            low_integrity_applied: low_il_ok,
            ui_limits_applied: ui_limits_ok,
            warnings,
        })
    }
}

pub struct WindowsSandboxBackend;

impl SandboxBackend for WindowsSandboxBackend {
    fn name(&self) -> &'static str {
        "vm"
    }

    fn launch(&self, ctx: &SandboxLaunchContext<'_>) -> Result<SandboxLaunchResult, String> {
        let (saves_dir, ephemeral_dir, _session_dir) = prepare_sandbox_dirs(ctx.data_dir, ctx.item)?;
        let root = sandbox_root_dir(ctx.data_dir, &ctx.item.id);
        let wsb_path = root.join("run.wsb");

        let networking = match ctx.item.isolation.mode {
            GameMode::Single => "Disable",
            GameMode::Multi => "Enable",
        };
        let audio_input = if ctx.item.isolation.mode == GameMode::Multi
            && ctx.item.isolation.permissions.contains(&SandboxPermission::Mic)
        {
            "Enable"
        } else {
            "Disable"
        };

        // Installers need write access to the install folder; games run with install folder ReadOnly.
        let install_readonly = if ctx.item.is_installer { "false" } else { "true" };
        let install_host = xml_escape(&ctx.item.install_path);
        let saves_host = xml_escape(&saves_dir.to_string_lossy());

        let rel_exe = ctx
            .exe_path
            .strip_prefix(&ctx.item.install_path)
            .unwrap_or(ctx.exe_path.file_name().map(Path::new).unwrap_or(ctx.exe_path));
        let sandbox_exe = format!(
            "C:\\Users\\WDAGUtilityAccount\\Desktop\\Game\\{}",
            rel_exe.to_string_lossy().replace('/', "\\")
        );
        let logon_cmd = xml_escape(&format!("cmd /c start \"\" \"{sandbox_exe}\""));

        let wsb_xml = format!(
            "<Configuration>\n  <VGpu>Enable</VGpu>\n  <Networking>{networking}</Networking>\n  <AudioInput>{audio_input}</AudioInput>\n  <ClipboardRedirection>Disable</ClipboardRedirection>\n  <PrinterRedirection>Disable</PrinterRedirection>\n  <MappedFolders>\n    <MappedFolder>\n      <HostFolder>{install_host}</HostFolder>\n      <SandboxFolder>C:\\Users\\WDAGUtilityAccount\\Desktop\\Game</SandboxFolder>\n      <ReadOnly>{install_readonly}</ReadOnly>\n    </MappedFolder>\n    <MappedFolder>\n      <HostFolder>{saves_host}</HostFolder>\n      <SandboxFolder>C:\\Users\\WDAGUtilityAccount\\Desktop\\Saves</SandboxFolder>\n      <ReadOnly>false</ReadOnly>\n    </MappedFolder>\n  </MappedFolders>\n  <LogonCommand>\n    <Command>{logon_cmd}</Command>\n  </LogonCommand>\n</Configuration>\n"
        );

        fs::write(&wsb_path, wsb_xml)
            .map_err(|e| format!("No se pudo escribir configuración .wsb: {e}"))?;

        let mut warnings = Vec::new();
        let spawn_res = Command::new("WindowsSandbox.exe").arg(&wsb_path).spawn();
        match spawn_res {
            Ok(_) => {}
            Err(e) => {
                return Err(format!(
                    "No se pudo iniciar Windows Sandbox ({e}). Requiere Windows 10/11 Pro o Enterprise con la característica 'Espacio aislado de Windows' activada."
                ));
            }
        }
        warnings.push("Ejecutando dentro de Windows Sandbox (VM desechable).".to_string());

        Ok(SandboxLaunchResult {
            backend_used: self.name().to_string(),
            mode: ctx.item.isolation.mode,
            permissions_active: ctx.item.isolation.permissions.clone(),
            saves_dir: saves_dir.to_string_lossy().to_string(),
            ephemeral_dir: ephemeral_dir.to_string_lossy().to_string(),
            firewall_applied: true,
            restricted_token_applied: true,
            low_integrity_applied: true,
            ui_limits_applied: true,
            warnings,
        })
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Runs game setup wizards (InstallShield, Inno Setup, NSIS, Generic) in a compatible
/// user context so legacy installers (like InstallShield IKernel/COM engines) do not fail
/// with error -6006 under Low-Integrity/AppContainer tokens. Inno Setup and NSIS are run
/// silently into `<install_path>\installed` automatically; InstallShield/Generic run with
/// the real Windows environment and automatic UAC elevation fallback (error 740).
fn launch_installer_compatible(ctx: &SandboxLaunchContext<'_>) -> Result<SandboxLaunchResult, String> {
    let (saves_dir, ephemeral_dir, _session_dir) = prepare_sandbox_dirs(ctx.data_dir, ctx.item)?;
    let install_root = Path::new(&ctx.item.install_path);
    let dest = installer_output_dir(install_root);
    let _ = fs::create_dir_all(&dest);

    let kind = crate::detector::detect_installer_kind(ctx.exe_path);
    let dest_str = dest.to_string_lossy().to_string();
    let silent_args: Vec<String> = match kind {
        crate::detector::InstallerKind::InnoSetup => vec![
            "/SILENT".to_string(),
            "/NORESTART".to_string(),
            "/NOICONS".to_string(),
            "/SP-".to_string(),
            "/SUPPRESSMSGBOXES".to_string(),
            format!("/DIR={dest_str}"),
        ],
        crate::detector::InstallerKind::Nsis => {
            vec!["/S".to_string(), format!("/D={dest_str}")]
        }
        crate::detector::InstallerKind::InstallShield
        | crate::detector::InstallerKind::Generic => Vec::new(),
    };

    let mut warnings = Vec::new();
    match kind {
        crate::detector::InstallerKind::InnoSetup | crate::detector::InstallerKind::Nsis => {
            warnings.push(
                "Instalación automática en progreso... Al terminar, el juego quedará listo para jugar en Sandbox."
                    .to_string(),
            );
        }
        crate::detector::InstallerKind::InstallShield
        | crate::detector::InstallerKind::Generic => {
            warnings.push(
                "Asistente de instalación iniciado en modo compatible. Al finalizar, Hextapp detectará el juego, aplicará el parche y activará el Sandbox automáticamente."
                    .to_string(),
            );
        }
    }

    // Ensure install_root is at Medium integrity (not Low from an older sandbox run)
    // so InstallShield/legacy setups can read CAB files and write temp logs cleanly.
    if cfg!(target_os = "windows") {
        let _ = cmd_hidden("icacls")
            .arg(install_root)
            .args(["/setintegritylevel", "(OI)(CI)Medium", "/Q"])
            .output();
    }

    let started = Instant::now();
    let on_exit = ctx.on_exit.clone();
    let exe_owned = ctx.exe_path.to_path_buf();
    let work_owned = ctx.work_dir.to_path_buf();

    let spawn_elevated = |exe: &Path, wd: &Path, args: &[String]| -> Result<std::process::Child, String> {
        let esc = |s: &str| s.replace('\'', "''");
        let exe_s = esc(&exe.to_string_lossy());
        let wd_s = esc(&wd.to_string_lossy());
        let ps_script = if args.is_empty() {
            format!(
                "$p = Start-Process -FilePath '{exe_s}' -WorkingDirectory '{wd_s}' -Verb RunAs -PassThru; if ($p) {{ $p.WaitForExit(); exit $p.ExitCode }}"
            )
        } else {
            let arg_list = args
                .iter()
                .map(|a| format!("'{}'", esc(a)))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "$p = Start-Process -FilePath '{exe_s}' -WorkingDirectory '{wd_s}' -ArgumentList @({arg_list}) -Verb RunAs -PassThru; if ($p) {{ $p.WaitForExit(); exit $p.ExitCode }}"
            )
        };
        cmd_hidden("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_script])
            .spawn()
            .map_err(|pe| format!("No se pudo lanzar el instalador elevado: {pe}"))
    };

    // Legacy InstallShield wizards (e.g. GTA San Andreas, NFS, etc.) MUST run elevated
    // so they can extract ENGINE32.CAB / IKernel.exe into Common Files\InstallShield
    // without failing with Error -6006.
    let must_elevate = cfg!(target_os = "windows")
        && kind == crate::detector::InstallerKind::InstallShield;

    if must_elevate {
        let mut ps_child = spawn_elevated(&exe_owned, &work_owned, &silent_args)?;
        std::thread::spawn(move || {
            let code = ps_child
                .wait()
                .ok()
                .and_then(|s| s.code())
                .map(|c| c as u32)
                .unwrap_or(0);
            let elapsed_ms = started.elapsed().as_millis() as u64;
            if let Some(cb) = on_exit {
                cb(code, elapsed_ms);
            }
        });
    } else {
        let mut cmd = Command::new(&exe_owned);
        cmd.current_dir(&work_owned);
        if !silent_args.is_empty() {
            cmd.args(&silent_args);
        }

        match cmd.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let code = child
                        .wait()
                        .ok()
                        .and_then(|s| s.code())
                        .map(|c| c as u32)
                        .unwrap_or(0);
                    let elapsed_ms = started.elapsed().as_millis() as u64;
                    if let Some(cb) = on_exit {
                        cb(code, elapsed_ms);
                    }
                });
            }
            Err(e) if cfg!(target_os = "windows") && e.raw_os_error() == Some(740) => {
                let mut ps_child = spawn_elevated(&exe_owned, &work_owned, &silent_args)?;
                std::thread::spawn(move || {
                    let code = ps_child
                        .wait()
                        .ok()
                        .and_then(|s| s.code())
                        .map(|c| c as u32)
                        .unwrap_or(0);
                    let elapsed_ms = started.elapsed().as_millis() as u64;
                    if let Some(cb) = on_exit {
                        cb(code, elapsed_ms);
                    }
                });
            }
            Err(e) => {
                return Err(format!("No se pudo iniciar el instalador: {e}"));
            }
        }
    }

    Ok(SandboxLaunchResult {
        backend_used: "installer-compat".to_string(),
        mode: ctx.item.isolation.mode,
        permissions_active: ctx.item.isolation.permissions.clone(),
        saves_dir: saves_dir.to_string_lossy().to_string(),
        ephemeral_dir: ephemeral_dir.to_string_lossy().to_string(),
        firewall_applied: false,
        restricted_token_applied: false,
        low_integrity_applied: false,
        ui_limits_applied: false,
        warnings,
    })
}

pub fn launch_with_policy(ctx: &SandboxLaunchContext<'_>) -> Result<SandboxLaunchResult, String> {
    if ctx.item.is_installer && ctx.item.isolation.backend != SandboxBackendKind::Vm {
        return launch_installer_compatible(ctx);
    }
    match ctx.item.isolation.backend {
        SandboxBackendKind::Restricted => WindowsRestrictedBackend.launch(ctx),
        SandboxBackendKind::AppContainer => WindowsAppContainerBackend.launch(ctx),
        SandboxBackendKind::Vm => WindowsSandboxBackend.launch(ctx),
    }
}

pub struct WindowsAppContainerBackend;

impl SandboxBackend for WindowsAppContainerBackend {
    fn name(&self) -> &'static str {
        "appcontainer"
    }

    fn launch(&self, ctx: &SandboxLaunchContext<'_>) -> Result<SandboxLaunchResult, String> {
        let (saves_dir, ephemeral_dir, session_dir) = prepare_sandbox_dirs(ctx.data_dir, ctx.item)?;
        let clean_env = build_clean_env(
            &saves_dir,
            &ephemeral_dir,
            session_dir.as_deref(),
            Some(ctx.work_dir),
            ctx.item.isolation.mode == GameMode::Single,
            None,
        );
        let mut warnings = Vec::new();

        #[cfg(target_os = "windows")]
        let ui_limits = launch_windows_appcontainer(
            ctx.item,
            ctx.exe_path,
            ctx.work_dir,
            &clean_env,
            &saves_dir,
            &ephemeral_dir,
            session_dir.as_deref(),
            ctx.on_exit.clone(),
            &mut warnings,
        )?;

        #[cfg(not(target_os = "windows"))]
        {
            let _ = (clean_env, &mut warnings);
            return Err("WindowsAppContainerBackend solo está disponible en Windows.".to_string());
        }

        Ok(SandboxLaunchResult {
            backend_used: self.name().to_string(),
            mode: ctx.item.isolation.mode,
            permissions_active: ctx.item.isolation.permissions.clone(),
            saves_dir: saves_dir.to_string_lossy().to_string(),
            ephemeral_dir: ephemeral_dir.to_string_lossy().to_string(),
            firewall_applied: true, // AppContainer enforces network isolation natively via capabilities
            restricted_token_applied: true,
            low_integrity_applied: true,
            ui_limits_applied: ui_limits,
            warnings,
        })
    }
}

#[cfg(target_os = "windows")]
fn needs_single_core_affinity(exe_path: &Path) -> bool {
    let lower = exe_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "gta_sa.exe" | "gtasa.exe" | "gta-vc.exe" | "gta3.exe"
    )
}

#[cfg(target_os = "windows")]
fn launch_windows_appcontainer(
    item: &LibraryItem,
    exe_path: &Path,
    work_dir: &Path,
    clean_env: &HashMap<String, String>,
    saves_dir: &Path,
    ephemeral_dir: &Path,
    session_dir: Option<&Path>,
    on_exit: Option<Arc<dyn Fn(u32, u64) + Send + Sync>>,
    warnings: &mut Vec<String>,
) -> Result<bool, String> {
    use std::ffi::OsStr;
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{w, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL, PSID};
    use windows::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSidToSidW,
    };
    use windows::Win32::Security::Isolation::{
        CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
    };
    use windows::Win32::Security::{
        SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES,
    };
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicUIRestrictions,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_AFFINITY,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_UILIMIT_EXITWINDOWS,
        JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    use windows::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
        InitializeProcThreadAttributeList, UpdateProcThreadAttribute, WaitForSingleObject,
        CREATE_UNICODE_ENVIRONMENT, DETACHED_PROCESS, EXTENDED_STARTUPINFO_PRESENT, INFINITE,
        LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, STARTUPINFOEXW,
    };

    const PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY_VAL: usize = 0x0002_0007;
    const PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES_VAL: usize = 0x0002_0009;
    const PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_NO_REMOTE_VAL: u64 = 1u64 << 52;
    const PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_NO_LOW_LABEL_VAL: u64 = 1u64 << 56;
    const SE_GROUP_ENABLED_VAL: u32 = 0x0000_0004;

    unsafe {
        let safe_id: String = item
            .id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(40)
            .collect();
        let profile_name_str = format!("Hextapp.Game.{safe_id}");
        let profile_name_w: Vec<u16> = OsStr::new(&profile_name_str)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let app_sid = match CreateAppContainerProfile(
            PCWSTR(profile_name_w.as_ptr()),
            w!("Hextapp Game Sandbox"),
            w!("Per-game AppContainer isolation profile"),
            None,
        ) {
            Ok(sid) => sid,
            Err(_) => DeriveAppContainerSidFromAppContainerName(PCWSTR(profile_name_w.as_ptr()))
                .map_err(|e| format!("No se pudo derivar AppContainer SID: {e}"))?,
        };

        // Grant ACLs ONLY to this game's unique AppContainer SID
        let mut sid_str_pwstr = PWSTR::null();
        if ConvertSidToStringSidW(app_sid, &mut sid_str_pwstr).is_ok() && !sid_str_pwstr.is_null()
        {
            let mut len = 0usize;
            while *sid_str_pwstr.0.add(len) != 0 {
                len += 1;
            }
            let sid_str = String::from_utf16_lossy(std::slice::from_raw_parts(sid_str_pwstr.0, len));
            let _ = LocalFree(HLOCAL(sid_str_pwstr.0 as *mut _));

            // Allow Modify (M) on install_path and work_dir so games that write
            // local saves, configs, or INI files beside their executable succeed.
            let install_perm = "(OI)(CI)M";
            let _ = cmd_hidden("icacls")
                .arg(&item.install_path)
                .args(["/grant", &format!("*{sid_str}:{install_perm}"), "/Q"])
                .output();

            if work_dir != Path::new(&item.install_path) && work_dir.exists() {
                let _ = cmd_hidden("icacls")
                    .arg(work_dir)
                    .args(["/grant", &format!("*{sid_str}:{install_perm}"), "/Q"])
                    .output();
            }

            if item.is_installer {
                let target_dir = default_installer_target_dir(&item.title);
                if fs::create_dir_all(&target_dir).is_ok() {
                    let _ = cmd_hidden("icacls")
                        .arg(&target_dir)
                        .args(["/grant", &format!("*{sid_str}:(OI)(CI)F"), "/Q"])
                        .output();
                }
            }

            let rw_grant = format!("*{sid_str}:(OI)(CI)F");
            for dir in std::iter::once(saves_dir)
                .chain(std::iter::once(ephemeral_dir))
                .chain(session_dir)
            {
                let _ = cmd_hidden("icacls")
                    .arg(dir)
                    .args(["/grant", &rw_grant, "/Q"])
                    .output();
            }
        }

        // Map policy -> AppContainer capabilities
        // Single: [] (no network!)
        // Multi: internetClient (S-1-15-3-1)
        // Multi + P2p: + internetClientServer (S-1-15-3-2)
        let mut cap_sids_raw: Vec<PSID> = Vec::new();
        if item.isolation.mode == GameMode::Multi {
            let mut inet_sid = PSID::default();
            if ConvertStringSidToSidW(w!("S-1-15-3-1"), &mut inet_sid).is_ok() {
                cap_sids_raw.push(inet_sid);
            }
            if item.isolation.permissions.contains(&SandboxPermission::P2p) {
                let mut p2p_sid = PSID::default();
                if ConvertStringSidToSidW(w!("S-1-15-3-2"), &mut p2p_sid).is_ok() {
                    cap_sids_raw.push(p2p_sid);
                }
            }
        }

        let mut cap_attrs: Vec<SID_AND_ATTRIBUTES> = cap_sids_raw
            .iter()
            .map(|&s| SID_AND_ATTRIBUTES {
                Sid: s,
                Attributes: SE_GROUP_ENABLED_VAL,
            })
            .collect();

        let mut sec_caps = SECURITY_CAPABILITIES {
            AppContainerSid: app_sid,
            Capabilities: if cap_attrs.is_empty() {
                std::ptr::null_mut()
            } else {
                cap_attrs.as_mut_ptr()
            },
            CapabilityCount: cap_attrs.len() as u32,
            Reserved: 0,
        };

        // Job Object limits
        let job = CreateJobObjectW(None, None)
            .map_err(|e| format!("Failed to create Job Object: {e}"))?;
        let max_procs = item.isolation.max_processes.unwrap_or(64).max(4);
        let mut job_info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        job_info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        job_info.BasicLimitInformation.ActiveProcessLimit = max_procs;
        let _ = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &job_info as *const _ as *const _,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        let ui_info = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
                | JOB_OBJECT_UILIMIT_EXITWINDOWS,
        };
        let ui_limits = SetInformationJobObject(
            job,
            JobObjectBasicUIRestrictions,
            &ui_info as *const _ as *const _,
            size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
        )
        .is_ok();

        // Attribute list with SECURITY_CAPABILITIES + MITIGATION_POLICY (no remote / no low-label DLLs)
        let mut attr_size = 0usize;
        let _ = InitializeProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST::default(), 2, 0, &mut attr_size);
        let mut attr_buf = vec![0u8; attr_size];
        let attr_list = LPPROC_THREAD_ATTRIBUTE_LIST(attr_buf.as_mut_ptr() as *mut _);
        InitializeProcThreadAttributeList(attr_list, 2, 0, &mut attr_size)
            .map_err(|e| format!("InitializeProcThreadAttributeList failed: {e}"))?;

        let mut mitigation_flags: u64 = PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_NO_REMOTE_VAL;
        let _ = UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY_VAL,
            Some(&mut mitigation_flags as *mut _ as *const _),
            size_of::<u64>(),
            None,
            None,
        );

        if let Err(e) = UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES_VAL,
            Some(&mut sec_caps as *mut _ as *const _),
            size_of::<SECURITY_CAPABILITIES>(),
            None,
            None,
        ) {
            DeleteProcThreadAttributeList(attr_list);
            let _ = CloseHandle(job);
            return Err(format!("UpdateProcThreadAttribute failed: {e}"));
        }

        let mut cmd_line: Vec<u16> = OsStr::new(&format!("\"{}\"", exe_path.display()))
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let work_dir_w: Vec<u16> = work_dir
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let env_block = build_sorted_env_block(clean_env);

        let mut desktop_w: Vec<u16> = OsStr::new("WinSta0\\Default")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut si_ex: STARTUPINFOEXW = zeroed();
        si_ex.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si_ex.StartupInfo.lpDesktop = PWSTR(desktop_w.as_mut_ptr());
        si_ex.lpAttributeList = attr_list;
        let mut pi: PROCESS_INFORMATION = zeroed();

        let res = CreateProcessW(
            None,
            PWSTR(cmd_line.as_mut_ptr()),
            None,
            None,
            false,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | DETACHED_PROCESS,
            Some(env_block.as_ptr() as *const _),
            PCWSTR(work_dir_w.as_ptr()),
            &si_ex.StartupInfo,
            &mut pi,
        );

        DeleteProcThreadAttributeList(attr_list);
        for s in cap_sids_raw {
            let _ = LocalFree(HLOCAL(s.0));
        }

        match res {
            Ok(_) => {
                let _ = AssignProcessToJobObject(job, pi.hProcess);
                let _ = CloseHandle(pi.hThread);
                let proc_raw = pi.hProcess.0;
                let job_raw = job.0;
                let started = Instant::now();
                std::thread::spawn(move || {
                    let p = HANDLE(proc_raw);
                    let j = HANDLE(job_raw);
                    WaitForSingleObject(p, INFINITE);
                    let mut code = 0u32;
                    let _ = GetExitCodeProcess(p, &mut code);
                    let elapsed = started.elapsed().as_millis() as u64;
                    if code != 0 {
                        eprintln!("[pc_sandbox] appcontainer child exited with code 0x{code:08X} ({code}) in {elapsed}ms");
                    }
                    if let Some(cb) = on_exit {
                        cb(code, elapsed);
                    }
                    let _ = CloseHandle(p);
                    let _ = CloseHandle(j);
                });
                Ok(ui_limits)
            }
            Err(e) if e.code().0 as u32 & 0xFFFF == 225 => {
                let _ = CloseHandle(job);
                Err(
                    "Windows Defender bloqueó el ejecutable antes de iniciar el contenedor (0x800700E1). Revisa su hash SHA-256 en el botón del escudo (VirusTotal). Si verificas que es un falso positivo y lo permites manualmente en el Historial de protección de Seguridad de Windows, Hextapp lo ejecutará aislado dentro de AppContainer."
                        .to_string(),
                )
            }
            Err(e) => {
                let _ = CloseHandle(job);
                warnings.push(format!("AppContainer CreateProcessW error: {e}"));
                Err(format!("No se pudo iniciar en AppContainer: {e}"))
            }
        }
    }
}

#[cfg(target_os = "windows")]
struct WindowsLaunchFlags {
    restricted_token: bool,
    low_integrity: bool,
    ui_limits: bool,
}

#[cfg(target_os = "windows")]
fn launch_windows_restricted(
    install_path: &Path,
    exe_path: &Path,
    work_dir: &Path,
    clean_env: &HashMap<String, String>,
    extra_args: Option<&str>,
    max_processes: u32,
    on_exit: Option<Arc<dyn Fn(u32, u64) + Send + Sync>>,
    warnings: &mut Vec<String>,
) -> Result<WindowsLaunchFlags, String> {
    use std::ffi::OsStr;
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        CreateRestrictedToken, LUA_TOKEN, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY,
        TOKEN_DUPLICATE, TOKEN_QUERY,
    };
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicUIRestrictions,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_AFFINITY,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_UILIMIT_EXITWINDOWS,
        JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    use windows::Win32::System::Threading::{
        CreateProcessAsUserW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken,
        WaitForSingleObject, CREATE_UNICODE_ENVIRONMENT, INFINITE,
        PROCESS_INFORMATION, STARTUPINFOW,
    };

    unsafe {
        // 1. Create Job Object: kills tree on close + configurable process cap + UI/clipboard isolation
        let job = CreateJobObjectW(None, None)
            .map_err(|e| format!("Failed to create Windows Job Object: {e}"))?;
        let mut job_info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        job_info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        job_info.BasicLimitInformation.ActiveProcessLimit = max_processes;
        if needs_single_core_affinity(exe_path) {
            // Classic RenderWare GTA titles (gta_sa.exe, gta-vc.exe, gta3.exe) suffer from
            // a multi-core DirectInput8 mouse freeze on Windows 10/11 unless pinned to core 0.
            job_info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_AFFINITY;
            job_info.BasicLimitInformation.Affinity = 1;
        }

        if let Err(e) = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &job_info as *const _ as *const _,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) {
            let _ = CloseHandle(job);
            return Err(format!("Failed to configure Job Object limits: {e}"));
        }

        let ui_info = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
                | JOB_OBJECT_UILIMIT_EXITWINDOWS,
        };
        let ui_limits = SetInformationJobObject(
            job,
            JobObjectBasicUIRestrictions,
            &ui_info as *const _ as *const _,
            size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
        )
        .is_ok();
        if !ui_limits {
            warnings.push("No se pudieron aplicar límites UI/Portapapeles en el Job Object.".to_string());
        }

        // 2. Build Restricted Token:
        // - LUA_TOKEN + Deny-only for BUILTIN\Administrators (S-1-5-32-544)
        //   strips all admin privileges while preserving SeChangeNotifyPrivilege
        //   and Medium integrity so Windows 11's DLL loader loads UnityPlayer.dll,
        //   DirectX/Vulkan drivers, and LocalAppDataLow/Documents saves cleanly
        //   (Low Integrity causes 0xC0000135 STATUS_DLL_NOT_FOUND on Win11).
        let mut current_token = HANDLE::default();
        let mut restricted_token = HANDLE::default();
        let low_integrity_applied = false;

        let token_ok = OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT,
            &mut current_token,
        )
        .is_ok()
            && {
                CreateRestrictedToken(
                    current_token,
                    LUA_TOKEN,
                    None,
                    None,
                    None,
                    &mut restricted_token,
                )
                .is_ok()
            };

        if !current_token.is_invalid() {
            let _ = CloseHandle(current_token);
        }

        if token_ok {
            let exe_path_w: Vec<u16> = exe_path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let cmd_str = match extra_args {
                Some(a) if !a.trim().is_empty() => format!("\"{}\" {}", exe_path.display(), a),
                _ => format!("\"{}\"", exe_path.display()),
            };
            let mut cmd_line: Vec<u16> = OsStr::new(&cmd_str)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let work_dir_w: Vec<u16> = work_dir
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            let env_block = build_sorted_env_block(clean_env);

            let mut desktop_w: Vec<u16> = OsStr::new("WinSta0\\Default")
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let mut si: STARTUPINFOW = zeroed();
            si.cb = size_of::<STARTUPINFOW>() as u32;
            si.lpDesktop = PWSTR(desktop_w.as_mut_ptr());
            let mut pi: PROCESS_INFORMATION = zeroed();

            let res = CreateProcessAsUserW(
                restricted_token,
                PCWSTR(exe_path_w.as_ptr()),
                PWSTR(cmd_line.as_mut_ptr()),
                None,
                None,
                false,
                CREATE_UNICODE_ENVIRONMENT,
                Some(env_block.as_ptr() as *const _),
                PCWSTR(work_dir_w.as_ptr()),
                &si,
                &mut pi,
            );
            let _ = CloseHandle(restricted_token);

            match res {
                Ok(_) => {
                    let _ = AssignProcessToJobObject(job, pi.hProcess);
                    let _ = CloseHandle(pi.hThread);
                    let proc_raw = pi.hProcess.0;
                    let job_raw = job.0;
                    let started = Instant::now();
                    let install_owned = install_path.to_path_buf();
                    let work_owned = work_dir.to_path_buf();
                    std::thread::spawn(move || {
                        let p = HANDLE(proc_raw);
                        let j = HANDLE(job_raw);
                        WaitForSingleObject(p, INFINITE);
                        let mut code = 0u32;
                        let _ = GetExitCodeProcess(p, &mut code);
                        let elapsed = started.elapsed().as_millis() as u64;
                        if code != 0 {
                            eprintln!("[pc_sandbox] restricted child exited with code 0x{code:08X} ({code}) in {elapsed}ms");
                        }
                        harden_install_dir(&install_owned, Some(&work_owned));
                        if let Some(cb) = on_exit {
                            cb(code, elapsed);
                        }
                        let _ = CloseHandle(p);
                        let _ = CloseHandle(j);
                    });
                    return Ok(WindowsLaunchFlags {
                        restricted_token: true,
                        low_integrity: low_integrity_applied,
                        ui_limits,
                    });
                }
                Err(e) if e.code().0 as u32 & 0xFFFF == 225 => {
                    let _ = CloseHandle(job);
                    return Err(
                        "Windows Defender bloqueó el ejecutable antes de iniciar el sandbox (0x800700E1). Revisa su hash SHA-256 en el botón del escudo (VirusTotal)."
                            .to_string(),
                    );
                }
                Err(e) if e.code().0 as u32 & 0xFFFF == 740 => {
                    let _ = CloseHandle(job);
                    return Err(
                        "Este ejecutable requiere elevación UAC (error 740). Por seguridad, Hextapp nunca ejecuta juegos no confiables como Administrador. Cambia el backend a 'Windows Sandbox (VM)' en la configuración del juego."
                            .to_string(),
                    );
                }
                Err(e) => {
                    warnings.push(format!(
                        "Token restringido no pudo iniciar el proceso ({e}); degradando a Job Object + entorno limpio (sin aislamiento de archivos)."
                    ));
                }
            }
        } else {
            warnings.push(
                "No se pudo crear token restringido; aplicando solo Job Object y entorno limpio."
                    .to_string(),
            );
        }

        let mut cmd = Command::new(exe_path);
        cmd.current_dir(work_dir).env_clear().envs(clean_env);
        match cmd.spawn() {
            Ok(mut child) => {
                let proc_handle = HANDLE(child.as_raw_handle() as isize);
                let _ = AssignProcessToJobObject(job, proc_handle);
                let job_raw = job.0;
                std::thread::spawn(move || {
                    let _ = child.wait();
                    let _ = CloseHandle(HANDLE(job_raw));
                });
                Ok(WindowsLaunchFlags {
                    restricted_token: false,
                    low_integrity: false,
                    ui_limits,
                })
            }
            Err(e) if e.raw_os_error() == Some(740) => {
                let _ = CloseHandle(job);
                Err(
                    "Este ejecutable requiere elevación UAC (error 740). Por seguridad, Hextapp nunca ejecuta juegos no confiables como Administrador. Cambia el backend a 'Windows Sandbox (VM)' en la configuración del juego."
                        .to_string(),
                )
            }
            Err(e) => {
                let _ = CloseHandle(job);
                Err(format!("Failed to start game: {e}"))
            }
        }
    }
}

/// Silently scans `target_path` with Windows Defender (`MpCmdRun.exe`) using `CREATE_NO_WINDOW`.
/// Returns `Ok(true)` if clean, `Ok(false)` if Defender CLI is unavailable, or `Err(...)` if a threat is found.
pub fn scan_with_windows_defender(target_path: &Path) -> Result<bool, String> {
    if !cfg!(target_os = "windows") {
        return Ok(false);
    }
    let prog_files = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
    let mp = PathBuf::from(prog_files)
        .join("Windows Defender")
        .join("MpCmdRun.exe");
    if !mp.exists() {
        return Ok(false);
    }
    let out = cmd_hidden(&mp)
        .args(["-Scan", "-ScanType", "3", "-File"])
        .arg(target_path)
        .arg("-DisableRemediation")
        .output();
    match out {
        Ok(o) => match o.status.code() {
            Some(0) => Ok(true),
            Some(2) => Err(format!(
                "Windows Defender detectó una amenaza en {}. Ejecución bloqueada por seguridad.",
                target_path.file_name().and_then(|n| n.to_str()).unwrap_or("el juego")
            )),
            _ => Ok(false),
        },
        Err(_) => Ok(false),
    }
}

#[derive(Debug, Clone, Default)]
pub struct PersistenceSnapshot {
    pub run_keys: std::collections::HashSet<String>,
    pub run_once_keys: std::collections::HashSet<String>,
    pub startup_files: std::collections::HashSet<String>,
}

fn query_reg_value_names(key_path: &str) -> std::collections::HashSet<String> {
    let mut set = std::collections::HashSet::new();
    if !cfg!(target_os = "windows") {
        return set;
    }
    let Ok(out) = cmd_hidden("reg").args(["query", key_path]).output() else {
        return set;
    };
    if !out.status.success() {
        return set;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("HKEY_") {
            continue;
        }
        if let Some(name) = trimmed.split("    ").next().map(|s| s.trim()) {
            if !name.is_empty() && name != "(Default)" && name != "(Predeterminado)" {
                set.insert(name.to_string());
            }
        }
    }
    set
}

fn startup_folder_path() -> Option<PathBuf> {
    let appdata = std::env::var("APPDATA").ok()?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup"),
    )
}

fn list_startup_files() -> std::collections::HashSet<String> {
    let mut set = std::collections::HashSet::new();
    if let Some(dir) = startup_folder_path() {
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                set.insert(e.file_name().to_string_lossy().to_string());
            }
        }
    }
    set
}

/// Captures a lightweight snapshot (~5ms) of user autorun registry keys and Startup folder
/// right before launching a game. Zero CPU overhead while the game runs.
pub fn snapshot_autorun() -> PersistenceSnapshot {
    if !cfg!(target_os = "windows") {
        return PersistenceSnapshot::default();
    }
    PersistenceSnapshot {
        run_keys: query_reg_value_names(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run"),
        run_once_keys: query_reg_value_names(r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce"),
        startup_files: list_startup_files(),
    }
}

/// Audits user autorun locations AFTER a game exits and automatically removes any new
/// persistence entries injected during the session. Returns the list of neutralized entries.
pub fn audit_and_clean_persistence(before: &PersistenceSnapshot) -> Vec<String> {
    if !cfg!(target_os = "windows") {
        return Vec::new();
    }
    let mut removed = Vec::new();
    let run_path = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    for name in query_reg_value_names(run_path).difference(&before.run_keys) {
        let _ = cmd_hidden("reg")
            .args(["delete", run_path, "/v", name, "/f"])
            .output();
        removed.push(format!("HKCU\\...\\Run\\{name}"));
    }
    let run_once_path = r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce";
    for name in query_reg_value_names(run_once_path).difference(&before.run_once_keys) {
        let _ = cmd_hidden("reg")
            .args(["delete", run_once_path, "/v", name, "/f"])
            .output();
        removed.push(format!("HKCU\\...\\RunOnce\\{name}"));
    }
    if let Some(dir) = startup_folder_path() {
        for fname in list_startup_files().difference(&before.startup_files) {
            let p = dir.join(fname);
            let _ = fs::remove_file(&p);
            removed.push(format!("Startup\\{fname}"));
        }
    }
    removed
}

/// Applies real Windows Firewall rules for a game using a single on-demand UAC prompt
/// (only triggered when the user clicks "Aplicar Firewall real" in the Seguridad modal).
pub fn apply_firewall_elevated(
    item_id: &str,
    exe_path: &Path,
    policy: &IsolationPolicy,
) -> Result<(), String> {
    if !cfg!(target_os = "windows") {
        return Err("Solo disponible en Windows.".to_string());
    }
    let safe_id: String = item_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let out_rule = format!("HextappSandbox_{safe_id}_Out");
    let in_rule = format!("HextappSandbox_{safe_id}_In");
    let exe_str = exe_path.to_string_lossy().replace('\'', "''");
    let out_action = if policy.mode == GameMode::Single { "block" } else { "allow" };
    let in_action = if policy.mode == GameMode::Multi
        && policy.permissions.contains(&SandboxPermission::P2p)
    {
        "allow"
    } else {
        "block"
    };

    let ps_inner = format!(
        "netsh advfirewall firewall delete rule name='{out_rule}' | Out-Null; \
         netsh advfirewall firewall delete rule name='{in_rule}' | Out-Null; \
         netsh advfirewall firewall add rule name='{out_rule}' dir=out action={out_action} program='{exe_str}' enable=yes | Out-Null; \
         netsh advfirewall firewall add rule name='{in_rule}' dir=in action={in_action} program='{exe_str}' enable=yes | Out-Null"
    );
    let wrapper = format!(
        "Start-Process powershell -Verb RunAs -WindowStyle Hidden -Wait -ArgumentList '-NoProfile','-WindowStyle','Hidden','-Command',\"{}\"",
        ps_inner.replace('"', "\\\"")
    );
    let out = cmd_hidden("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &wrapper])
        .output()
        .map_err(|e| format!("No se pudo lanzar la elevación de Firewall: {e}"))?;
    if !out.status.success() {
        return Err("Elevación UAC cancelada o fallida al aplicar Firewall.".to_string());
    }
    Ok(())
}
