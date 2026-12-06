use crate::models::{EmulatorInputMode, EmulatorStatus, RegistryDesktopTarget, RegistryRoot};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const REGISTRY_JSON: &str = include_str!("../../emulators-registry.json");

pub fn load_registry() -> Result<RegistryRoot, String> {
    serde_json::from_str(REGISTRY_JSON).map_err(|e| format!("Invalid emulators-registry.json: {e}"))
}

pub fn current_os_key() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

pub fn bios_dir(emulators_dir: &Path) -> PathBuf {
    emulators_dir.join("bios")
}

pub fn emulator_install_dir(emulators_dir: &Path, emu_id: &str) -> PathBuf {
    emulators_dir.join(emu_id)
}

pub fn list_emulator_statuses(emulators_dir: &Path) -> Result<Vec<EmulatorStatus>, String> {
    let reg = load_registry()?;
    let os_key = current_os_key();
    let bios_root = bios_dir(emulators_dir);

    let mut out = Vec::new();
    for emu in reg.emulators.values() {
        let target: Option<&RegistryDesktopTarget> = emu.desktop.get(os_key);
        let exe_path = target.map(|t| {
            emulator_install_dir(emulators_dir, &emu.id).join(&t.executable_rel_path)
        });
        let installed = exe_path.as_ref().map(|p| p.exists()).unwrap_or(false);

        let has_matching_bios_in = |dir: &Path| -> bool {
            let Ok(rd) = fs::read_dir(dir) else {
                return false;
            };
            rd.flatten().any(|e| {
                let p = e.path();
                if !p.is_file() {
                    return false;
                }
                let ext_ok = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "bin" | "rom"))
                    .unwrap_or(false);
                if !ext_ok {
                    return false;
                }
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                match emu.id.as_str() {
                    "pcsx2" => size >= 2 * 1024 * 1024,
                    "duckstation" => size >= 256 * 1024 && size <= 1024 * 1024,
                    _ => size > 0,
                }
            })
        };

        let emu_bios_dir = target
            .and_then(|t| t.bios_dir_rel_path.as_ref())
            .map(|rel| emulator_install_dir(emulators_dir, &emu.id).join(rel));

        let any_valid_bios = has_matching_bios_in(&bios_root)
            || emu_bios_dir
                .as_deref()
                .map(has_matching_bios_in)
                .unwrap_or(false);

        let missing_bios: Vec<String> = if any_valid_bios {
            Vec::new()
        } else {
            emu.bios_files
                .iter()
                .filter(|f| !bios_root.join(f).exists())
                .cloned()
                .collect()
        };

        out.push(EmulatorStatus {
            id: emu.id.clone(),
            name: emu.name.clone(),
            description: emu.description.clone(),
            installed,
            executable_path: exe_path
                .filter(|p| p.exists())
                .map(|p| p.to_string_lossy().to_string()),
            requires_bios: emu.requires_bios,
            bios_files: emu.bios_files.clone(),
            missing_bios,
            supported_on_os: target.is_some(),
            download_url: target.map(|t| t.download_url.clone()),
        });
    }

    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

async fn ensure_retroarch_core(
    cores_dir: &Path,
    core_name: &str,
    ext: &str,
) -> Result<PathBuf, String> {
    let core_path = cores_dir.join(format!("{core_name}.{ext}"));
    if core_path.exists() {
        return Ok(core_path);
    }

    fs::create_dir_all(cores_dir).map_err(|e| e.to_string())?;
    let url = if cfg!(target_os = "windows") {
        format!("https://buildbot.libretro.com/nightly/windows/x86_64/latest/{core_name}.dll.zip")
    } else if cfg!(target_os = "linux") {
        format!("https://buildbot.libretro.com/nightly/linux/x86_64/latest/{core_name}.so.zip")
    } else {
        return Err(format!("Missing RetroArch core: {}", core_path.display()));
    };

    let resp = reqwest::get(&url)
        .await
        .map_err(|e| format!("Failed to download RetroArch core {core_name}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Failed to download RetroArch core {core_name}: HTTP {}",
            resp.status()
        ));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading core bytes: {e}"))?;

    let tmp_zip = cores_dir.join(format!("{core_name}.{ext}.zip"));
    fs::write(&tmp_zip, &bytes).map_err(|e| e.to_string())?;
    let cores_owned = cores_dir.to_path_buf();
    let tmp_clone = tmp_zip.clone();
    let res = tokio::task::spawn_blocking(move || {
        crate::nexus_extractor::extract_archive(&tmp_clone, &cores_owned)
    })
    .await
    .map_err(|e| format!("Core extract panic: {e}"))?;
    let _ = fs::remove_file(&tmp_zip);
    res?;

    if !core_path.exists() {
        return Err(format!(
            "Core {core_name} extracted but {} not found",
            core_path.display()
        ));
    }
    Ok(core_path)
}

