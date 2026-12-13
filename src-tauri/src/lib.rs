mod android_container;
mod detector;
mod discord_rpc;
mod emulator_input;
mod emulators;
pub mod integrity;
pub mod manifest_verifier;
pub mod models;
mod nexus_extractor;
pub mod pc_sandbox;
mod win_embed;

use directories::UserDirs;
use futures_util::StreamExt;
use models::{
    CompatSettings, DownloadProgress, EmulatorInputMode, EmulatorStatus, ExeReputationReport,
    ExecutableCandidate, IsolationPolicy, LauncherSettings, LibraryItem, SandboxCapabilities,
};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

struct AppState {
    data_dir: PathBuf,
    library: Mutex<Vec<LibraryItem>>,
    settings: Mutex<LauncherSettings>,
    cancellations: Mutex<HashMap<String, Arc<AtomicBool>>>,
    pauses: Mutex<HashMap<String, Arc<AtomicBool>>>,
    auth_token: Mutex<Option<String>>,
    discord: discord_rpc::DiscordRpcHandle,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AuthSession {
    token: String,
}

fn default_settings() -> LauncherSettings {
    let base = UserDirs::new()
        .and_then(|u| u.home_dir().to_str().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    LauncherSettings {
        games_dir: base.join("HextappGames").to_string_lossy().to_string(),
        emulators_dir: base.join("HextappEmulators").to_string_lossy().to_string(),
        delete_archive_after_extract: true,
        emulator_input_mode: EmulatorInputMode::Keyboard,
    }
}

fn load_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_json<T: serde::Serialize>(path: &Path, val: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Create dir failed: {e}"))?;
    }
    let body = serde_json::to_string_pretty(val).map_err(|e| format!("Serialize error: {e}"))?;
    fs::write(path, body).map_err(|e| format!("Write file failed: {e}"))
}

fn emit_progress(app: &AppHandle, payload: DownloadProgress) {
    let _ = app.emit("task-progress", payload);
}

#[tauri::command]
async fn graphql_query(
    state: State<'_, AppState>,
    query: String,
    variables: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let token = state.auth_token.lock().unwrap().clone();
    run_graphql(&query, variables, token.as_deref()).await
}

async fn run_graphql(
    query: &str,
    variables: Option<serde_json::Value>,
    token: Option<&str>,
) -> Result<serde_json::Value, String> {
    let client = reqwest::Client::new();
    let payload = serde_json::json!({
        "query": query,
        "variables": variables.unwrap_or_else(|| serde_json::json!({}))
    });
    let mut req = client
        .post("https://api.hextapp.com/graphql")
        .header("Content-Type", "application/json");
    if let Some(tok) = token {
        if !tok.is_empty() {
            req = req.header("Authorization", format!("Bearer {tok}"));
        }
    }
    let resp = req
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("GraphQL request failed: {e}"))?;

    let status = resp.status();
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid GraphQL JSON ({status}): {e}"))?;

    if !status.is_success() {
        return Err(format!("GraphQL HTTP {status}: {json}"));
    }
    Ok(json)
}

fn extract_gql_error(json: &serde_json::Value) -> Option<String> {
    json.get("errors")
        .and_then(|e| e.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.get("message"))
        .and_then(|m| m.as_str())
        .map(|s| s.to_string())
}

#[tauri::command]
async fn auth_login(
    state: State<'_, AppState>,
    identifier: String,
    password: String,
) -> Result<serde_json::Value, String> {
    let q = "mutation Login($input: LoginInput!) { login(input: $input) { token user { id name username email avatar role } } }";
    let vars = serde_json::json!({ "input": { "email": identifier, "password": password } });
    let json = run_graphql(q, Some(vars), None).await?;
    if let Some(err) = extract_gql_error(&json) {
        return Err(err);
    }
    let login_data = json
        .get("data")
        .and_then(|d| d.get("login"))
        .ok_or_else(|| "Unexpected login response".to_string())?;
    let token = login_data
        .get("token")
        .and_then(|t| t.as_str())
        .ok_or_else(|| "Missing token".to_string())?
        .to_string();
    let user = login_data
        .get("user")
        .cloned()
        .ok_or_else(|| "Missing user".to_string())?;

    save_json(&state.data_dir.join("auth_session.json"), &AuthSession { token: token.clone() })?;
    *state.auth_token.lock().unwrap() = Some(token);
    Ok(user)
}

#[tauri::command]
async fn auth_register(
    state: State<'_, AppState>,
    name: String,
    username: String,
    email: String,
    password: String,
) -> Result<serde_json::Value, String> {
    let q = "mutation Register($input: RegisterInput!) { register(input: $input) { token user { id name username email avatar role } } }";
    let vars = serde_json::json!({
        "input": {
            "name": name,
            "username": username,
            "email": email,
            "password": password
        }
    });
    let json = run_graphql(q, Some(vars), None).await?;
    if let Some(err) = extract_gql_error(&json) {
        return Err(err);
    }
    let reg_data = json
        .get("data")
        .and_then(|d| d.get("register"))
        .ok_or_else(|| "Unexpected register response".to_string())?;
    let token = reg_data
        .get("token")
        .and_then(|t| t.as_str())
        .ok_or_else(|| "Missing token".to_string())?
        .to_string();
    let user = reg_data
        .get("user")
        .cloned()
        .ok_or_else(|| "Missing user".to_string())?;

    save_json(&state.data_dir.join("auth_session.json"), &AuthSession { token: token.clone() })?;
    *state.auth_token.lock().unwrap() = Some(token);
    Ok(user)
}

#[tauri::command]
async fn auth_me(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let token = state.auth_token.lock().unwrap().clone();
    let Some(tok) = token else {
        return Ok(serde_json::Value::Null);
    };
    let q = "query CurrentUser { user { id name username email avatar role } }";
    let json = run_graphql(q, None, Some(&tok)).await?;
    let user = json
        .get("data")
        .and_then(|d| d.get("user"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    if user.is_null() {
        let _ = fs::remove_file(state.data_dir.join("auth_session.json"));
        *state.auth_token.lock().unwrap() = None;
    }
    Ok(user)
}

#[tauri::command]
fn auth_logout(state: State<'_, AppState>) -> Result<(), String> {
    let _ = fs::remove_file(state.data_dir.join("auth_session.json"));
    *state.auth_token.lock().unwrap() = None;
    Ok(())
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> LauncherSettings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: LauncherSettings) -> Result<(), String> {
    let emu_dir = PathBuf::from(&settings.emulators_dir);
    let mode = settings.emulator_input_mode;
    save_json(&state.data_dir.join("settings.json"), &settings)?;
    *state.settings.lock().unwrap() = settings;
    let _ = emulators::apply_input_profile_to_all_installed(&emu_dir, mode);
    Ok(())
}

#[tauri::command]
fn set_emulator_input_mode(
    state: State<'_, AppState>,
    mode: EmulatorInputMode,
) -> Result<usize, String> {
    let emu_dir = {
        let mut settings = state.settings.lock().unwrap();
        settings.emulator_input_mode = mode;
        save_json(&state.data_dir.join("settings.json"), &*settings)?;
        PathBuf::from(&settings.emulators_dir)
    };
    emulators::apply_input_profile_to_all_installed(&emu_dir, mode)
}

#[tauri::command]
fn get_library(state: State<'_, AppState>) -> Vec<LibraryItem> {
    state.library.lock().unwrap().clone()
}

/// Runs once on a background thread at startup so the UI thread is never blocked by
/// recursive directory scans or `.exe` header reads.
fn heal_library_in_background(app: AppHandle) {
    std::thread::Builder::new()
        .name("hextapp-library-heal".to_string())
        .spawn(move || {
            let snapshot = {
                let state = app.state::<AppState>();
                let lib = state.library.lock().unwrap();
                lib.clone()
            };

            let mut updates: Vec<(String, Option<String>, bool, bool)> = Vec::new();
            for item in &snapshot {
                if item.item_type != "pc" {
                    continue;
                }
                let install_root = Path::new(&item.install_path);
                let points_to_crack = item
                    .executable_path
                    .as_deref()
                    .map(|p| detector::is_inside_crack_dir(Path::new(p)))
                    .unwrap_or(false);
                let points_to_unmarked_installer = !item.is_installer
                    && item
                        .executable_path
                        .as_deref()
                        .map(|p| {
                            let ep = Path::new(p);
                            ep.exists()
                                && detector::detect_installer_kind(ep)
                                    != detector::InstallerKind::Generic
                        })
                        .unwrap_or(false);
                let needs_iso_heal = !item.is_installer
                    && item
                        .executable_path
                        .as_deref()
                        .map(|p| Path::new(p).starts_with(install_root))
                        .unwrap_or(true)
                    && detector::is_uninstalled_iso_root(install_root);

                if points_to_unmarked_installer {
                    let mut search_dirs = vec![
                        pc_sandbox::installer_output_dir(install_root),
                        pc_sandbox::default_installer_target_dir(&item.title),
                    ];
                    if let Some(stem) = item
                        .executable_path
                        .as_deref()
                        .and_then(|p| Path::new(p).file_stem())
                        .and_then(|s| s.to_str())
                    {
                        search_dirs.push(pc_sandbox::default_installer_target_dir(stem));
                    }
                    let mut found_installed = None;
                    for dir in search_dirs {
                        if !dir.exists() {
                            continue;
                        }
                        if let Some(best) = detector::scan_pc_executables(&dir)
                            .into_iter()
                            .find(|c| !c.is_installer)
                        {
                            found_installed = Some(best);
                            break;
                        }
                    }
                    if let Some(best) = found_installed {
                        updates.push((item.id.clone(), Some(best.path), false, true));
                    } else {
                        updates.push((item.id.clone(), item.executable_path.clone(), true, false));
                    }
                } else if points_to_crack || needs_iso_heal {
                    let cands = detector::scan_pc_executables(install_root);
                    if let Some(best) = cands.into_iter().next() {
                        updates.push((item.id.clone(), Some(best.path), best.is_installer, false));
                    }
                }
            }

            if updates.is_empty() {
                return;
            }
            let state = app.state::<AppState>();
            let mut changed = false;
            {
                let mut lib = state.library.lock().unwrap();
                for (id, new_exe, new_is_inst, clear_sha) in updates {
                    if let Some(entry) = lib.iter_mut().find(|i| i.id == id) {
                        if entry.executable_path != new_exe || entry.is_installer != new_is_inst {
                            entry.executable_path = new_exe;
                            entry.is_installer = new_is_inst;
                            if clear_sha {
                                entry.isolation.verified_sha256 = None;
                            }
                            changed = true;
                        }
                    }
                }
                if changed {
                    let _ = save_json(&state.data_dir.join("library.json"), &*lib);
                }
            }
            if changed {
                let _ = app.emit("library-updated", serde_json::json!({ "source": "auto-heal" }));
            }
        })
        .ok();
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(".hextapp_write_probe");
    if File::create(&probe).is_ok() {
        let _ = fs::remove_file(&probe);
        true
    } else {
        false
    }
}

fn find_newly_installed_game(
    install_root: &Path,
    title: &str,
    started_at: std::time::SystemTime,
) -> Option<ExecutableCandidate> {
    let installed_sub = pc_sandbox::installer_output_dir(install_root);
    let default_games = pc_sandbox::default_installer_target_dir(title);
    for search_dir in [&installed_sub, &default_games] {
        if !search_dir.exists() {
            continue;
        }
        let cands = detector::scan_pc_executables(search_dir);
        if let Some(best) = cands.into_iter().find(|c| !c.is_installer) {
            return Some(best);
        }
    }

    // Scan common Windows installer destinations (depth 1 and 2, e.g.
    // `C:\Program Files (x86)\Rockstar Games\GTA San Andreas`) for directories
    // created or modified during the setup wizard.
    let cutoff = started_at
        .checked_sub(std::time::Duration::from_secs(15))
        .unwrap_or(started_at);
    let title_tokens: Vec<String> = title
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|tok| tok.len() >= 3)
        .map(|s| s.to_string())
        .collect();

    let mut recent_dirs: Vec<(usize, PathBuf)> = Vec::new();
    let base_roots = [
        PathBuf::from("C:\\Program Files (x86)"),
        PathBuf::from("C:\\Program Files"),
        PathBuf::from("C:\\Games"),
    ];
    for root in base_roots {
        let Ok(rd1) = fs::read_dir(&root) else {
            continue;
        };
        for e1 in rd1.flatten() {
            let p1 = e1.path();
            if !p1.is_dir() {
                continue;
            }
            let mut check_dirs = vec![p1.clone()];
            if let Ok(rd2) = fs::read_dir(&p1) {
                for e2 in rd2.flatten() {
                    let p2 = e2.path();
                    if p2.is_dir() {
                        check_dirs.push(p2);
                    }
                }
            }
            for d in check_dirs {
                let is_recent = fs::metadata(&d)
                    .ok()
                    .and_then(|m| m.modified().ok().or_else(|| m.created().ok()))
                    .map(|t| t >= cutoff)
                    .unwrap_or(false);
                if !is_recent {
                    continue;
                }
                let lower_path = d.to_string_lossy().to_ascii_lowercase();
                let score = title_tokens
                    .iter()
                    .filter(|tok| lower_path.contains(tok.as_str()))
                    .count();
                recent_dirs.push((score, d));
            }
        }
    }
    recent_dirs.sort_by(|a, b| b.0.cmp(&a.0));

    for (_, dir) in recent_dirs {
        let cands = detector::scan_pc_executables(&dir);
        if let Some(best) = cands.into_iter().find(|c| !c.is_installer) {
            return Some(best);
        }
    }

    // Fallback: check install_root itself only if it is NOT an uninstalled DVD/ISO root
    // (otherwise a cancelled/failed setup would wrongly pick DVD helper binaries).
    if install_root.exists() && !detector::is_uninstalled_iso_root(install_root) {
        let cands = detector::scan_pc_executables(install_root);
        if let Some(best) = cands.into_iter().find(|c| !c.is_installer) {
            return Some(best);
        }
    }
    None
}

#[tauri::command]
fn get_emulators(state: State<'_, AppState>) -> Result<Vec<EmulatorStatus>, String> {
    let emu_dir = PathBuf::from(&state.settings.lock().unwrap().emulators_dir);
    emulators::list_emulator_statuses(&emu_dir)
}

#[tauri::command]
fn get_registry_json() -> String {
    include_str!("../../emulators-registry.json").to_string()
}

#[tauri::command]
async fn scan_executables(install_path: String, title: Option<String>) -> Vec<ExecutableCandidate> {
    tokio::task::spawn_blocking(move || {
        let mut list = detector::scan_pc_executables(Path::new(&install_path));
        if let Some(t) = title {
            let extra = pc_sandbox::default_installer_target_dir(&t);
            if extra.exists() && extra != Path::new(&install_path) {
                for cand in detector::scan_pc_executables(&extra) {
                    if !list.iter().any(|x| x.path == cand.path) {
                        list.push(cand);
                    }
                }
            }
        }
        list
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
fn set_item_launch_mode(
    state: State<'_, AppState>,
    item_id: String,
    item_type: String,
    console_slug: Option<String>,
) -> Result<LibraryItem, String> {
    let clean_type = item_type.trim().to_ascii_lowercase();
    if !matches!(clean_type.as_str(), "pc" | "retro" | "android") {
        return Err(format!("Unsupported item_type: {item_type}"));
    }

    let mut lib = state.library.lock().unwrap();
    let item = lib
        .iter_mut()
        .find(|i| i.id == item_id)
        .ok_or_else(|| "Item not found".to_string())?;

    item.item_type = clean_type.clone();
    item.console_slug = if clean_type == "retro" {
        console_slug
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let install_path = PathBuf::from(&item.install_path);
    if clean_type == "pc" {
        let cands = detector::scan_pc_executables(&install_path);
        if let Some(best) = cands.first() {
            item.executable_path = Some(best.path.clone());
            item.is_installer = best.is_installer;
            item.status = "installed".to_string();
        } else {
            item.executable_path = None;
            item.is_installer = false;
            item.status = "needs_exe_selection".to_string();
        }
    } else if clean_type == "retro" {
        let needs_rescan = item
            .executable_path
            .as_deref()
            .map(|p| {
                let low = p.to_ascii_lowercase();
                low.ends_with(".exe") || !Path::new(p).exists()
            })
            .unwrap_or(true);
        if needs_rescan {
            let reg = emulators::load_registry()?;
            item.executable_path = item
                .console_slug
                .as_deref()
                .and_then(|c| reg.systems.get(c))
                .and_then(|sys| detector::find_rom_file(&install_path, &sys.extensions))
                .map(|p| p.to_string_lossy().to_string());
        }
        item.is_installer = false;
        item.status = "installed".to_string();
    } else {
        item.is_installer = false;
        item.status = "installed".to_string();
    }

    let updated = item.clone();
    save_json(&state.data_dir.join("library.json"), &*lib)?;
    Ok(updated)
}

#[tauri::command]
fn set_item_executable(
    state: State<'_, AppState>,
    item_id: String,
    executable_path: String,
    is_installer: bool,
) -> Result<LibraryItem, String> {
    let mut lib = state.library.lock().unwrap();
    let item = lib
        .iter_mut()
        .find(|i| i.id == item_id)
        .ok_or_else(|| "Item not found in library".to_string())?;
    item.executable_path = Some(executable_path);
    item.is_installer = is_installer;
    item.status = "installed".to_string();
    let updated = item.clone();
    save_json(&state.data_dir.join("library.json"), &*lib)?;
    Ok(updated)
}

#[tauri::command]
fn get_android_container_status(
    state: State<'_, AppState>,
) -> android_container::AndroidContainerStatus {
    let emu_dir = PathBuf::from(&state.settings.lock().unwrap().emulators_dir);
    android_container::get_status(&emu_dir)
}

#[tauri::command]
fn start_android_container(avd_name: Option<String>) -> Result<String, String> {
    android_container::start_container(avd_name)
}

#[tauri::command]
fn stop_android_container(state: State<'_, AppState>) -> Result<(), String> {
    let emu_dir = PathBuf::from(&state.settings.lock().unwrap().emulators_dir);
    android_container::stop_container(&emu_dir)
}

#[tauri::command]
fn get_android_avd_config(avd_name: String) -> Result<android_container::AvdEngineConfig, String> {
    android_container::get_avd_config(&avd_name)
}

#[tauri::command]
fn save_android_avd_config(config: android_container::AvdEngineConfig) -> Result<(), String> {
    android_container::save_avd_config(&config)
}

#[tauri::command]
async fn create_android_instance(
    name: String,
    api_level: String,
    tag: String,
    abi: String,
    cores: u32,
    ram_mb: u32,
    width: u32,
    height: u32,
) -> Result<String, String> {
    android_container::create_android_instance(name, api_level, tag, abi, cores, ram_mb, width, height).await
}

#[tauri::command]
async fn embed_android_window() -> Result<bool, String> {
    Ok(false)
}

#[tauri::command]
fn set_android_window_visible(_visible: bool) {}

#[tauri::command]
fn send_android_key(state: State<'_, AppState>, keycode: i32) -> Result<(), String> {
    let emu_dir = PathBuf::from(&state.settings.lock().unwrap().emulators_dir);
    let Some(adb) = android_container::find_adb(&emu_dir) else {
        return Err("ADB not found".to_string());
    };
    let mut cmd = Command::new(adb);
    cmd.args(["shell", "input", "keyevent", &keycode.to_string()]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn()
        .map_err(|e| format!("Failed to send keyevent: {e}"))?;
    Ok(())
}

fn link_console_rom(
    state: &State<'_, AppState>,
    item_id: &str,
    console: &str,
    rom_path: &Path,
) -> Vec<ExecutableCandidate> {
    let rom_str = rom_path.to_string_lossy().to_string();
    let rom_size = fs::metadata(rom_path).map(|m| m.len()).unwrap_or(0);
    {
        let mut lib = state.library.lock().unwrap();
        if let Some(item) = lib.iter_mut().find(|i| i.id == item_id) {
            item.item_type = "retro".to_string();
            item.console_slug = Some(console.to_string());
            item.executable_path = Some(rom_str.clone());
            item.is_installer = false;
            item.status = "installed".to_string();
            let _ = save_json(&state.data_dir.join("library.json"), &*lib);
        }
    }
    vec![ExecutableCandidate {
        name: format!(
            "{} ({})",
            rom_path.file_name().and_then(|n| n.to_str()).unwrap_or("game.rom"),
            console.to_uppercase()
        ),
        path: rom_str,
        is_installer: false,
        size_bytes: rom_size,
    }]
}

struct PreparedPayload {
    item_type: String,
    console_slug: Option<String>,
    executable_path: Option<String>,
    is_installer: bool,
    status: String,
}

/// Unpacks nested archives (.rar, .7z, .zip, .nx6r, .nxs6) and PC-only .iso files
/// (never unpacking console ISOs or APKs), then classifies the real platform/console
/// and selects the best executable or ROM.
async fn prepare_and_detect_installed_item(
    install_dir: PathBuf,
    initial_item_type: String,
    initial_console_slug: Option<String>,
    delete_nested_archives: bool,
) -> Result<PreparedPayload, String> {
    tokio::task::spawn_blocking(move || -> Result<PreparedPayload, String> {
        let mut item_type = initial_item_type;
        let mut console_slug = initial_console_slug;

        // 1. Unpack nested archives (.rar/.7z/.zip/.nx6r/.nxs6) and PC-only .iso files.
        //    Console ISOs (Xbox 360, Wii, GameCube, PS2, PSP, PS1) are detected BEFORE
        //    extraction so they are preserved intact for their emulator.
        if item_type != "android" {
            let dir_for_iso = install_dir.clone();
            let is_retro = item_type == "retro";
            nexus_extractor::unpack_nested_archives(&install_dir, delete_nested_archives, move |iso_p| {
                if is_retro {
                    return false;
                }
                detector::classify_iso_console(iso_p, &dir_for_iso).is_none()
            });
        }

        // 2. Android APK check
        if item_type == "android" {
            let apk = detector::find_rom_file(&install_dir, &[".apk".to_string()])
                .map(|p| p.to_string_lossy().to_string());
            return Ok(PreparedPayload {
                item_type: "android".to_string(),
                console_slug: None,
                executable_path: apk,
                is_installer: false,
                status: "installed".to_string(),
            });
        }

        // 3. Retro explicit mode (re-verify ROM, or auto-detect console if registry didn't match)
        if item_type == "retro" {
            let reg = emulators::load_registry()?;
            let rom = console_slug
                .as_deref()
                .and_then(|c| reg.systems.get(c))
                .and_then(|sys| detector::find_rom_file(&install_dir, &sys.extensions));
            if let Some(found_rom) = rom {
                return Ok(PreparedPayload {
                    item_type: "retro".to_string(),
                    console_slug,
                    executable_path: Some(found_rom.to_string_lossy().to_string()),
                    is_installer: false,
                    status: "installed".to_string(),
                });
            }
            if let Some((detected_console, detected_rom)) = detector::detect_non_pc_rom(&install_dir) {
                return Ok(PreparedPayload {
                    item_type: "retro".to_string(),
                    console_slug: Some(detected_console.to_string()),
                    executable_path: Some(detected_rom.to_string_lossy().to_string()),
                    is_installer: false,
                    status: "installed".to_string(),
                });
            }
            // Fall through: if DB mislabeled a PC game as retro and it actually has .exe files
            let pc_cands = detector::scan_pc_executables(&install_dir);
            if let Some(best) = pc_cands.first() {
                return Ok(PreparedPayload {
                    item_type: "pc".to_string(),
                    console_slug: None,
                    executable_path: Some(best.path.clone()),
                    is_installer: best.is_installer,
                    status: "installed".to_string(),
                });
            }
            return Ok(PreparedPayload {
                item_type: "retro".to_string(),
                console_slug,
                executable_path: None,
                is_installer: false,
                status: "installed".to_string(),
            });
        }

        // 4. PC mode: scan for Windows executables first
        let candidates = detector::scan_pc_executables(&install_dir);
        if let Some(best) = candidates.first() {
            return Ok(PreparedPayload {
                item_type: "pc".to_string(),
                console_slug: None,
                executable_path: Some(best.path.clone()),
                is_installer: best.is_installer,
                status: "installed".to_string(),
            });
        }

        // 5. No PC executable found -> auto-detect console ISO/ROM (Xbox 360, Wii/GC, PS2, PSP, PS1, N64...)
        if let Some((detected_console, detected_rom)) = detector::detect_non_pc_rom(&install_dir) {
            item_type = "retro".to_string();
            console_slug = Some(detected_console.to_string());
            return Ok(PreparedPayload {
                item_type,
                console_slug,
                executable_path: Some(detected_rom.to_string_lossy().to_string()),
                is_installer: false,
                status: "installed".to_string(),
            });
        }

        // 6. Fallback Android APK mislabeled as PC
        if let Some(apk) = detector::find_rom_file(&install_dir, &[".apk".to_string()]) {
            return Ok(PreparedPayload {
                item_type: "android".to_string(),
                console_slug: None,
                executable_path: Some(apk.to_string_lossy().to_string()),
                is_installer: false,
                status: "installed".to_string(),
            });
        }

        Ok(PreparedPayload {
            item_type,
            console_slug,
            executable_path: None,
            is_installer: false,
            status: "needs_exe_selection".to_string(),
        })
    })
    .await
    .map_err(|e| format!("Prepare payload task error: {e}"))?
}

#[tauri::command]
async fn extract_isos_in_item(
    state: State<'_, AppState>,
    item_id: String,
) -> Result<Vec<ExecutableCandidate>, String> {
    let (install_path, item_type, console_slug) = {
        let lib = state.library.lock().unwrap();
        let item = lib
            .iter()
            .find(|i| i.id == item_id)
            .ok_or_else(|| "Item not found".to_string())?;
        (
            PathBuf::from(&item.install_path),
            item.item_type.clone(),
            item.console_slug.clone(),
        )
    };

    // Unpack nested archives (.rar/.7z/.zip) and PC ISOs, while auto-wiring console ISOs/ROMs
    let prepared = prepare_and_detect_installed_item(
        install_path.clone(),
        item_type,
        console_slug,
        false,
    )
    .await?;

    if prepared.item_type == "retro" {
        if let (Some(console), Some(rom_str)) = (&prepared.console_slug, &prepared.executable_path) {
            return Ok(link_console_rom(&state, &item_id, console, Path::new(rom_str)));
        }
    }

    let cands = detector::scan_pc_executables(&install_path);

    // Auto-select the best detected executable (e.g. game.exe or setup.exe) in library.json
    if let Some(best) = cands.first() {
        let mut lib = state.library.lock().unwrap();
        if let Some(item) = lib.iter_mut().find(|i| i.id == item_id) {
            item.item_type = "pc".to_string();
            item.console_slug = None;
            item.executable_path = Some(best.path.clone());
            item.is_installer = best.is_installer;
            item.status = "installed".to_string();
            let _ = save_json(&state.data_dir.join("library.json"), &*lib);
        }
    }
    Ok(cands)
}

#[tauri::command]
fn get_sandbox_capabilities() -> SandboxCapabilities {
    pc_sandbox::get_sandbox_capabilities()
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SandboxEarlyExitPayload {
    item_id: String,
    title: String,
    exit_code: u32,
    elapsed_ms: u64,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SavesInfo {
    saves_dir: String,
    file_count: u64,
    total_bytes: u64,
}

fn count_dir_stats(dir: &Path) -> (u64, u64) {
    let mut files = 0u64;
    let mut bytes = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(m) = entry.metadata() {
                files += 1;
                bytes += m.len();
            }
        }
    }
    (files, bytes)
}

#[tauri::command]
fn get_item_saves_info(state: State<'_, AppState>, item_id: String) -> Result<SavesInfo, String> {
    let saves_dir = pc_sandbox::ensure_game_saves_dir(&state.data_dir, &item_id)?;
    let (file_count, total_bytes) = count_dir_stats(&saves_dir);
    Ok(SavesInfo {
        saves_dir: saves_dir.to_string_lossy().to_string(),
        file_count,
        total_bytes,
    })
}

#[tauri::command]
fn open_item_saves_dir(state: State<'_, AppState>, item_id: String) -> Result<String, String> {
    let saves_dir = pc_sandbox::ensure_game_saves_dir(&state.data_dir, &item_id)?;
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(&saves_dir)
            .spawn()
            .map_err(|e| format!("No se pudo abrir la carpeta de guardados: {e}"))?;
    }
    Ok(saves_dir.to_string_lossy().to_string())
}

#[tauri::command]
fn import_item_saves(
    state: State<'_, AppState>,
    item_id: String,
    source_path: String,
) -> Result<SavesInfo, String> {
    let saves_dir = pc_sandbox::ensure_game_saves_dir(&state.data_dir, &item_id)?;
    let src = PathBuf::from(&source_path);
    if !src.exists() {
        return Err("El archivo seleccionado no existe.".to_string());
    }
    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "zip" || ext == "7z" || ext == "nx6r" {
        nexus_extractor::extract_archive(&src, &saves_dir)?;
    } else if src.is_file() {
        let name = src
            .file_name()
            .ok_or_else(|| "Nombre de archivo inválido".to_string())?;
        fs::copy(&src, saves_dir.join(name))
            .map_err(|e| format!("Error copiando archivo de partida: {e}"))?;
    } else {
        return Err("Selecciona un archivo de partida o un paquete .zip/.7z/.nx6r.".to_string());
    }
    let _ = pc_sandbox::ensure_game_saves_dir(&state.data_dir, &item_id);
    let (file_count, total_bytes) = count_dir_stats(&saves_dir);
    Ok(SavesInfo {
        saves_dir: saves_dir.to_string_lossy().to_string(),
        file_count,
        total_bytes,
    })
}

#[tauri::command]
fn export_item_saves(
    state: State<'_, AppState>,
    item_id: String,
    dest_zip: String,
) -> Result<String, String> {
    let saves_dir = pc_sandbox::ensure_game_saves_dir(&state.data_dir, &item_id)?;
    let out_file = File::create(&dest_zip)
        .map_err(|e| format!("No se pudo crear el archivo backup: {e}"))?;
    let mut zip_writer = zip::ZipWriter::new(out_file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let mut stack = vec![saves_dir.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.is_file() {
                if let Ok(rel) = p.strip_prefix(&saves_dir) {
                    let rel_name = rel.to_string_lossy().replace('\\', "/");
                    zip_writer
                        .start_file(rel_name, options)
                        .map_err(|e| format!("Error empaquetando partida: {e}"))?;
                    let mut f = File::open(&p)
                        .map_err(|e| format!("Error leyendo {}: {e}", p.display()))?;
                    std::io::copy(&mut f, &mut zip_writer)
                        .map_err(|e| format!("Error escribiendo zip: {e}"))?;
                }
            }
        }
    }
    zip_writer
        .finish()
        .map_err(|e| format!("Error finalizando zip: {e}"))?;
    Ok(dest_zip)
}

#[tauri::command]
async fn apply_item_firewall_elevated(
    state: State<'_, AppState>,
    item_id: String,
) -> Result<String, String> {
    let mut item = {
        let lib = state.library.lock().unwrap();
        lib.iter()
            .find(|i| i.id == item_id)
            .cloned()
            .ok_or_else(|| "Item not found in library".to_string())?
    };

    // Auto-heal on launch: if executablePath is missing, deleted, or still points to an
    // unextracted archive/PC ISO, automatically unpack nested archives & PC ISOs and
    // re-detect the real platform/console/executable before launching.
    let needs_heal = match item.executable_path.as_deref() {
        None => true,
        Some(p) => {
            let path_obj = Path::new(p);
            if !path_obj.exists() {
                true
            } else if item.item_type == "pc" {
                let low = p.to_ascii_lowercase();
                low.ends_with(".iso")
                    || low.ends_with(".rar")
                    || low.ends_with(".7z")
                    || low.ends_with(".zip")
                    || low.ends_with(".nx6r")
                    || low.ends_with(".nxs6")
            } else {
                false
            }
        }
    };
    if needs_heal {
        let install_dir = PathBuf::from(&item.install_path);
        if install_dir.exists() {
            if let Ok(prepared) = prepare_and_detect_installed_item(
                install_dir,
                item.item_type.clone(),
                item.console_slug.clone(),
                false,
            )
            .await
            {
                if prepared.executable_path.is_some() {
                    item.item_type = prepared.item_type.clone();
                    item.console_slug = prepared.console_slug.clone();
                    item.executable_path = prepared.executable_path.clone();
                    item.is_installer = prepared.is_installer;
                    item.status = prepared.status.clone();
                    let mut lib = state.library.lock().unwrap();
                    if let Some(entry) = lib.iter_mut().find(|i| i.id == item_id) {
                        entry.item_type = prepared.item_type;
                        entry.console_slug = prepared.console_slug;
                        entry.executable_path = prepared.executable_path;
                        entry.is_installer = prepared.is_installer;
                        entry.status = prepared.status;
                        let _ = save_json(&state.data_dir.join("library.json"), &*lib);
                    }
                }
            }
        }
    }
    let exe = item
        .executable_path
        .as_deref()
        .ok_or_else(|| "No executable selected for this game".to_string())?;
    let exe_path = PathBuf::from(exe);
    if !exe_path.exists() {
        return Err(format!("Executable missing at {exe}"));
    }
    let policy = item.isolation.clone();
    tokio::task::spawn_blocking(move || {
        pc_sandbox::apply_firewall_elevated(&item_id, &exe_path, &policy)
    })
    .await
    .map_err(|e| format!("Firewall task error: {e}"))??;
    Ok("Reglas reales de Windows Firewall aplicadas correctamente.".to_string())
}

#[tauri::command]
async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    item_id: String,
) -> Result<Option<pc_sandbox::SandboxLaunchResult>, String> {
    let mut item = {
        let lib = state.library.lock().unwrap();
        lib.iter()
            .find(|i| i.id == item_id)
            .cloned()
            .ok_or_else(|| "Item not found in library".to_string())?
    };

    // Auto-heal on launch: if executablePath is missing, deleted, or still points to an
    // unextracted archive/PC ISO, automatically unpack nested archives & PC ISOs and
    // re-detect the real platform/console/executable before launching.
    let needs_heal = match item.executable_path.as_deref() {
        None => true,
        Some(p) => {
            let path_obj = Path::new(p);
            if !path_obj.exists() {
                true
            } else if item.item_type == "pc" {
                let low = p.to_ascii_lowercase();
                low.ends_with(".iso")
                    || low.ends_with(".rar")
                    || low.ends_with(".7z")
                    || low.ends_with(".zip")
                    || low.ends_with(".nx6r")
                    || low.ends_with(".nxs6")
            } else {
                false
            }
        }
    };
    if needs_heal {
        let install_dir = PathBuf::from(&item.install_path);
        if install_dir.exists() {
            if let Ok(prepared) = prepare_and_detect_installed_item(
                install_dir,
                item.item_type.clone(),
                item.console_slug.clone(),
                false,
            )
            .await
            {
                if prepared.executable_path.is_some() {
                    item.item_type = prepared.item_type.clone();
                    item.console_slug = prepared.console_slug.clone();
                    item.executable_path = prepared.executable_path.clone();
                    item.is_installer = prepared.is_installer;
                    item.status = prepared.status.clone();
                    let mut lib = state.library.lock().unwrap();
                    if let Some(entry) = lib.iter_mut().find(|i| i.id == item_id) {
                        entry.item_type = prepared.item_type;
                        entry.console_slug = prepared.console_slug;
                        entry.executable_path = prepared.executable_path;
                        entry.is_installer = prepared.is_installer;
                        entry.status = prepared.status;
                        let _ = save_json(&state.data_dir.join("library.json"), &*lib);
                    }
                }
            }
        }
    }

    let is_apk_file = item
        .executable_path
        .as_deref()
        .map(|p| p.to_ascii_lowercase().ends_with(".apk"))
        .unwrap_or(false);

    if item.item_type == "android" || is_apk_file {
        let emu_dir = PathBuf::from(&state.settings.lock().unwrap().emulators_dir);
        let apk = item
            .executable_path
            .as_deref()
            .map(PathBuf::from)
            .ok_or_else(|| "No .apk file found in extracted folder".to_string())?;
        android_container::install_and_launch_apk(&state.data_dir, &emu_dir, &apk).await?;
        state
            .discord
            .set_playing(&item.title, "Android · Contenedor", item.cover_url.as_deref());
        return Ok(None);
    }

    if item.item_type == "retro" {
        let (emu_dir, input_mode) = {
            let s = state.settings.lock().unwrap();
            (PathBuf::from(&s.emulators_dir), s.emulator_input_mode)
        };
        let console = item
            .console_slug
            .as_deref()
            .ok_or_else(|| "Retro item missing consoleSlug".to_string())?;
        let mut rom_path = item
            .executable_path
            .as_deref()
            .map(PathBuf::from)
            .filter(|p| p.exists());
        if rom_path.is_none() {
            let install_dir = PathBuf::from(&item.install_path);
            let reg = emulators::load_registry()?;
            if let Some(found) = reg
                .systems
                .get(console)
                .and_then(|sys| detector::find_rom_file(&install_dir, &sys.extensions))
            {
                let mut lib = state.library.lock().unwrap();
                if let Some(entry) = lib.iter_mut().find(|i| i.id == item_id) {
                    entry.executable_path = Some(found.to_string_lossy().to_string());
                    let _ = save_json(&state.data_dir.join("library.json"), &*lib);
                }
                rom_path = Some(found);
            }
        }
        let rom_path =
            rom_path.ok_or_else(|| "ROM file not detected in install folder".to_string())?;
        emulators::launch_retro_rom(&emu_dir, console, &rom_path, input_mode).await?;
        state.discord.set_playing(
            &item.title,
            &format!("Retro · {}", console.to_uppercase()),
            item.cover_url.as_deref(),
        );
        return Ok(None);
    }

    let exe = item
        .executable_path
        .as_deref()
        .ok_or_else(|| "No executable selected for this game".to_string())?;
    let exe_path = Path::new(exe);
    if !exe_path.exists() {
        return Err(format!("Executable missing at {exe}"));
    }

    let ext = exe_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let work_dir = exe_path
        .parent()
        .unwrap_or_else(|| Path::new(&item.install_path));

    if cfg!(target_os = "windows") && (ext == "msi" || ext == "bat" || ext == "cmd") {
        return Err(
            "Los instaladores .msi/.bat/.cmd no se ejecutan directamente en el host por seguridad. Usa el backend 'Windows Sandbox (VM)' o selecciona el .exe principal."
                .to_string(),
        );
    }

    // 1. One-time cached Windows Defender scan per executable SHA-256 (0ms on subsequent runs, 0 FPS impact).
    let exe_for_scan = exe_path.to_path_buf();
    let prev_verified = item.isolation.verified_sha256.clone();
    let new_verified_hash = tokio::task::spawn_blocking(move || -> Result<Option<String>, String> {
        let rep = pc_sandbox::compute_exe_reputation(&exe_for_scan)?;
        if prev_verified.as_deref() == Some(rep.sha256.as_str()) {
            return Ok(None);
        }
        pc_sandbox::scan_with_windows_defender(&exe_for_scan)?;
        Ok(Some(rep.sha256))
    })
    .await
    .map_err(|e| format!("Security scan task error: {e}"))??;

    if let Some(sha) = new_verified_hash {
        let mut lib = state.library.lock().unwrap();
        if let Some(found) = lib.iter_mut().find(|i| i.id == item.id) {
            found.isolation.verified_sha256 = Some(sha);
            let _ = save_json(&state.data_dir.join("library.json"), &*lib);
        }
    }

    // 2. Capture lightweight autorun snapshot (~5ms) before launch; audited only AFTER exit (0% FPS overhead).
    let autorun_before = pc_sandbox::snapshot_autorun();

    let item_id_cb = item.id.clone();
    let item_title_cb = item.title.clone();
    let install_root_cb = PathBuf::from(&item.install_path);
    let was_installer = item.is_installer;
    let install_started_at = std::time::SystemTime::now();
    let app_cb = app.clone();
    let on_exit = Arc::new(move |code: u32, elapsed_ms: u64| {
        app_cb.state::<AppState>().discord.set_idle();
        if !was_installer && elapsed_ms >= 2000 {
            let secs = elapsed_ms / 1000;
            let now_unix = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let app_state = app_cb.state::<AppState>();
            let mut lib = app_state.library.lock().unwrap();
            if let Some(entry) = lib.iter_mut().find(|i| i.id == item_id_cb) {
                entry.playtime_seconds = entry.playtime_seconds.saturating_add(secs);
                entry.last_played_at = Some(now_unix);
                let _ = save_json(&app_state.data_dir.join("library.json"), &*lib);
            }
            let _ = app_cb.emit("library-updated", serde_json::json!({ "itemId": item_id_cb }));
        }
        let removed = pc_sandbox::audit_and_clean_persistence(&autorun_before);
        if !removed.is_empty() {
            let _ = app_cb.emit(
                "security-alert",
                serde_json::json!({
                    "title": item_title_cb.clone(),
                    "message": format!(
                        "Hextapp bloqueó y eliminó entradas de inicio automático creadas por {}: {}",
                        item_title_cb,
                        removed.join(", ")
                    ),
                }),
            );
        }

        // Post-install automation: if we just ran a setup wizard, locate the newly installed
        // game (in `<install_path>\installed`, `C:\Games`, or `C:\Program Files (x86)`),
        // relocate it into `<install_path>\installed` if the wizard wrote to a protected
        // folder, apply any Crack/CODEX/RUNE/HOODLUM folder, and switch the library item
        // automatically to the real game `.exe` so the user can click Play immediately.
        if was_installer {
            if let Some(best) =
                find_newly_installed_game(&install_root_cb, &item_title_cb, install_started_at)
            {
                let mut final_exe_path = best.path.clone();
                let mut crack_copied = 0usize;

                if let Some(game_dir) = Path::new(&best.path).parent() {
                    let inside_install_root = game_dir.starts_with(&install_root_cb);
                    if !inside_install_root && !is_dir_writable(game_dir) {
                        let folder_name = game_dir
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "game".to_string());
                        let local_dest = pc_sandbox::installer_output_dir(&install_root_cb)
                            .join(&folder_name);
                        let copied_game = detector::copy_dir_recursive(game_dir, &local_dest);
                        if copied_game > 0 {
                            crack_copied =
                                detector::apply_crack_folder_if_present(&install_root_cb, &local_dest);
                            if let Some(fname) = Path::new(&best.path).file_name() {
                                let candidate_local = local_dest.join(fname);
                                if candidate_local.exists() {
                                    final_exe_path =
                                        candidate_local.to_string_lossy().to_string();
                                }
                            }
                        }
                    } else {
                        crack_copied =
                            detector::apply_crack_folder_if_present(&install_root_cb, game_dir);
                    }
                }

                let app_state = app_cb.state::<AppState>();
                let mut lib = app_state.library.lock().unwrap();
                if let Some(entry) = lib.iter_mut().find(|i| i.id == item_id_cb) {
                    entry.executable_path = Some(final_exe_path.clone());
                    entry.is_installer = false;
                    entry.status = "installed".to_string();
                    entry.isolation.verified_sha256 = None;
                    let _ = save_json(&app_state.data_dir.join("library.json"), &*lib);
                }
                let _ = app_cb.emit(
                    "installer-finished",
                    serde_json::json!({
                        "itemId": item_id_cb.clone(),
                        "title": item_title_cb.clone(),
                        "executablePath": final_exe_path,
                        "crackFilesCopied": crack_copied,
                    }),
                );
                return;
            }
        }

        if code != 0 && elapsed_ms < 5000 {
            let _ = app_cb.emit(
                "sandbox-early-exit",
                SandboxEarlyExitPayload {
                    item_id: item_id_cb.clone(),
                    title: item_title_cb.clone(),
                    exit_code: code,
                    elapsed_ms,
                },
            );
        }
    });

    let ctx = pc_sandbox::SandboxLaunchContext {
        item: &item,
        exe_path,
        work_dir,
        data_dir: &state.data_dir,
        on_exit: Some(on_exit),
    };
    let result = pc_sandbox::launch_with_policy(&ctx)?;
    if was_installer {
        state.discord.set_playing(
            &format!("Instalando {}", item.title),
            "Hextapp Setup",
            item.cover_url.as_deref(),
        );
    } else {
        let state_label = if item.isolation.mode == models::GameMode::Multi {
            "PC · Online · Sandbox"
        } else {
            "PC · Sandbox"
        };
        state
            .discord
            .set_playing(&item.title, state_label, item.cover_url.as_deref());
    }
    Ok(Some(result))
}

#[tauri::command]
fn open_install_folder(state: State<'_, AppState>, item_id: String) -> Result<(), String> {
    let dir = {
        let lib = state.library.lock().unwrap();
        let item = lib
            .iter()
            .find(|i| i.id == item_id)
            .ok_or_else(|| "Juego no encontrado en la biblioteca".to_string())?;
        let candidate = item
            .executable_path
            .as_deref()
            .and_then(|p| Path::new(p).parent().map(|d| d.to_path_buf()))
            .filter(|d| d.exists())
            .unwrap_or_else(|| PathBuf::from(&item.install_path));
        candidate
    };
    if !dir.exists() {
        return Err(format!("La carpeta no existe: {}", dir.display()));
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("No se pudo abrir el Explorador: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
fn toggle_favorite_item(state: State<'_, AppState>, item_id: String) -> Result<bool, String> {
    let mut lib = state.library.lock().unwrap();
    let item = lib
        .iter_mut()
        .find(|i| i.id == item_id)
        .ok_or_else(|| "Juego no encontrado en la biblioteca".to_string())?;
    item.is_favorite = !item.is_favorite;
    let now_fav = item.is_favorite;
    save_json(&state.data_dir.join("library.json"), &*lib)?;
    Ok(now_fav)
}

#[tauri::command]
fn create_desktop_shortcut(state: State<'_, AppState>, item_id: String) -> Result<String, String> {
    let (title, target_path, work_dir) = {
        let lib = state.library.lock().unwrap();
        let item = lib
            .iter()
            .find(|i| i.id == item_id)
            .ok_or_else(|| "Juego no encontrado en la biblioteca".to_string())?;
        let exe = item
            .executable_path
            .as_deref()
            .ok_or_else(|| "Este juego no tiene un ejecutable asignado todavía.".to_string())?;
        let ep = PathBuf::from(exe);
        if !ep.exists() {
            return Err(format!("El ejecutable no existe: {exe}"));
        }
        let wd = ep
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from(&item.install_path));
        (item.title.clone(), ep, wd)
    };

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let desktop = UserDirs::new()
            .and_then(|u| u.desktop_dir().map(|d| d.to_path_buf()))
            .ok_or_else(|| "No se pudo localizar la carpeta Escritorio.".to_string())?;
        let safe_name: String = title
            .chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                _ => c,
            })
            .collect::<String>()
            .trim()
            .to_string();
        let lnk_path = desktop.join(format!("{safe_name}.lnk"));
        let esc = |s: &str| s.replace('\'', "''");
        let ps = format!(
            "$ws = New-Object -ComObject WScript.Shell; \
             $s = $ws.CreateShortcut('{}'); \
             $s.TargetPath = '{}'; \
             $s.WorkingDirectory = '{}'; \
             $s.IconLocation = '{},0'; \
             $s.Save()",
            esc(&lnk_path.to_string_lossy()),
            esc(&target_path.to_string_lossy()),
            esc(&work_dir.to_string_lossy()),
            esc(&target_path.to_string_lossy()),
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("Error creando acceso directo: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "No se pudo crear el acceso directo: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        return Ok(lnk_path.to_string_lossy().to_string());
    }

    #[cfg(not(target_os = "windows"))]
    Err("Accesos directos del Escritorio solo disponibles en Windows.".to_string())
}

#[tauri::command]
async fn verify_game_integrity(
    state: State<'_, AppState>,
    item_id: String,
    rebuild_baseline: Option<bool>,
) -> Result<integrity::IntegrityReport, String> {
    let item = {
        let lib = state.library.lock().unwrap();
        lib.iter()
            .find(|i| i.id == item_id)
            .cloned()
            .ok_or_else(|| "Juego no encontrado en la biblioteca".to_string())?
    };
    let rebuild = rebuild_baseline.unwrap_or(false);
    tokio::task::spawn_blocking(move || integrity::verify_library_item(&item, rebuild))
        .await
        .map_err(|e| format!("Error verificando integridad: {e}"))
}

#[tauri::command]
fn set_item_isolation_policy(
    state: State<'_, AppState>,
    item_id: String,
    isolation: IsolationPolicy,
) -> Result<LibraryItem, String> {
    let mut lib = state.library.lock().unwrap();
    let item = lib
        .iter_mut()
        .find(|i| i.id == item_id)
        .ok_or_else(|| "Item not found".to_string())?;
    item.isolation = isolation;
    let updated = item.clone();
    save_json(&state.data_dir.join("library.json"), &*lib)?;
    Ok(updated)
}

#[tauri::command]
async fn check_item_exe_reputation(
    state: State<'_, AppState>,
    item_id: String,
) -> Result<ExeReputationReport, String> {
    let exe = {
        let lib = state.library.lock().unwrap();
        let item = lib
            .iter()
            .find(|i| i.id == item_id)
            .ok_or_else(|| "Item not found".to_string())?;
        item.executable_path
            .clone()
            .ok_or_else(|| "No executable selected for this game".to_string())?
    };
    tokio::task::spawn_blocking(move || pc_sandbox::compute_exe_reputation(Path::new(&exe)))
        .await
        .map_err(|e| format!("Reputation task error: {e}"))?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppUpdateInfo {
    current_version: String,
    latest_version: String,
    update_available: bool,
    download_url: Option<String>,
    release_url: Option<String>,
}

fn parse_semver_tuple(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches('v');
    let mut parts = clean.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

#[tauri::command]
async fn check_app_update() -> Result<AppUpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let client = reqwest::Client::new();
    let resp = client
        .get("https://api.github.com/repos/rakkio/hextapp-launcher/releases/latest")
        .header("User-Agent", "hextapp-launcher")
        .send()
        .await;

    let Ok(r) = resp else {
        return Ok(AppUpdateInfo {
            current_version: current.clone(),
            latest_version: current,
            update_available: false,
            download_url: None,
            release_url: None,
        });
    };
    if !r.status().is_success() {
        return Ok(AppUpdateInfo {
            current_version: current.clone(),
            latest_version: current,
            update_available: false,
            download_url: None,
            release_url: None,
        });
    }

    let json: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or(&current)
        .trim_start_matches('v')
        .to_string();
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let download_url = json
        .get("assets")
        .and_then(|a| a.as_array())
        .and_then(|arr| {
            arr.iter().find_map(|asset| {
                let name = asset.get("name")?.as_str()?.to_ascii_lowercase();
                if name.ends_with(".exe") || name.ends_with(".msi") {
                    asset
                        .get("browser_download_url")
                        .and_then(|u| u.as_str())
                        .map(|s| s.to_string())
                } else {
                    None
                }
            })
        });

    let update_available = parse_semver_tuple(&tag) > parse_semver_tuple(&current);
    Ok(AppUpdateInfo {
        current_version: current,
        latest_version: tag,
        update_available,
        download_url,
        release_url,
    })
}

#[tauri::command]
async fn install_app_update(download_url: String) -> Result<(), String> {
    let client = reqwest::Client::new();
    let resp = client
        .get(&download_url)
        .header("User-Agent", "hextapp-launcher")
        .send()
        .await
        .map_err(|e| format!("Failed downloading update: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Update download HTTP {}", resp.status()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    let ext = if download_url.to_ascii_lowercase().ends_with(".msi") {
        "msi"
    } else {
        "exe"
    };
    let tmp = std::env::temp_dir().join(format!("hextapp-launcher-update.{ext}"));
    fs::write(&tmp, &bytes).map_err(|e| format!("Failed writing update installer: {e}"))?;

    if cfg!(target_os = "windows") {
        let tmp_str = tmp.to_string_lossy().to_string();
        if ext == "msi" {
            Command::new("msiexec").args(["/i", &tmp_str]).spawn().map_err(|e| e.to_string())?;
        } else {
            Command::new(&tmp).spawn().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
fn cancel_download(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    if let Some(flag) = state.cancellations.lock().unwrap().get(&task_id) {
        flag.store(true, Ordering::SeqCst);
    }
    if let Some(pflag) = state.pauses.lock().unwrap().get(&task_id) {
        pflag.store(false, Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
fn pause_download(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    if let Some(pflag) = state.pauses.lock().unwrap().get(&task_id) {
        pflag.store(true, Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
fn resume_download(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    if let Some(pflag) = state.pauses.lock().unwrap().get(&task_id) {
        pflag.store(false, Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
async fn download_and_install_item(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    slug: String,
    title: String,
    cover_url: Option<String>,
    download_url: String,
    mirror_urls: Option<Vec<String>>,
    item_type: String,
    console_slug: Option<String>,
) -> Result<LibraryItem, String> {
    if cfg!(target_os = "windows")
        && (item_type == "macos"
            || item_type == "ios"
            || slug.to_ascii_lowercase().contains("-macos")
            || slug.to_ascii_lowercase().contains("-ios"))
    {
        return Err(
            "Este título es una versión para macOS/iOS (.dmg/.ipa) y no se puede ejecutar en Windows. Busca la versión de Windows/PC en el catálogo."
                .to_string(),
        );
    }

    let task_id = Uuid::new_v4().to_string();
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let pause_flag = Arc::new(AtomicBool::new(false));
    state
        .cancellations
        .lock()
        .unwrap()
        .insert(task_id.clone(), Arc::clone(&cancel_flag));
    state
        .pauses
        .lock()
        .unwrap()
        .insert(task_id.clone(), Arc::clone(&pause_flag));

    let settings = state.settings.lock().unwrap().clone();
    let games_root = PathBuf::from(&settings.games_dir);
    let downloads_dir = games_root.join(".downloads");
    let install_dir = games_root.join(&slug);
    fs::create_dir_all(&downloads_dir).map_err(|e| e.to_string())?;

    let log_dir = app.path().app_data_dir().ok();
    let write_log = |msg: &str| {
        if let Some(ref d) = log_dir {
            let _ = fs::create_dir_all(d);
            if let Ok(mut lf) = fs::OpenOptions::new().create(true).append(true).open(d.join("launcher.log")) {
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let _ = writeln!(lf, "[{ts}] [{slug}] {msg}");
            }
        }
    };
    write_log(&format!("start install id={id} url={download_url}"));

    // Emit immediate feedback so DownloadsView updates in <50ms instead of waiting on manifest fetch
    emit_progress(
        &app,
        DownloadProgress {
            task_id: task_id.clone(),
            item_id: id.clone(),
            title: title.clone(),
            stage: "downloading".into(),
            progress: 1.0,
            downloaded_bytes: 0,
            total_bytes: 0,
            speed_mbps: None,
            can_pause: false,
            message: "Conectando y preparando descarga...".into(),
        },
    );

    // 1. Prefer chunked/parts manifest when available on api.hextapp.com
    let mut installed_via_chunks = false;
    let mut expected_archive_size: Option<u64> = None;
    match manifest_verifier::fetch_remote_manifest(
        "https://api.hextapp.com".to_string(),
        slug.clone(),
    )
    .await
    {
        Err(e) => {
            write_log(&format!("fetch_remote_manifest failed (continuing to mirror fallback): {e}"));
        }
        Ok(raw_manifest) => {
        let manifest_obj = raw_manifest.get("manifest").unwrap_or(&raw_manifest);
        let has_archive_hash = manifest_obj
            .get("archive")
            .and_then(|a| a.get("sha256"))
            .and_then(|h| h.as_str())
            .map(|h| h.trim().len() >= 32)
            .unwrap_or(false);
        if has_archive_hash {
            expected_archive_size = manifest_obj
                .get("archive")
                .and_then(|a| a.get("size"))
                .and_then(|s| s.as_u64())
                .filter(|&s| s > 0);
        }
        let has_chunks = manifest_obj
            .get("chunks")
            .and_then(|c| c.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false);
        if has_chunks {
            write_log("chunked manifest found, attempting install_from_chunked_manifest");
            emit_progress(
                &app,
                DownloadProgress {
                    task_id: task_id.clone(),
                    item_id: id.clone(),
                    title: title.clone(),
                    stage: "downloading".into(),
                    progress: 5.0,
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    speed_mbps: None,
                    can_pause: false,
                    message: "Descargando partes verificadas (chunks)...".into(),
                },
            );
            let app_cb = app.clone();
            let task_cb = task_id.clone();
            let id_cb = id.clone();
            let title_cb = title.clone();
            let progress_cb: std::sync::Arc<dyn Fn(usize, usize, u64, u64) + Send + Sync> =
                std::sync::Arc::new(move |part_idx, total_parts, done_bytes, total_bytes| {
                    let pct = if total_bytes > 0 {
                        ((done_bytes as f64 / total_bytes as f64) * 100.0).min(99.0)
                    } else if total_parts > 0 {
                        (((part_idx.saturating_sub(1)) as f64 / total_parts as f64) * 100.0).min(99.0)
                    } else {
                        5.0
                    };
                    let msg = if total_bytes > 0 {
                        format!(
                            "Descargando parte {part_idx}/{total_parts}: {pct:.1}% ({:.1} / {:.1} MB)",
                            done_bytes as f64 / (1024.0 * 1024.0),
                            total_bytes as f64 / (1024.0 * 1024.0),
                        )
                    } else {
                        format!("Descargando parte {part_idx}/{total_parts}...")
                    };
                    emit_progress(
                        &app_cb,
                        DownloadProgress {
                            task_id: task_cb.clone(),
                            item_id: id_cb.clone(),
                            title: title_cb.clone(),
                            stage: "downloading".into(),
                            progress: pct,
                            downloaded_bytes: done_bytes,
                            total_bytes,
                            speed_mbps: None,
                            can_pause: false,
                            message: msg,
                        },
                    );
                });
            match manifest_verifier::install_from_chunked_manifest_with_progress(
                "https://api.hextapp.com".to_string(),
                slug.clone(),
                install_dir.to_string_lossy().to_string(),
                Some(progress_cb),
            )
            .await
            {
                Ok(report) if report.ok || report.missing_files.is_empty() => {
                    write_log(&format!(
                        "chunked install OK (verified={} corrupted_post_minify={})",
                        report.verified_files,
                        report.corrupted_files.len()
                    ));
                    installed_via_chunks = true;
                }
                Ok(report) => {
                    write_log(&format!(
                        "chunked install incomplete: missing={} corrupted={}",
                        report.missing_files.len(),
                        report.corrupted_files.len()
                    ));
                }
                Err(err) => {
                    write_log(&format!("chunked install failed, attempting WebView/HTTP chunk fallback: {err}"));
                    if let Some(chunks_arr) = manifest_obj.get("chunks").and_then(|c| c.as_array()) {
                        let mut sorted_chunks = chunks_arr.clone();
                        sorted_chunks.sort_by_key(|c| c.get("i").and_then(|v| v.as_u64()).unwrap_or(0));
                        let unique_chunk_urls: std::collections::HashSet<&str> = sorted_chunks
                            .iter()
                            .filter_map(|c| c.get("u").and_then(|u| u.as_array()).and_then(|a| a.first()).and_then(|v| v.as_str()))
                            .collect();
                        if sorted_chunks.len() > 1 && unique_chunk_urls.len() <= 1 {
                            write_log("manifest chunks share a single URL — skipping chunk loop for single-archive fallback");
                        } else {
                        let total_parts = sorted_chunks.len();
                        let archive_name = manifest_obj
                            .get("archive")
                            .and_then(|a| a.get("name"))
                            .and_then(|n| n.as_str())
                            .unwrap_or("package.nxs6")
                            .to_string();
                        let chunk_stage_dir = downloads_dir.join(&slug);
                        let _ = fs::create_dir_all(&chunk_stage_dir);
                        let mut part_files: Vec<PathBuf> = Vec::with_capacity(total_parts);
                        let mut fallback_ok = true;

                        for (idx, ch) in sorted_chunks.iter().enumerate() {
                            if cancel_flag.load(Ordering::SeqCst) {
                                fallback_ok = false;
                                break;
                            }
                            let exp_size = ch.get("s").and_then(|v| v.as_u64()).unwrap_or(0);
                            let expected_part_path = if total_parts > 1 {
                                chunk_stage_dir.join(format!("{archive_name}.{:03}", idx + 1))
                            } else {
                                chunk_stage_dir.join(&archive_name)
                            };
                            if expected_part_path.exists()
                                && exp_size > 0
                                && fs::metadata(&expected_part_path).map(|m| m.len()).unwrap_or(0) == exp_size
                            {
                                write_log(&format!("reusing verified part {}/{}: {}", idx + 1, total_parts, expected_part_path.display()));
                                part_files.push(expected_part_path);
                                continue;
                            }
                            let urls = ch.get("u").and_then(|u| u.as_array()).cloned().unwrap_or_default();
                            let mut part_dl: Option<PathBuf> = None;
                            for u_val in urls {
                                let Some(u_str) = u_val.as_str() else { continue };
                                let low = u_str.to_ascii_lowercase();
                                let res = if low.contains("gofile.io/d/") || low.contains("mediafire.com/") {
                                    if idx > 0 {
                                        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                                    }
                                    download_via_webview(
                                        &app,
                                        &task_id,
                                        &id,
                                        &title,
                                        &slug,
                                        u_str,
                                        &downloads_dir,
                                        Arc::clone(&cancel_flag),
                                    )
                                    .await
                                } else {
                                    download_file(
                                        &app,
                                        &task_id,
                                        &id,
                                        &title,
                                        u_str,
                                        &expected_part_path,
                                        Arc::clone(&cancel_flag),
                                        Arc::clone(&pause_flag),
                                    )
                                    .await
                                    .map(|()| expected_part_path.clone())
                                };
                                match res {
                                    Ok(mut downloaded_p) => {
                                        if downloaded_p != expected_part_path && expected_part_path.extension().is_some() {
                                            if fs::rename(&downloaded_p, &expected_part_path).is_ok() {
                                                downloaded_p = expected_part_path.clone();
                                            }
                                        }
                                        part_dl = Some(downloaded_p);
                                        break;
                                    }
                                    Err(e) => {
                                        write_log(&format!("chunk {}/{} fallback mirror failed ({u_str}): {e}", idx + 1, total_parts));
                                    }
                                }
                            }
                            if let Some(p) = part_dl {
                                part_files.push(p);
                            } else {
                                fallback_ok = false;
                                break;
                            }
                        }

                        if fallback_ok && !part_files.is_empty() {
                            let first_part = part_files[0].clone();
                            let first_lower = first_part.to_string_lossy().to_ascii_lowercase();
                            let mut temp_combined: Option<PathBuf> = None;
                            let extract_target = if total_parts == 1
                                || first_lower.ends_with(".nxs6.001")
                                || first_lower.ends_with(".nxar.001")
                            {
                                first_part.clone()
                            } else {
                                let combined_path = chunk_stage_dir.join(&archive_name);
                                let parts_clone = part_files.clone();
                                let comb_clone = combined_path.clone();
                                if tokio::task::spawn_blocking(move || -> Result<(), String> {
                                    use std::io::{Read, Write};
                                    let mut out = fs::File::create(&comb_clone)
                                        .map_err(|e| format!("Create combined failed: {e}"))?;
                                    let mut buf = vec![0u8; 1024 * 1024];
                                    for pf in &parts_clone {
                                        let mut f = fs::File::open(pf)
                                            .map_err(|e| format!("Open part failed: {e}"))?;
                                        loop {
                                            let n = f.read(&mut buf).map_err(|e| format!("Read part failed: {e}"))?;
                                            if n == 0 {
                                                break;
                                            }
                                            out.write_all(&buf[..n]).map_err(|e| format!("Write combined failed: {e}"))?;
                                        }
                                    }
                                    Ok(())
                                })
                                .await
                                .map_err(|e| format!("Combine panic: {e}"))
                                .and_then(|r| r)
                                .is_ok()
                                {
                                    temp_combined = Some(combined_path.clone());
                                    combined_path
                                } else {
                                    first_part.clone()
                                }
                            };

                            let target_clone = extract_target.clone();
                            let install_clone = install_dir.clone();
                            match tokio::task::spawn_blocking(move || {
                                nexus_extractor::extract_archive(&target_clone, &install_clone)
                            })
                            .await
                            {
                                Ok(Ok(_)) => {
                                    installed_via_chunks = true;
                                    write_log(&format!("WebView/HTTP chunk fallback extracted {total_parts} parts OK"));
                                }
                                Ok(Err(e)) => {
                                    write_log(&format!("WebView/HTTP chunk fallback extract error: {e}"));
                                }
                                Err(e) => {
                                    write_log(&format!("WebView/HTTP chunk fallback join error: {e}"));
                                }
                            }
                            if let Some(ref tc) = temp_combined {
                                let _ = fs::remove_file(tc);
                            }
                            if installed_via_chunks && settings.delete_archive_after_extract {
                                for pf in &part_files {
                                    let _ = fs::remove_file(pf);
                                }
                            }
                        } else if !installed_via_chunks && total_parts > 1 {
                            let err_msg = format!(
                                "No se pudieron descargar todas las partes del juego ({}/{} partes listas). Reintenta en unos segundos.",
                                part_files.len(),
                                total_parts
                            );
                            write_log(&err_msg);
                            return Err(err_msg);
                        }
                        }
                    }
                }
            }
        }
        }
    }

    let filename = download_url
        .split('?')
        .next()
        .and_then(|s| s.rsplit('/').next())
        .filter(|s| !s.is_empty())
        .unwrap_or("package.nx6r")
        .to_string();
    let mut archive_path;

    if !installed_via_chunks {
        let mut raw_candidates: Vec<String> = Vec::new();
        let mut push_candidate = |u: &str| {
            let trimmed = u.trim();
            if !trimmed.is_empty() && !raw_candidates.iter().any(|x| x == trimmed) {
                raw_candidates.push(trimmed.to_string());
            }
        };
        push_candidate(&download_url);
        if let Some(ref extra) = mirror_urls {
            for u in extra {
                push_candidate(u);
            }
        }
        let mut direct_candidates: Vec<String> = Vec::new();
        let mut web_candidates: Vec<String> = Vec::new();
        let mut api_fallbacks: Vec<String> = Vec::new();
        for u in raw_candidates {
            let low = u.to_ascii_lowercase();
            if low.contains("api.hextapp.com/api/download/") {
                api_fallbacks.push(u);
            } else if low.contains("gofile.io/d/")
                || low.contains("mediafire.com/")
                || low.contains("buzzheavier.com/")
                || low.contains("bzzhr.co/")
            {
                web_candidates.push(u);
            } else {
                direct_candidates.push(u);
            }
        }
        let mut candidates = direct_candidates;
        candidates.extend(web_candidates);
        candidates.extend(api_fallbacks);
        if candidates.is_empty() {
            candidates.push(download_url.clone());
        }

        let mut downloaded_multipart = false;
        let mut final_err: Option<String> = None;

        let mut part_groups_opt = group_multipart_candidates(&candidates);
        if part_groups_opt.is_none() && !slug.is_empty() {
            part_groups_opt = fetch_graphql_part_groups(&slug).await;
        }
        if let Some(part_groups) = part_groups_opt {
            let total_parts = part_groups.len();
            write_log(&format!(
                "detected multi-part archive ({total_parts} parts), downloading all parts sequentially"
            ));
            let mut part_files: Vec<PathBuf> = Vec::with_capacity(total_parts);
            let mut mp_err: Option<String> = None;
            let gofile_client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new());
            let mut gofile_token: Option<String> = None;

            for (idx, (part_num, part_mirrors)) in part_groups.iter().enumerate() {
                if cancel_flag.load(Ordering::SeqCst) {
                    mp_err = Some("Descarga cancelada por el usuario.".to_string());
                    break;
                }
                let base_pct = (idx as f64 / total_parts as f64) * 100.0;
                emit_progress(
                    &app,
                    DownloadProgress {
                        task_id: task_id.clone(),
                        item_id: id.clone(),
                        title: title.clone(),
                        stage: "downloading".into(),
                        progress: base_pct,
                        downloaded_bytes: 0,
                        total_bytes: 0,
                        speed_mbps: None,
                        can_pause: true,
                        message: format!(
                            "Descargando parte {}/{total_parts} (#{part_num})...",
                            idx + 1
                        ),
                    },
                );

                let mut part_ok = false;
                let mut part_last_err = String::from("No mirrors for part");
                for active_url in part_mirrors {
                    let active_filename = active_url
                        .split('?')
                        .next()
                        .and_then(|s| s.rsplit('/').next())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&filename)
                        .to_string();
                    let mut part_path = downloads_dir.join(&active_filename);
                    let is_gofile_m = active_url.to_ascii_lowercase().contains("gofile.io/d/");
                    let is_mediafire_m = active_url.to_ascii_lowercase().contains("mediafire.com/");

                    let mut resolved_direct_m: Option<String> = None;
                    if is_gofile_m {
                        let probe_url = format!("https://api.hextapp.com/api/download/{id}?json=1");
                        if let Ok(resp) = reqwest::Client::new().get(&probe_url).send().await {
                            if resp.status().is_success() {
                                if let Ok(json) = resp.json::<serde_json::Value>().await {
                                    if let Some(u) = json
                                        .get("data")
                                        .and_then(|d| d.get("url"))
                                        .and_then(|u| u.as_str())
                                        .filter(|u| u.starts_with("https://") && !u.contains("gofile.io/d/"))
                                    {
                                        resolved_direct_m = Some(u.to_string());
                                    }
                                }
                            }
                        }
                        if resolved_direct_m.is_none() {
                            if idx > 0 && idx % 15 == 0 {
                                gofile_token = None;
                            }
                            if let Ok(direct) = manifest_verifier::resolve_gofile_direct_url(
                                &gofile_client,
                                active_url,
                                &mut gofile_token,
                            )
                            .await
                            {
                                resolved_direct_m = Some(direct);
                            }
                        }
                    }

                    let is_web_host_m = (is_gofile_m && resolved_direct_m.is_none()) || is_mediafire_m;
                    let effective_m = resolved_direct_m.unwrap_or_else(|| active_url.clone());

                    let dl_res = if is_web_host_m {
                        download_via_webview(
                            &app,
                            &task_id,
                            &id,
                            &title,
                            &slug,
                            active_url,
                            &downloads_dir,
                            Arc::clone(&cancel_flag),
                        )
                        .await
                        .map(|p| {
                            part_path = p;
                        })
                    } else {
                        match download_file(
                            &app,
                            &task_id,
                            &id,
                            &title,
                            &effective_m,
                            &part_path,
                            Arc::clone(&cancel_flag),
                            Arc::clone(&pause_flag),
                        )
                        .await
                        {
                            Ok(()) => Ok(()),
                            Err(err) if err.contains("WEB_PAGE_FALLBACK") => download_via_webview(
                                &app,
                                &task_id,
                                &id,
                                &title,
                                &slug,
                                active_url,
                                &downloads_dir,
                                Arc::clone(&cancel_flag),
                            )
                            .await
                            .map(|p| {
                                part_path = p;
                            }),
                            Err(err) => Err(err),
                        }
                    };

                    match dl_res {
                        Ok(()) => {
                            part_files.push(part_path);
                            part_ok = true;
                            break;
                        }
                        Err(e) => {
                            part_last_err = e;
                        }
                    }
                }

                if !part_ok {
                    mp_err = Some(format!(
                        "Error descargando parte {}/{total_parts}: {part_last_err}",
                        idx + 1
                    ));
                    break;
                }
            }

            if let Some(err) = mp_err {
                final_err = Some(err);
            } else if let Some(first_part) = part_files.first().cloned() {
                let first_lower = first_part.to_string_lossy().to_ascii_lowercase();
                let mut temp_combined: Option<PathBuf> = None;
                let extract_target = if first_lower.ends_with(".nxs6.001")
                    || first_lower.ends_with(".nxar.001")
                {
                    first_part.clone()
                } else if first_lower.ends_with(".001")
                    || (part_files.len() > 1 && !first_lower.contains(".part"))
                {
                    let stem_name = first_part
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("combined.7z");
                    let combined_path = downloads_dir.join(stem_name);
                    let parts_clone = part_files.clone();
                    let comb_clone = combined_path.clone();
                    tokio::task::spawn_blocking(move || -> Result<(), String> {
                        use std::io::{Read, Write};
                        let mut out = fs::File::create(&comb_clone)
                            .map_err(|e| format!("Failed to create combined archive: {e}"))?;
                        let mut buf = vec![0u8; 1024 * 1024];
                        for pf in &parts_clone {
                            let mut f = fs::File::open(pf)
                                .map_err(|e| format!("Failed to open part {}: {e}", pf.display()))?;
                            loop {
                                let n = f.read(&mut buf).map_err(|e| format!("Read part error: {e}"))?;
                                if n == 0 {
                                    break;
                                }
                                out.write_all(&buf[..n]).map_err(|e| format!("Write combined error: {e}"))?;
                            }
                        }
                        Ok(())
                    })
                    .await
                    .map_err(|e| format!("Combine task panicked: {e}"))??;
                    temp_combined = Some(combined_path.clone());
                    combined_path
                } else {
                    first_part.clone()
                };

                emit_progress(
                    &app,
                    DownloadProgress {
                        task_id: task_id.clone(),
                        item_id: id.clone(),
                        title: title.clone(),
                        stage: "extracting".into(),
                        progress: 0.0,
                        downloaded_bytes: 0,
                        total_bytes: 0,
                        speed_mbps: None,
                        can_pause: false,
                        message: format!("Extrayendo {total_parts} partes..."),
                    },
                );
                let target_clone = extract_target.clone();
                let install_clone = install_dir.clone();
                let extract_res = tokio::task::spawn_blocking(move || {
                    nexus_extractor::extract_archive(&target_clone, &install_clone)
                })
                .await
                .map_err(|e| format!("Extraction task panicked: {e}"))?;

                if let Some(ref tc) = temp_combined {
                    let _ = fs::remove_file(tc);
                }
                if settings.delete_archive_after_extract {
                    for pf in &part_files {
                        let _ = fs::remove_file(pf);
                    }
                }

                match extract_res {
                    Ok(_) => {
                        downloaded_multipart = true;
                        final_err = None;
                    }
                    Err(e) => {
                        final_err = Some(e);
                    }
                }
            }
        }

        let total_mirrors = candidates.len();

        if !downloaded_multipart && final_err.is_none() {
        for (mirror_idx, active_url) in candidates.iter().enumerate() {
            if cancel_flag.load(Ordering::SeqCst) {
                final_err = Some("Descarga cancelada por el usuario.".to_string());
                break;
            }
            write_log(&format!("mirror {}/{}: {}", mirror_idx + 1, total_mirrors, active_url));

            let active_filename = active_url
                .split('?')
                .next()
                .and_then(|s| s.rsplit('/').next())
                .filter(|s| !s.is_empty())
                .unwrap_or(&filename)
                .to_string();
            archive_path = downloads_dir.join(&active_filename);

            let is_gofile_m = active_url.to_ascii_lowercase().contains("gofile.io/d/");
            let is_mediafire_m = active_url.to_ascii_lowercase().contains("mediafire.com/");

            let mut resolved_direct_m: Option<String> = None;
            if is_gofile_m {
                let probe_url = format!("https://api.hextapp.com/api/download/{id}?json=1");
                if let Ok(resp) = reqwest::Client::new().get(&probe_url).send().await {
                    if resp.status().is_success() {
                        if let Ok(json) = resp.json::<serde_json::Value>().await {
                            if let Some(u) = json
                                .get("data")
                                .and_then(|d| d.get("url"))
                                .and_then(|u| u.as_str())
                                .filter(|u| u.starts_with("https://") && !u.contains("gofile.io/d/"))
                            {
                                resolved_direct_m = Some(u.to_string());
                            }
                        }
                    }
                }
            }

            let is_web_host_m = (is_gofile_m && resolved_direct_m.is_none()) || is_mediafire_m;
            let effective_m = if let Some(ref direct) = resolved_direct_m {
                direct.clone()
            } else {
                active_url.clone()
            };

            let dl_res = if is_web_host_m {
                download_via_webview(
                    &app,
                    &task_id,
                    &id,
                    &title,
                    &slug,
                    active_url,
                    &downloads_dir,
                    Arc::clone(&cancel_flag),
                )
                .await
                .map(|p| {
                    archive_path = p;
                })
            } else {
                match download_file(
                    &app,
                    &task_id,
                    &id,
                    &title,
                    &effective_m,
                    &archive_path,
                    Arc::clone(&cancel_flag),
                    Arc::clone(&pause_flag),
                )
                .await
                {
                    Ok(()) => Ok(()),
                    Err(err) if err.contains("WEB_PAGE_FALLBACK") => download_via_webview(
                        &app,
                        &task_id,
                        &id,
                        &title,
                        &slug,
                        active_url,
                        &downloads_dir,
                        Arc::clone(&cancel_flag),
                    )
                    .await
                    .map(|p| {
                        archive_path = p;
                    }),
                    Err(err) => Err(err),
                }
            };

            if let Err(err) = dl_res {
                write_log(&format!("mirror {} download error: {err}", mirror_idx + 1));
                if !cancel_flag.load(Ordering::SeqCst) && active_url.to_ascii_lowercase().contains("gofile.io") {
                    let report_url = format!("https://api.hextapp.com/api/download/{id}/report-broken");
                    let dead = active_url.clone();
                    tokio::spawn(async move {
                        let _ = reqwest::Client::new()
                            .post(&report_url)
                            .json(&serde_json::json!({ "url": dead }))
                            .send()
                            .await;
                    });
                }
                if !cancel_flag.load(Ordering::SeqCst) && mirror_idx + 1 < total_mirrors {
                    emit_progress(
                        &app,
                        DownloadProgress {
                            task_id: task_id.clone(),
                            item_id: id.clone(),
                            title: title.clone(),
                            stage: "downloading".into(),
                            progress: 0.0,
                            downloaded_bytes: 0,
                            total_bytes: 0,
                            speed_mbps: None,
                            can_pause: false,
                            message: format!(
                                "Mirror {}/{} falló, probando siguiente espejo...",
                                mirror_idx + 1,
                                total_mirrors
                            ),
                        },
                    );
                    final_err = Some(err);
                    continue;
                }
                final_err = Some(err);
                break;
            }

            if let Some(exp_sz) = expected_archive_size {
                let got_sz = fs::metadata(&archive_path).map(|m| m.len()).unwrap_or(0);
                // Reject truncated mirror downloads (e.g. WebView2/host cutting stream at 1900 MiB)
                if got_sz > 0 && got_sz < exp_sz.saturating_mul(95) / 100 {
                    let trunc_err = format!(
                        "Descarga truncada desde mirror {} ({got_sz} de {exp_sz} bytes esperados).",
                        mirror_idx + 1
                    );
                    write_log(&trunc_err);
                    let _ = fs::remove_file(&archive_path);
                    final_err = Some(trunc_err);
                    if !cancel_flag.load(Ordering::SeqCst) && mirror_idx + 1 < total_mirrors {
                        continue;
                    }
                    break;
                }
            }

            let expected_bytes = nexus_extractor::expected_uncompressed_bytes(&archive_path);
            let actual_name = archive_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&active_filename)
                .to_string();
            emit_progress(
                &app,
                DownloadProgress {
                    task_id: task_id.clone(),
                    item_id: id.clone(),
                    title: title.clone(),
                    stage: "extracting".into(),
                    progress: 0.0,
                    downloaded_bytes: 0,
                    total_bytes: expected_bytes,
                    speed_mbps: None,
                    can_pause: false,
                    message: format!("Extrayendo {actual_name} con NexusCompress..."),
                },
            );

            let archive_clone = archive_path.clone();
            let install_clone = install_dir.clone();
            let mut extract_handle = tauri::async_runtime::spawn_blocking(move || {
                nexus_extractor::extract_archive(&archive_clone, &install_clone)
            });

            let mut ticker = tokio::time::interval(std::time::Duration::from_millis(250));
            let extract_res = loop {
                tokio::select! {
                    res = &mut extract_handle => {
                        break res.map_err(|e| format!("Extraction task panicked: {e}"))?;
                    }
                    _ = ticker.tick() => {
                        let current_bytes = nexus_extractor::dir_size_bytes(&install_dir);
                        let pct = if expected_bytes > 0 {
                            ((current_bytes as f64 / expected_bytes as f64) * 100.0).min(99.0)
                        } else {
                            0.0
                        };
                        let mb_done = current_bytes as f64 / (1024.0 * 1024.0);
                        let mb_total = expected_bytes as f64 / (1024.0 * 1024.0);
                        let msg = if expected_bytes > 0 {
                            format!("Extrayendo {actual_name}: {pct:.1}% ({mb_done:.1} / {mb_total:.1} MB)")
                        } else {
                            format!("Extrayendo {actual_name}: {mb_done:.1} MB")
                        };
                        emit_progress(
                            &app,
                            DownloadProgress {
                                task_id: task_id.clone(),
                                item_id: id.clone(),
                                title: title.clone(),
                                stage: "extracting".into(),
                                progress: pct,
                                downloaded_bytes: current_bytes,
                                total_bytes: expected_bytes,
                                speed_mbps: None,
                                can_pause: false,
                                message: msg,
                            },
                        );
                    }
                }
            };

            if let Err(err) = extract_res {
                let actual_size = fs::metadata(&archive_path).map(|m| m.len()).unwrap_or(0);
                write_log(&format!("mirror {} extract_archive error (archive_bytes={actual_size}): {err}", mirror_idx + 1));
                let is_eof = err.to_ascii_lowercase().contains("premature eof")
                    || err.to_ascii_lowercase().contains("unexpected eof");
                if is_eof {
                    let _ = fs::remove_file(&archive_path);
                }
                let msg = if is_eof {
                    format!("{err} — El archivo descargado está incompleto o truncado; reintenta la descarga.")
                } else {
                    err
                };
                if !cancel_flag.load(Ordering::SeqCst) && mirror_idx + 1 < total_mirrors {
                    emit_progress(
                        &app,
                        DownloadProgress {
                            task_id: task_id.clone(),
                            item_id: id.clone(),
                            title: title.clone(),
                            stage: "downloading".into(),
                            progress: 0.0,
                            downloaded_bytes: 0,
                            total_bytes: 0,
                            speed_mbps: None,
                            can_pause: false,
                            message: format!(
                                "Archivo dañado en mirror {}/{}, probando siguiente espejo...",
                                mirror_idx + 1,
                                total_mirrors
                            ),
                        },
                    );
                    final_err = Some(msg);
                    continue;
                }
                final_err = Some(msg);
                break;
            }

            if settings.delete_archive_after_extract {
                let _ = fs::remove_file(&archive_path);
            }
            final_err = None;
            break;
        }
        } // end if !downloaded_multipart && final_err.is_none()

        if let Some(err) = final_err {
            state.cancellations.lock().unwrap().remove(&task_id);
            state.pauses.lock().unwrap().remove(&task_id);
            let stage = if cancel_flag.load(Ordering::SeqCst) {
                "cancelled"
            } else {
                "error"
            };
            emit_progress(
                &app,
                DownloadProgress {
                    task_id: task_id.clone(),
                    item_id: id.clone(),
                    title: title.clone(),
                    stage: stage.into(),
                    progress: 0.0,
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    speed_mbps: None,
                    can_pause: false,
                    message: err.clone(),
                },
            );
            return Err(err);
        }
    } // end if !installed_via_chunks

    let prepared = prepare_and_detect_installed_item(
        install_dir.clone(),
        item_type,
        console_slug,
        settings.delete_archive_after_extract,
    )
    .await?;
    let item_type = prepared.item_type;
    let console_slug = prepared.console_slug;
    let exe_path = prepared.executable_path;
    let is_installer = prepared.is_installer;
    let status = prepared.status;

    let item = LibraryItem {
        id: id.clone(),
        slug,
        title: title.clone(),
        cover_url,
        item_type,
        console_slug,
        install_path: install_dir.to_string_lossy().to_string(),
        executable_path: exe_path,
        is_installer,
        status,
        installed_at: format!("{:?}", std::time::SystemTime::now()),
        isolation: IsolationPolicy::default(),
        compat: CompatSettings::default(),
        playtime_seconds: 0,
        last_played_at: None,
        is_favorite: false,
    };

    {
        let mut lib = state.library.lock().unwrap();
        lib.retain(|x| x.id != item.id);
        lib.insert(0, item.clone());
        save_json(&state.data_dir.join("library.json"), &*lib)?;
    }

    if item.item_type == "android" {
        if let Some(apk) = item.executable_path.clone() {
            let d_dir = state.data_dir.clone();
            let e_dir = PathBuf::from(&state.settings.lock().unwrap().emulators_dir);
            std::thread::spawn(move || {
                android_container::prepare_apk_after_download(
                    &d_dir,
                    &e_dir,
                    std::path::Path::new(&apk),
                );
            });
        }
    }

    state.cancellations.lock().unwrap().remove(&task_id);
    state.pauses.lock().unwrap().remove(&task_id);
    emit_progress(
        &app,
        DownloadProgress {
            task_id,
            item_id: id,
            title,
            stage: "done".into(),
            progress: 100.0,
            downloaded_bytes: 0,
            total_bytes: 0,
            speed_mbps: None,
            can_pause: false,
            message: "¡Listo para jugar!".into(),
        },
    );

    Ok(item)
}

#[tauri::command]
async fn install_emulator(
    app: AppHandle,
    state: State<'_, AppState>,
    emulator_id: String,
) -> Result<(), String> {
    let reg = emulators::load_registry()?;
    let emu = reg
        .emulators
        .get(&emulator_id)
        .ok_or_else(|| format!("Unknown emulator: {emulator_id}"))?;
    let target = emu
        .desktop
        .get(emulators::current_os_key())
        .ok_or_else(|| format!("{} has no package for this OS", emu.name))?;

    let emu_root = PathBuf::from(&state.settings.lock().unwrap().emulators_dir);
    let dest_dir = emulators::emulator_install_dir(&emu_root, &emulator_id);
    let tmp_dir = emu_root.join(".downloads");
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;

    let archive_path = tmp_dir.join(format!("{emulator_id}.{}", target.archive_type));
    let task_id = Uuid::new_v4().to_string();

    let dummy_cancel = Arc::new(AtomicBool::new(false));
    let dummy_pause = Arc::new(AtomicBool::new(false));
    download_file(
        &app,
        &task_id,
        &emulator_id,
        &emu.name,
        &target.download_url,
        &archive_path,
        dummy_cancel,
        dummy_pause,
    )
    .await?;

    emit_progress(
        &app,
        DownloadProgress {
            task_id: task_id.clone(),
            item_id: emulator_id.clone(),
            title: emu.name.clone(),
            stage: "extracting".into(),
            progress: 100.0,
            downloaded_bytes: 0,
            total_bytes: 0,
            speed_mbps: None,
            can_pause: false,
            message: format!("Instalando {}...", emu.name),
        },
    );

    let archive_clone = archive_path.clone();
    let dest_clone = dest_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        nexus_extractor::extract_archive(&archive_clone, &dest_clone)
    })
    .await
    .map_err(|e| format!("Emulator extraction panicked: {e}"))??;

    let _ = fs::remove_file(&archive_path);

    emit_progress(
        &app,
        DownloadProgress {
            task_id,
            item_id: emulator_id,
            title: emu.name.clone(),
            stage: "done".into(),
            progress: 100.0,
            downloaded_bytes: 0,
            total_bytes: 0,
            speed_mbps: None,
            can_pause: false,
            message: format!("{} instalado correctamente.", emu.name),
        },
    );

    Ok(())
}

#[tauri::command]
fn import_bios_file(state: State<'_, AppState>, source_path: String) -> Result<String, String> {
    let src = Path::new(&source_path);
    let name = src
        .file_name()
        .ok_or_else(|| "Invalid BIOS file path".to_string())?;
    let emu_root = PathBuf::from(&state.settings.lock().unwrap().emulators_dir);
    let bios_root = emulators::bios_dir(&emu_root);
    fs::create_dir_all(&bios_root).map_err(|e| e.to_string())?;
    let dest = bios_root.join(name);
    fs::copy(src, &dest).map_err(|e| format!("Failed to copy BIOS: {e}"))?;
    Ok(dest.to_string_lossy().to_string())
}

#[tauri::command]
fn remove_library_item(
    state: State<'_, AppState>,
    item_id: String,
    delete_files: bool,
) -> Result<(), String> {
    let mut lib = state.library.lock().unwrap();
    if let Some(pos) = lib.iter().position(|i| i.id == item_id) {
        let removed = lib.remove(pos);
        if delete_files {
            let _ = fs::remove_dir_all(&removed.install_path);
        }
        save_json(&state.data_dir.join("library.json"), &*lib)?;
    }
    Ok(())
}

async fn download_via_webview(
    app: &AppHandle,
    task_id: &str,
    item_id: &str,
    title: &str,
    slug: &str,
    url: &str,
    downloads_dir: &Path,
    cancel_flag: Arc<AtomicBool>,
) -> Result<PathBuf, String> {
    use tauri::webview::DownloadEvent;
    use tauri::{WebviewUrl, WebviewWindowBuilder, WindowEvent};

    let parsed = url
        .parse::<reqwest::Url>()
        .map_err(|e| format!("Invalid external URL: {e}"))?;

    emit_progress(
        app,
        DownloadProgress {
            task_id: task_id.to_string(),
            item_id: item_id.to_string(),
            title: title.to_string(),
            stage: "downloading".into(),
            progress: 0.0,
            downloaded_bytes: 0,
            total_bytes: 0,
            speed_mbps: None,
            can_pause: false,
            message: "Abriendo ventana de descarga — haz clic en Download (se ocultará sola al empezar)...".into(),
        },
    );

    let (tx, mut rx) = tokio::sync::oneshot::channel::<Result<PathBuf, String>>();
    let tx_dl = Arc::new(Mutex::new(Some(tx)));
    let tx_close = Arc::clone(&tx_dl);
    let requested_path: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));
    let requested_path_fin = Arc::clone(&requested_path);
    let requested_path_poll = Arc::clone(&requested_path);
    let requested_path_close = Arc::clone(&requested_path);
    let dl_started = Arc::new(AtomicBool::new(false));
    let dl_started_poll = Arc::clone(&dl_started);
    let dl_started_close = Arc::clone(&dl_started);
    let cancel_flag_close = Arc::clone(&cancel_flag);

    let dest_dir = downloads_dir.join(slug);
    let _ = fs::create_dir_all(&dest_dir);
    let dest_dir_poll = dest_dir.clone();
    let dest_dir_close = dest_dir.clone();
    let app_clone = app.clone();
    let task_clone = task_id.to_string();
    let item_clone = item_id.to_string();
    let title_clone = title.to_string();
    let win_label = format!("ext-dl-{}", Uuid::new_v4().simple());

    let auto_click_js = r#"
        (function() {
            if (!location.hostname.includes('gofile.io')) return;
            var clicked = false;
            var tries = 0;
            var timer = setInterval(function() {
                if (clicked || ++tries > 60) { clearInterval(timer); return; }
                var btns = document.querySelectorAll('#filesContentTable button, button.item_open, button[data-action="download"], a.item_open, button');
                for (var i = 0; i < btns.length; i++) {
                    var b = btns[i];
                    var txt = (b.innerText || b.title || b.getAttribute('aria-label') || '').toLowerCase();
                    if (txt.includes('download') && !txt.includes('all') && b.offsetParent !== null) {
                        clicked = true;
                        clearInterval(timer);
                        b.click();
                        return;
                    }
                }
            }, 600);
        })();
    "#;

    let window = WebviewWindowBuilder::new(app, &win_label, WebviewUrl::External(parsed))
        .title(&format!("Hextapp — Descargar {title}"))
        .inner_size(1040.0, 720.0)
        .center()
        .initialization_script(auto_click_js)
        .on_download(move |webview, event| match event {
            DownloadEvent::Requested { url: _, destination } => {
                let file_name = destination
                    .file_name()
                    .map(|n| n.to_os_string())
                    .unwrap_or_else(|| "download.nx6r".into());
                let final_dest = dest_dir.join(file_name);
                *destination = final_dest.clone();
                *requested_path.lock().unwrap() = Some(final_dest);
                dl_started.store(true, Ordering::SeqCst);
                // Auto-hide the external mirror popup as soon as the download starts so the
                // user never accidentally kills it by closing the popup window.
                let _ = webview.window().hide();
                emit_progress(
                    &app_clone,
                    DownloadProgress {
                        task_id: task_clone.clone(),
                        item_id: item_clone.clone(),
                        title: title_clone.clone(),
                        stage: "downloading".into(),
                        progress: 0.0,
                        downloaded_bytes: 0,
                        total_bytes: 0,
                        speed_mbps: None,
                        can_pause: false,
                        message: "Descarga iniciada en segundo plano...".into(),
                    },
                );
                true
            }
            DownloadEvent::Finished {
                url: _,
                path,
                success,
            } => {
                let resolved_path = path.or_else(|| requested_path_fin.lock().unwrap().clone());
                if let Some(sender) = tx_dl.lock().unwrap().take() {
                    if success {
                        if let Some(p) = resolved_path {
                            let _ = sender.send(Ok(p));
                        } else {
                            let _ = sender.send(Err("External download path missing".into()));
                        }
                    } else {
                        let _ = sender.send(Err("La descarga externa falló o fue cancelada.".into()));
                    }
                }
                let _ = webview.window().destroy();
                true
            }
            _ => true,
        })
        .build()
        .map_err(|e| format!("Failed to open download window: {e}"))?;

    let win_for_close = window.clone();
    let win_hide_on_close = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            // If a download already started, hide the popup instead of destroying it so
            // WebView2 keeps downloading cleanly in the background!
            if dl_started_close.load(Ordering::SeqCst) && !cancel_flag_close.load(Ordering::SeqCst)
            {
                api.prevent_close();
                let _ = win_hide_on_close.hide();
            }
        }
        WindowEvent::Destroyed => {
            if let Some(sender) = tx_close.lock().unwrap().take() {
                let has_temp = fs::read_dir(&dest_dir_close)
                    .ok()
                    .map(|rd| {
                        rd.flatten().any(|e| {
                            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                            n.ends_with(".crdownload") || n.ends_with(".tmp") || n.ends_with(".part")
                        })
                    })
                    .unwrap_or(false);
                let completed = if !has_temp {
                    requested_path_close.lock().unwrap().clone().filter(|p| {
                        p.exists() && fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false)
                    })
                } else {
                    None
                };
                if let Some(p) = completed {
                    let _ = sender.send(Ok(p));
                } else {
                    let _ = sender.send(Err("Ventana de descarga cerrada antes de iniciar.".into()));
                }
            }
        }
        _ => {}
    });

    let mut ticker = tokio::time::interval(std::time::Duration::from_millis(300));
    let mut dl_clock: Option<std::time::Instant> = None;

    loop {
        tokio::select! {
            res = &mut rx => {
                return res.map_err(|_| "Download channel closed unexpectedly".to_string())?;
            }
            _ = ticker.tick() => {
                if cancel_flag.load(Ordering::SeqCst) {
                    let _ = win_for_close.destroy();
                    return Err("Descarga cancelada por el usuario.".to_string());
                }
                let bytes = nexus_extractor::dir_size_bytes(&dest_dir_poll);
                if bytes > 0 {
                    let started_at = *dl_clock.get_or_insert_with(std::time::Instant::now);
                    let elapsed = started_at.elapsed().as_secs_f64().max(0.2);
                    let mb = bytes as f64 / (1024.0 * 1024.0);
                    let speed_mb = mb / elapsed;
                    emit_progress(
                        app,
                        DownloadProgress {
                            task_id: task_id.to_string(),
                            item_id: item_id.to_string(),
                            title: title.to_string(),
                            stage: "downloading".into(),
                            progress: 0.0,
                            downloaded_bytes: bytes,
                            total_bytes: 0,
                            speed_mbps: Some(speed_mb),
                            can_pause: false,
                            message: format!("Descargando desde mirror: {mb:.1} MB • {speed_mb:.1} MB/s"),
                        },
                    );
                }
                let _ = (&dl_started_poll, &requested_path_poll);
            }
        }
    }
}

async fn download_file(
    app: &AppHandle,
    task_id: &str,
    item_id: &str,
    title: &str,
    url: &str,
    dest: &Path,
    cancel_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
) -> Result<(), String> {
    let client = reqwest::Client::new();
    let mut resp_opt = None;
    for attempt in 0..4u32 {
        if attempt > 0 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as u64)
                .unwrap_or(137);
            let wait_ms = (2000u64 << (attempt - 1)) + (nanos % 900);
            tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
        }
        let r = client
            .get(url)
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .send()
            .await
            .map_err(|e| format!("Download request failed: {e}"))?;
        let code = r.status().as_u16();
        if (code == 429 || code == 503 || code == 502) && attempt < 3 {
            let retry_after = r
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            if retry_after > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(retry_after.min(25))).await;
            }
            continue;
        }
        resp_opt = Some(r);
        break;
    }
    let resp = resp_opt.ok_or_else(|| format!("HTTP 429 rate limited downloading {url}"))?;

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let has_cf = resp.headers().get("cf-mitigated").is_some();
        if code == 403 && (has_cf || url.to_ascii_lowercase().contains("buzzheavier.com")) {
            return Err("WEB_PAGE_FALLBACK: cloudflare 403".to_string());
        }
        return Err(format!("HTTP error {} downloading {url}", resp.status()));
    }

    if let Some(ct) = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()) {
        let lower = ct.to_ascii_lowercase();
        if lower.contains("text/html") || lower.contains("application/json") || lower.contains("application/xml") {
            return Err(format!("WEB_PAGE_FALLBACK: {ct}"));
        }
    }

    let total = resp.content_length().unwrap_or(0);
    let mut file = File::create(dest).map_err(|e| format!("Create file failed: {e}"))?;
    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;
    let mut last_emit = 0u64;
    let started = std::time::Instant::now();

    emit_progress(
        app,
        DownloadProgress {
            task_id: task_id.to_string(),
            item_id: item_id.to_string(),
            title: title.to_string(),
            stage: "downloading".into(),
            progress: 0.0,
            downloaded_bytes: 0,
            total_bytes: total,
            speed_mbps: Some(0.0),
            can_pause: true,
            message: "Conectando al servidor...".into(),
        },
    );

    while let Some(chunk) = stream.next().await {
        if cancel_flag.load(Ordering::SeqCst) {
            drop(file);
            let _ = fs::remove_file(dest);
            return Err("Descarga cancelada por el usuario.".to_string());
        }
        if pause_flag.load(Ordering::SeqCst) {
            let pct = if total > 0 {
                (downloaded as f64 / total as f64) * 100.0
            } else {
                0.0
            };
            let mb_done = downloaded as f64 / (1024.0 * 1024.0);
            let mb_total = total as f64 / (1024.0 * 1024.0);
            let msg = if total > 0 {
                format!("En pausa: {pct:.1}% ({mb_done:.1} / {mb_total:.1} MB)")
            } else {
                format!("En pausa: {mb_done:.1} MB")
            };
            emit_progress(
                app,
                DownloadProgress {
                    task_id: task_id.to_string(),
                    item_id: item_id.to_string(),
                    title: title.to_string(),
                    stage: "paused".into(),
                    progress: pct,
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    speed_mbps: Some(0.0),
                    can_pause: true,
                    message: msg,
                },
            );
            while pause_flag.load(Ordering::SeqCst) {
                if cancel_flag.load(Ordering::SeqCst) {
                    drop(file);
                    let _ = fs::remove_file(dest);
                    return Err("Descarga cancelada por el usuario.".to_string());
                }
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        }

        let bytes = chunk.map_err(|e| format!("Stream read error: {e}"))?;
        file.write_all(&bytes)
            .map_err(|e| format!("Write error: {e}"))?;
        downloaded += bytes.len() as u64;

        if downloaded - last_emit >= 256 * 1024 || (total > 0 && downloaded == total) {
            last_emit = downloaded;
            let pct = if total > 0 {
                (downloaded as f64 / total as f64) * 100.0
            } else {
                0.0
            };
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            let mb_done = downloaded as f64 / (1024.0 * 1024.0);
            let mb_total = total as f64 / (1024.0 * 1024.0);
            let speed_mb = mb_done / elapsed;
            let msg = if total > 0 {
                format!("Descargando: {pct:.1}% ({mb_done:.1} / {mb_total:.1} MB • {speed_mb:.1} MB/s)")
            } else {
                format!("Descargando: {mb_done:.1} MB • {speed_mb:.1} MB/s")
            };
            emit_progress(
                app,
                DownloadProgress {
                    task_id: task_id.to_string(),
                    item_id: item_id.to_string(),
                    title: title.to_string(),
                    stage: "downloading".into(),
                    progress: pct,
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    speed_mbps: Some(speed_mb),
                    can_pause: true,
                    message: msg,
                },
            );
        }
    }
    file.flush().map_err(|e| format!("Flush error: {e}"))?;
    if total > 0 && downloaded < total {
        let _ = fs::remove_file(dest);
        return Err(format!(
            "Descarga incompleta ({downloaded} de {total} bytes). El servidor cerró la conexión antes de terminar; reintenta la descarga."
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RedistItem {
    name: String,
    path: String,
    kind: String,
}

fn classify_redist_exe(file_name_lower: &str, in_redist_dir: bool) -> Option<&'static str> {
    if file_name_lower.contains("vc_redist") || file_name_lower.contains("vcredist") {
        Some("Visual C++")
    } else if file_name_lower == "dxsetup.exe"
        || file_name_lower == "dxwebsetup.exe"
        || (in_redist_dir && file_name_lower.contains("directx"))
    {
        Some("DirectX")
    } else if file_name_lower == "oalinst.exe" {
        Some("OpenAL")
    } else if file_name_lower.starts_with("dotnetfx")
        || file_name_lower.starts_with("ndp4")
        || file_name_lower.contains("windowsdesktop-runtime")
    {
        Some(".NET")
    } else if in_redist_dir && (file_name_lower.contains("xnafx") || file_name_lower.contains("physx")) {
        Some("Runtime")
    } else {
        None
    }
}

fn walk_redist_dir(dir: &Path, depth: usize, in_redist_dir: bool, out: &mut Vec<RedistItem>) {
    if depth > 5 || out.len() >= 20 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if path.is_dir() {
            let next_in_redist = in_redist_dir
                || lower.contains("redist")
                || lower == "directx"
                || lower == "support"
                || lower == "prerequisites"
                || lower == "installers";
            walk_redist_dir(&path, depth + 1, next_in_redist, out);
        } else if lower.ends_with(".exe") {
            if let Some(kind) = classify_redist_exe(&lower, in_redist_dir) {
                out.push(RedistItem {
                    name,
                    path: path.to_string_lossy().to_string(),
                    kind: kind.to_string(),
                });
            }
        }
    }
}

#[tauri::command]
fn find_game_redistributables(
    state: State<'_, AppState>,
    item_id: String,
) -> Result<Vec<RedistItem>, String> {
    let install_path = {
        let lib = state.library.lock().unwrap();
        lib.iter()
            .find(|i| i.id == item_id)
            .map(|i| i.install_path.clone())
            .ok_or_else(|| "Juego no encontrado en la biblioteca.".to_string())?
    };
    let root = PathBuf::from(&install_path);
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    walk_redist_dir(&root, 0, false, &mut found);
    found.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.cmp(&b.name)));
    Ok(found)
}

#[tauri::command]
fn install_game_redistributables(
    state: State<'_, AppState>,
    item_id: String,
) -> Result<String, String> {
    let items = find_game_redistributables(state, item_id)?;
    if items.is_empty() {
        return Err("No se encontraron instaladores de VC++/DirectX (_CommonRedist) en la carpeta del juego.".to_string());
    }
    let summary_kinds: Vec<String> = {
        let mut kinds: Vec<String> = items.iter().map(|i| i.kind.clone()).collect();
        kinds.sort();
        kinds.dedup();
        kinds
    };
    let count = items.len();
    std::thread::spawn(move || {
        for item in items {
            let lower = item.name.to_ascii_lowercase();
            let args = if lower.contains("vc_redist") {
                "/install /passive /norestart"
            } else if lower.contains("vcredist") {
                "/passive /norestart"
            } else if lower.contains("dxsetup") {
                "/silent"
            } else if lower == "oalinst.exe" {
                "/s"
            } else if lower.starts_with("dotnetfx") || lower.starts_with("ndp4") {
                "/q /norestart"
            } else {
                ""
            };
            #[cfg(target_os = "windows")]
            {
                let escaped_path = item.path.replace('\'', "''");
                let ps_cmd = if args.is_empty() {
                    format!("Start-Process -FilePath '{escaped_path}' -Verb RunAs -Wait")
                } else {
                    format!(
                        "Start-Process -FilePath '{escaped_path}' -ArgumentList '{args}' -Verb RunAs -Wait"
                    )
                };
                let _ = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
                    .status();
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = (args, item);
            }
        }
    });
    Ok(format!(
        "Instalando {count} redistribuible(s) ({})...",
        summary_kinds.join(", ")
    ))
}

struct PendingDeepLink(Mutex<Option<String>>);

#[tauri::command]
fn take_pending_deep_link(state: tauri::State<PendingDeepLink>) -> Option<String> {
    state.0.lock().ok().and_then(|mut guard| guard.take())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
            let urls: Vec<String> = argv
                .into_iter()
                .filter(|a| a.to_ascii_lowercase().starts_with("hextapp://"))
                .collect();
            if !urls.is_empty() {
                let _ = app.emit("deep-link://new-url", urls);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_deep_link::init())
        .setup(|app| {
            #[cfg(desktop)]
            {
                use tauri_plugin_deep_link::DeepLinkExt;
                let _ = app.deep_link().register_all();
            }
            let initial_deep_link = std::env::args()
                .find(|a| a.to_ascii_lowercase().starts_with("hextapp://"));
            app.manage(PendingDeepLink(Mutex::new(initial_deep_link)));
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from("./data"));
            let settings: LauncherSettings =
                load_json(&data_dir.join("settings.json")).unwrap_or_else(default_settings);
            let mut library: Vec<LibraryItem> =
                load_json(&data_dir.join("library.json")).unwrap_or_default();
            let mut library_migrated = false;
            for item in &mut library {
                let is_apk = item
                    .executable_path
                    .as_deref()
                    .map(|p| p.to_ascii_lowercase().ends_with(".apk"))
                    .unwrap_or(false);
                if is_apk && item.item_type != "android" {
                    item.item_type = "android".to_string();
                    item.is_installer = false;
                    item.status = "installed".to_string();
                    library_migrated = true;
                }
            }
            if library_migrated {
                let _ = save_json(&data_dir.join("library.json"), &library);
            }
            // Harden all PC installation folders to Medium/RX on startup so no leftover
            // Low-Integrity ACE from a crashed session leaves one game writable by another.
            let pc_paths: Vec<(PathBuf, Option<PathBuf>)> = library
                .iter()
                .filter(|i| i.item_type == "pc" && !i.install_path.is_empty())
                .map(|i| {
                    let exe_dir = i
                        .executable_path
                        .as_deref()
                        .and_then(|p| Path::new(p).parent().map(|d| d.to_path_buf()));
                    (PathBuf::from(&i.install_path), exe_dir)
                })
                .collect();
            if !pc_paths.is_empty() {
                std::thread::spawn(move || {
                    for (inst, exe_d) in pc_paths {
                        pc_sandbox::harden_install_dir(&inst, exe_d.as_deref());
                    }
                });
            }
            let session: Option<AuthSession> = load_json(&data_dir.join("auth_session.json"));

            let pc_ids: Vec<String> = library
                .iter()
                .filter(|i| i.item_type == "pc")
                .map(|i| i.id.clone())
                .collect();

            std::thread::spawn(move || {
                pc_sandbox::cleanup_orphan_firewall_rules(&pc_ids);
            });

            let discord = discord_rpc::DiscordRpcHandle::start("1578878248031625416");
            app.manage(AppState {
                data_dir,
                library: Mutex::new(library),
                settings: Mutex::new(settings),
                cancellations: Mutex::new(HashMap::new()),
                pauses: Mutex::new(HashMap::new()),
                auth_token: Mutex::new(session.map(|s| s.token)),
                discord,
            });

            heal_library_in_background(app.handle().clone());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            take_pending_deep_link,
            graphql_query,
            auth_login,
            auth_register,
            auth_me,
            auth_logout,
            check_app_update,
            install_app_update,
            get_settings,
            save_settings,
            set_emulator_input_mode,
            get_library,
            get_emulators,
            get_android_container_status,
            start_android_container,
            stop_android_container,
            get_android_avd_config,
            save_android_avd_config,
            create_android_instance,
            embed_android_window,
            set_android_window_visible,
            send_android_key,
            get_registry_json,
            scan_executables,
            set_item_executable,
            set_item_launch_mode,
            extract_isos_in_item,
            get_sandbox_capabilities,
            set_item_isolation_policy,
            check_item_exe_reputation,
            get_item_saves_info,
            open_item_saves_dir,
            import_item_saves,
            export_item_saves,
            apply_item_firewall_elevated,
            launch_game,
            verify_game_integrity,
            open_install_folder,
            find_game_redistributables,
            install_game_redistributables,
            toggle_favorite_item,
            create_desktop_shortcut,
            download_and_install_item,
            cancel_download,
            pause_download,
            resume_download,
            install_emulator,
            import_bios_file,
            remove_library_item,
            manifest_verifier::verify_chunk_sha256,
            manifest_verifier::verify_install_manifest,
            manifest_verifier::fetch_remote_manifest,
            manifest_verifier::fetch_remote_security_badge,
            manifest_verifier::report_dead_http_mirror,
            manifest_verifier::install_from_chunked_manifest,
            manifest_verifier::repair_install_from_manifest,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Hextapp Launcher");
}

async fn fetch_graphql_part_groups(slug: &str) -> Option<Vec<(usize, Vec<String>)>> {
    let query = r#"
        query ItemParts($slug: String!) {
          item(slug: $slug) {
            versions {
              isActive
              downloadLinks {
                parts {
                  partNumber
                  url
                  isActive
                  mirrors { url isActive }
                }
              }
            }
          }
        }
    "#;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .ok()?;
    let resp = client
        .post("https://api.hextapp.com/graphql")
        .json(&serde_json::json!({ "query": query, "variables": { "slug": slug } }))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: serde_json::Value = resp.json().await.ok()?;
    let versions = body.get("data")?.get("item")?.get("versions")?.as_array()?;
    let active_ver = versions
        .iter()
        .find(|v| v.get("isActive").and_then(|b| b.as_bool()) == Some(true))
        .or_else(|| versions.first())?;
    let parts = active_ver
        .get("downloadLinks")?
        .get("parts")?
        .as_array()?;
    let mut groups: Vec<(usize, Vec<String>)> = Vec::new();
    for (idx, p) in parts.iter().enumerate() {
        if p.get("isActive").and_then(|b| b.as_bool()) == Some(false) {
            continue;
        }
        let part_num = p
            .get("partNumber")
            .and_then(|n| n.as_u64())
            .map(|n| n as usize)
            .unwrap_or(idx + 1);
        let mut urls: Vec<String> = Vec::new();
        if let Some(u) = p.get("url").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
            urls.push(u.to_string());
        }
        if let Some(mirrors) = p.get("mirrors").and_then(|m| m.as_array()) {
            for m in mirrors {
                if m.get("isActive").and_then(|b| b.as_bool()) == Some(false) {
                    continue;
                }
                if let Some(u) = m.get("url").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                    if !urls.iter().any(|x| x == u) {
                        urls.push(u.to_string());
                    }
                }
            }
        }
        if !urls.is_empty() {
            groups.push((part_num, urls));
        }
    }
    if groups.len() <= 1 {
        return None;
    }
    groups.sort_by_key(|(n, _)| *n);
    Some(groups)
}

fn extract_part_number(url: &str) -> Option<usize> {
    let fname = url
        .split('?')
        .next()
        .and_then(|s| s.rsplit('/').next())
        .unwrap_or("")
        .to_ascii_lowercase();
    if fname.is_empty() {
        return None;
    }
    // Pattern 1: numeric split suffix like .001, .002, ..., .999
    if let Some((_, ext)) = fname.rsplit_once('.') {
        if ext.len() == 3 && ext.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(n) = ext.parse::<usize>() {
                if n >= 1 {
                    return Some(n);
                }
            }
        }
    }
    // Pattern 2: partN / part0N before extension or at end (e.g. .part1.rar, _part02.zip)
    if let Some(pos) = fname.rfind("part") {
        let rest = &fname[pos + 4..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            let after = &rest[digits.len()..];
            if after.is_empty() || after.starts_with('.') || after.starts_with('_') || after.starts_with('-') {
                if let Ok(n) = digits.parse::<usize>() {
                    if n >= 1 {
                        return Some(n);
                    }
                }
            }
        }
    }
    None
}

fn group_multipart_candidates(candidates: &[String]) -> Option<Vec<(usize, Vec<String>)>> {
    use std::collections::BTreeMap;
    let mut groups: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for url in candidates {
        if let Some(part_num) = extract_part_number(url) {
            groups.entry(part_num).or_default().push(url.clone());
        }
    }
    if groups.len() < 2 {
        return None;
    }
    Some(groups.into_iter().collect())
}

#[cfg(test)]
mod multipart_tests {
    use super::*;

    #[test]
    fn detects_numbered_split_parts_in_order() {
        let urls = vec![
            "http://23.239.114.233/dl/game.nxs6.003".to_string(),
            "http://23.239.114.233/dl/game.nxs6.001".to_string(),
            "http://23.239.114.233/dl/game.nxs6.002".to_string(),
        ];
        let grouped = group_multipart_candidates(&urls).expect("should detect multipart");
        assert_eq!(grouped.len(), 3);
        assert_eq!(grouped[0].0, 1);
        assert_eq!(grouped[1].0, 2);
        assert_eq!(grouped[2].0, 3);
    }

    #[test]
    fn detects_part_n_rar_and_ignores_single_file_mirrors() {
        let rar_urls = vec![
            "https://host/game.part2.rar?token=abc".to_string(),
            "https://host/game.part1.rar?token=abc".to_string(),
        ];
        let grouped = group_multipart_candidates(&rar_urls).expect("should detect part1/part2");
        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].0, 1);
        assert_eq!(grouped[1].0, 2);

        let single_mirrors = vec![
            "https://mirror1.example/game.nx6r".to_string(),
            "https://mirror2.example/game.nx6r".to_string(),
        ];
        assert!(group_multipart_candidates(&single_mirrors).is_none());
    }
}