/// Applies the selected input profile (Keyboard or Gamepad) to every currently installed
/// desktop emulator so switching modes takes effect immediately.
pub fn apply_input_profile_to_all_installed(
    emulators_dir: &Path,
    mode: EmulatorInputMode,
) -> Result<usize, String> {
    let reg = load_registry()?;
    let os_key = current_os_key();
    let mut updated = 0usize;
    for emu in reg.emulators.values() {
        let Some(target) = emu.desktop.get(os_key) else {
            continue;
        };
        let install_dir = emulator_install_dir(emulators_dir, &emu.id);
        let exe_path = install_dir.join(&target.executable_rel_path);
        if !exe_path.exists() {
            continue;
        }
        let exe_dir = exe_path.parent().unwrap_or(&install_dir);
        if crate::emulator_input::apply_input_profile(&emu.id, &install_dir, exe_dir, mode).is_ok()
        {
            updated += 1;
        }
    }
    Ok(updated)
}

/// Launches a retro game ROM using the emulator configured for `console_slug`.
pub async fn launch_retro_rom(
    emulators_dir: &Path,
    console_slug: &str,
    rom_path: &Path,
    input_mode: EmulatorInputMode,
) -> Result<(), String> {
    let reg = load_registry()?;
    let system = reg
        .systems
        .get(console_slug)
        .ok_or_else(|| format!("Unknown retro system: {console_slug}"))?;
    let emu = reg
        .emulators
        .get(&system.emulator_id)
        .ok_or_else(|| format!("Emulator '{}' not in registry", system.emulator_id))?;
    let target = emu
        .desktop
        .get(current_os_key())
        .ok_or_else(|| format!("{} is not configured for this OS", emu.name))?;

    let install_dir = emulator_install_dir(emulators_dir, &emu.id);
    let exe_path = install_dir.join(&target.executable_rel_path);
    if !exe_path.exists() {
        return Err(format!(
            "{} is not installed. Install it from the Emulators tab first.",
            emu.name
        ));
    }

    // Sync central BIOS folder into the emulator's expected BIOS dir if configured.
    if let Some(bios_rel) = &target.bios_dir_rel_path {
        let central = bios_dir(emulators_dir);
        let emu_bios = install_dir.join(bios_rel);
        if central.exists() {
            let _ = fs::create_dir_all(&emu_bios);
            if let Ok(entries) = fs::read_dir(&central) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file() {
                        if let Some(name) = p.file_name() {
                            let dest = emu_bios.join(name);
                            if !dest.exists() {
                                let _ = fs::copy(&p, &dest);
                            }
                        }
                    }
                }
            }
        }
        // If this emulator strictly requires a BIOS (PCSX2, DuckStation), verify at least
        // one BIOS file exists so we show a clear guidance toast instead of failing silently.
        if emu.requires_bios {
            let has_bios = fs::read_dir(&emu_bios)
                .ok()
                .map(|rd| {
                    rd.flatten().any(|e| {
                        e.path().is_file()
                            && e.path()
                                .extension()
                                .and_then(|s| s.to_str())
                                .map(|ext| {
                                    matches!(
                                        ext.to_ascii_lowercase().as_str(),
                                        "bin" | "rom" | "mec" | "nvm"
                                    )
                                })
                                .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if !has_bios {
                let sample = emu
                    .bios_files
                    .first()
                    .map(|s| s.as_str())
                    .unwrap_or("bios.bin");
                return Err(format!(
                    "{} requiere un archivo de BIOS (ej. {sample}). Ve a la pestaña Emuladores → 'Importar BIOS' para cargarlo.",
                    emu.name
                ));
            }
        }
    }

    let rom_str = rom_path.to_string_lossy().to_string();
    let mut args = Vec::new();

    if emu.id == "retroarch" {
        if let (Some(cores_rel), Some(core_name)) =
            (&target.cores_dir_rel_path, &system.retroarch_core)
        {
            let ext = if cfg!(target_os = "windows") {
                "dll"
            } else if cfg!(target_os = "macos") {
                "dylib"
            } else {
                "so"
            };
            let core_path =
                ensure_retroarch_core(&install_dir.join(cores_rel), core_name, ext).await?;
            args.push("-f".to_string());
            args.push("-L".to_string());
            args.push(core_path.to_string_lossy().to_string());
            args.push(rom_str);
        } else {
            args.push(rom_str);
        }
    } else if target.launch_args.is_empty() {
        args.push(rom_str);
    } else {
        for arg in &target.launch_args {
            args.push(arg.replace("{romPath}", &rom_str));
        }
    }

    let exe_dir = exe_path.parent().unwrap_or(&install_dir);
    let _ = crate::emulator_input::apply_input_profile(&emu.id, &install_dir, exe_dir, input_mode);

    Command::new(&exe_path)
        .args(&args)
        .current_dir(exe_dir)
        .spawn()
        .map_err(|e| format!("Failed to launch {}: {e}", emu.name))?;

    Ok(())
}
