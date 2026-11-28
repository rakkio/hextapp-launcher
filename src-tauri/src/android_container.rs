use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

/// Creates a `Command` with `CREATE_NO_WINDOW` on Windows so CLI tools
/// (`adb`, `aapt2`, `zipalign`, `apksigner`, `keytool`, `emulator`) never flash CMD windows.
fn cmd_hidden<S: AsRef<OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidContainerStatus {
    pub sdk_found: bool,
    pub emulator_path: Option<String>,
    pub adb_path: Option<String>,
    pub avds: Vec<String>,
    pub running_devices: Vec<String>,
    pub bluestacks_found: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvdEngineConfig {
    pub avd_name: String,
    pub cores: u32,
    pub ram_mb: u32,
    pub heap_mb: u32,
    pub width: u32,
    pub height: u32,
    pub gpu_mode: String,
}

fn sdk_root() -> Option<PathBuf> {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local).join("Android").join("Sdk");
        if p.exists() {
            return Some(p);
        }
    }
    if let Ok(home) = std::env::var("ANDROID_HOME") {
        let p = PathBuf::from(home);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

pub fn find_adb(emulators_dir: &Path) -> Option<PathBuf> {
    let portable = emulators_dir
        .join("android-adb")
        .join("platform-tools")
        .join(if cfg!(target_os = "windows") {
            "adb.exe"
        } else {
            "adb"
        });
    if portable.exists() {
        return Some(portable);
    }
    if let Some(sdk) = sdk_root() {
        let p = sdk.join("platform-tools").join(if cfg!(target_os = "windows") {
            "adb.exe"
        } else {
            "adb"
        });
        if p.exists() {
            return Some(p);
        }
    }
    None
}

pub fn find_emulator_bin() -> Option<PathBuf> {
    let sdk = sdk_root()?;
    let p = sdk.join("emulator").join(if cfg!(target_os = "windows") {
        "emulator.exe"
    } else {
        "emulator"
    });
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

pub fn find_build_tool(name: &str) -> Option<PathBuf> {
    let sdk = sdk_root()?;
    let bt = sdk.join("build-tools");
    let entries = std::fs::read_dir(bt).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join(name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

pub fn find_apksigner() -> Option<PathBuf> {
    find_build_tool(if cfg!(target_os = "windows") {
        "apksigner.bat"
    } else {
        "apksigner"
    })
}

pub fn find_zipalign() -> Option<PathBuf> {
    find_build_tool(if cfg!(target_os = "windows") {
        "zipalign.exe"
    } else {
        "zipalign"
    })
}

fn ensure_debug_keystore(data_dir: &Path) -> Result<PathBuf, String> {
    let ks = data_dir.join("hextapp_debug.jks");
    if ks.exists() {
        return Ok(ks);
    }
    let _ = std::fs::create_dir_all(data_dir);
    let out = cmd_hidden("keytool")
        .args([
            "-genkeypair",
            "-v",
            "-keystore",
            &ks.to_string_lossy(),
            "-storepass",
            "hextapp123",
            "-keypass",
            "hextapp123",
            "-alias",
            "hextapp",
            "-keyalg",
            "RSA",
            "-keysize",
            "2048",
            "-validity",
            "10000",
            "-dname",
            "CN=Hextapp,O=Hextapp,C=US",
        ])
        .output()
        .map_err(|e| format!("Failed to run keytool to generate debug keystore: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "keytool failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(ks)
}

fn sign_apk_if_needed(data_dir: &Path, apk_path: &Path) -> Result<(), String> {
    let Some(apksigner) = find_apksigner() else {
        return Ok(());
    };
    let apk_str = apk_path.to_string_lossy().to_string();
    let verify_out = if cfg!(target_os = "windows") {
        cmd_hidden("cmd")
            .args(["/C", &apksigner.to_string_lossy(), "verify", &apk_str])
            .output()
    } else {
        cmd_hidden(&apksigner).args(["verify", &apk_str]).output()
    };

    if let Ok(v) = verify_out {
        if v.status.success() {
            return Ok(());
        }
    }

    if let Some(zipalign) = find_zipalign() {
        let aligned = apk_path.with_extension("aligned.apk");
        let z_out = cmd_hidden(zipalign)
            .args(["-p", "-f", "4", &apk_str, &aligned.to_string_lossy()])
            .output();
        if let Ok(zo) = z_out {
            if zo.status.success() && aligned.exists() {
                let _ = std::fs::rename(&aligned, apk_path);
            } else {
                let _ = std::fs::remove_file(&aligned);
            }
        }
    }

    let ks = ensure_debug_keystore(data_dir)?;
    let ks_str = ks.to_string_lossy().to_string();
    let sign_out = if cfg!(target_os = "windows") {
        cmd_hidden("cmd")
            .args([
                "/C",
                &apksigner.to_string_lossy(),
                "sign",
                "--ks",
                &ks_str,
                "--ks-key-alias",
                "hextapp",
                "--ks-pass",
                "pass:hextapp123",
                "--key-pass",
                "pass:hextapp123",
                &apk_str,
            ])
            .output()
    } else {
        cmd_hidden(&apksigner)
            .args([
                "sign",
                "--ks",
                &ks_str,
                "--ks-key-alias",
                "hextapp",
                "--ks-pass",
                "pass:hextapp123",
                "--key-pass",
                "pass:hextapp123",
                &apk_str,
            ])
            .output()
    }
    .map_err(|e| format!("Failed to run apksigner: {e}"))?;

    if !sign_out.status.success() {
        return Err(format!(
            "apksigner failed: {}",
            String::from_utf8_lossy(&sign_out.stderr)
        ));
    }
    Ok(())
}

pub fn find_aapt2() -> Option<PathBuf> {
    let sdk = sdk_root()?;
    let bt = sdk.join("build-tools");
    let entries = std::fs::read_dir(bt).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join(if cfg!(target_os = "windows") {
            "aapt2.exe"
        } else {
            "aapt2"
        });
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

pub fn list_avds(emulator_bin: &Path) -> Vec<String> {
    let Ok(out) = cmd_hidden(emulator_bin).arg("-list-avds").output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub fn list_running_devices(adb_bin: &Path) -> Vec<String> {
    let Ok(out) = cmd_hidden(adb_bin).arg("devices").output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .skip(1)
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 && parts[1] == "device" {
                Some(parts[0].to_string())
            } else {
                None
            }
        })
        .collect()
}

pub fn get_status(emulators_dir: &Path) -> AndroidContainerStatus {
    let emu = find_emulator_bin();
    let adb = find_adb(emulators_dir);
    let avds = emu.as_ref().map(|p| list_avds(p)).unwrap_or_default();
    let running_devices = adb.as_ref().map(|p| list_running_devices(p)).unwrap_or_default();
    let bluestacks_found = Path::new("C:\\Program Files\\BlueStacks_nxt\\HD-Player.exe").exists();

    AndroidContainerStatus {
        sdk_found: emu.is_some(),
        emulator_path: emu.map(|p| p.to_string_lossy().to_string()),
        adb_path: adb.map(|p| p.to_string_lossy().to_string()),
        avds,
        running_devices,
        bluestacks_found,
    }
}

pub fn start_container(avd_name: Option<String>) -> Result<String, String> {
    start_container_with_mode(avd_name, false)
}

pub fn start_container_with_mode(
    avd_name: Option<String>,
    minimized: bool,
) -> Result<String, String> {
    let emu = find_emulator_bin().ok_or_else(|| {
        "Android Emulator (AVD) not found in %LOCALAPPDATA%\\Android\\Sdk\\emulator".to_string()
    })?;
    let avds = list_avds(&emu);
    let target = avd_name
        .filter(|s| !s.is_empty())
        .or_else(|| {
            avds.iter()
                .find(|a| a.as_str() == "Hextapp_Gaming")
                .cloned()
        })
        .or_else(|| avds.into_iter().next())
        .ok_or_else(|| "No Android Virtual Device (AVD) found. Create one in Android Studio.".to_string())?;

    let args = [
        "-avd",
        &target,
        "-no-skin",
        "-no-boot-anim",
        "-no-metrics",
        "-gpu",
        "host",
        "-netdelay",
        "none",
        "-netspeed",
        "full",
    ];

    // Direct GPU-accelerated native window (no scrcpy encoding lag, no phone skin, no boot anim).
    cmd_hidden(&emu)
        .args(args)
        .spawn()
        .map_err(|e| format!("Failed to start Android OS '{target}': {e}"))?;

    if minimized {
        std::thread::spawn(move || {
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if minimize_android_window() {
                    break;
                }
            }
        });
    }

    Ok(target)
}

#[cfg(target_os = "windows")]
fn minimize_android_window() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, ShowWindow, SW_MINIMIZE,
    };

    static FOUND: AtomicBool = AtomicBool::new(false);
    FOUND.store(false, Ordering::SeqCst);

    unsafe extern "system" fn cb(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len > 0 {
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if title.contains("Android Emulator") {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
                FOUND.store(true, Ordering::SeqCst);
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(0));
    }
    FOUND.load(Ordering::SeqCst)
}

#[cfg(not(target_os = "windows"))]
fn minimize_android_window() -> bool {
    true
}

#[cfg(target_os = "windows")]
pub fn focus_android_window() {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    unsafe extern "system" fn cb(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len > 0 {
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if title.contains("Android Emulator") {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(0));
    }
}

#[cfg(not(target_os = "windows"))]
pub fn focus_android_window() {}

pub fn prewarm_container_if_needed(emulators_dir: &Path) {
    let Some(adb) = find_adb(emulators_dir) else {
        return;
    };
    if !list_running_devices(&adb).is_empty() {
        return;
    }
    let _ = start_container_with_mode(None, true);
}

/// Pre-aligns, signs, and (if the Android container is already awake) pre-installs the APK
/// immediately after download so clicking Play is instantaneous.
pub fn prepare_apk_after_download(data_dir: &Path, emulators_dir: &Path, apk_path: &Path) {
    if sign_apk_if_needed(data_dir, apk_path).is_err() {
        return;
    }
    let Some(adb) = find_adb(emulators_dir) else {
        return;
    };
    if list_running_devices(&adb).is_empty() {
        return;
    }
    if let Some(info) = inspect_apk_badging(apk_path) {
        let dev_abis = device_abi_list(&adb);
        if check_abi_compatibility(&info.native_abis, &dev_abis).is_err() {
            return;
        }
        if is_package_version_installed(&adb, &info.package_name, info.version_code.as_deref()) {
            return;
        }
    }
    let _ = cmd_hidden(&adb)
        .args(["install", "-r", &apk_path.to_string_lossy()])
        .output();
}

pub fn stop_container(emulators_dir: &Path) -> Result<(), String> {
    let adb = find_adb(emulators_dir).ok_or_else(|| "ADB not found".to_string())?;
    let _ = cmd_hidden(&adb).args(["emu", "kill"]).output();
    Ok(())
}

fn list_third_party_packages(adb: &Path) -> HashSet<String> {
    let Ok(out) = cmd_hidden(adb)
        .args(["shell", "pm", "list", "packages", "-3"])
        .output()
    else {
        return HashSet::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:").map(|s| s.to_string()))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ApkBadgingInfo {
    package_name: String,
    version_code: Option<String>,
    native_abis: Vec<String>,
}

fn parse_quoted_attr(line: &str, key: &str) -> Option<String> {
    let needle = format!("{key}='");
    let start = line.find(&needle)? + needle.len();
    let rest = &line[start..];
    let end = rest.find('\'')?;
    Some(rest[..end].to_string())
}

fn parse_badging_output(txt: &str) -> Option<ApkBadgingInfo> {
    let pkg_line = txt.lines().find(|l| l.starts_with("package:"))?;
    let package_name = parse_quoted_attr(pkg_line, "name")?;
    let version_code = parse_quoted_attr(pkg_line, "versionCode");

    let mut native_abis = Vec::new();
    if let Some(abi_line) = txt.lines().find(|l| l.starts_with("native-code:")) {
        let mut rest = abi_line;
        while let Some(s) = rest.find('\'') {
            let after = &rest[s + 1..];
            if let Some(e) = after.find('\'') {
                let abi = after[..e].trim();
                if !abi.is_empty() {
                    native_abis.push(abi.to_string());
                }
                rest = &after[e + 1..];
            } else {
                break;
            }
        }
    }

    Some(ApkBadgingInfo {
        package_name,
        version_code,
        native_abis,
    })
}

fn inspect_apk_badging(apk: &Path) -> Option<ApkBadgingInfo> {
    let aapt2 = find_aapt2()?;
    let out = cmd_hidden(aapt2)
        .args(["dump", "badging", &apk.to_string_lossy()])
        .output()
        .ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    parse_badging_output(&txt)
}

fn check_abi_compatibility(apk_abis: &[String], device_abilist_csv: &str) -> Result<(), String> {
    if apk_abis.is_empty() {
        return Ok(());
    }
    let device_abis: Vec<&str> = device_abilist_csv
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if device_abis.is_empty() {
        return Ok(());
    }
    let compatible = apk_abis
        .iter()
        .any(|abi| device_abis.iter().any(|d| d == &abi.as_str()));
    if compatible {
        Ok(())
    } else {
        Err(format!(
            "APK incompatible con el contenedor Android actual: requiere ABI [{}], pero el emulador solo soporta [{}].",
            apk_abis.join(", "),
            device_abis.join(", ")
        ))
    }
}

fn is_package_version_installed(adb: &Path, pkg: &str, expected_vc: Option<&str>) -> bool {
    let Ok(out) = cmd_hidden(adb)
        .args(["shell", "dumpsys", "package", pkg])
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let txt = String::from_utf8_lossy(&out.stdout);
    if !txt.contains(&format!("Package [{pkg}]")) {
        return false;
    }
    match expected_vc {
        Some(vc) => txt.contains(&format!("versionCode={vc} ")) || txt.contains(&format!("versionCode={vc}\n")) || txt.contains(&format!("versionCode={vc}\r")),
        None => true,
    }
}

fn device_abi_list(adb: &Path) -> String {
    let Ok(out) = cmd_hidden(adb)
        .args(["shell", "getprop", "ro.product.cpu.abilist"])
        .output()
    else {
        return String::new();
    };
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Ensures an Android container is running, checks ABI, fast-launches if already installed, or signs/installs/launches.
pub async fn install_and_launch_apk(
    data_dir: &Path,
    emulators_dir: &Path,
    apk_path: &Path,
) -> Result<(), String> {
    let adb = find_adb(emulators_dir).ok_or_else(|| {
        "ADB not found. Install 'Android Emulator Bridge (ADB)' from Emulators tab.".to_string()
    })?;

    if list_running_devices(&adb).is_empty() {
        let _ = start_container(None)?;
        // Wait up to 45s for the Android container to boot and register on ADB.
        for _ in 0..45 {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            if !list_running_devices(&adb).is_empty() {
                let boot = cmd_hidden(&adb)
                    .args(["shell", "getprop", "sys.boot_completed"])
                    .output();
                if let Ok(b) = boot {
                    if String::from_utf8_lossy(&b.stdout).trim() == "1" {
                        break;
                    }
                }
            }
        }
    }

    if list_running_devices(&adb).is_empty() {
        return Err("Android container did not become ready on ADB in time.".to_string());
    }

    let badging = inspect_apk_badging(apk_path);
    if let Some(ref info) = badging {
        let dev_abis = device_abi_list(&adb);
        check_abi_compatibility(&info.native_abis, &dev_abis)?;

        if is_package_version_installed(&adb, &info.package_name, info.version_code.as_deref()) {
            focus_android_window();
            let _ = cmd_hidden(&adb)
                .args([
                    "shell",
                    "monkey",
                    "-p",
                    &info.package_name,
                    "-c",
                    "android.intent.category.LAUNCHER",
                    "1",
                ])
                .output();
            return Ok(());
        }
    }

    sign_apk_if_needed(data_dir, apk_path)?;

    let before_pkgs = list_third_party_packages(&adb);

    let apk_str = apk_path.to_string_lossy().to_string();
    let install_out = cmd_hidden(&adb)
        .args(["install", "-r", &apk_str])
        .output()
        .map_err(|e| format!("Failed to run adb install: {e}"))?;

    if !install_out.status.success() {
        let err_msg = String::from_utf8_lossy(&install_out.stderr);
        return Err(format!("ADB install failed: {err_msg}"));
    }

    let pkg_name = badging.map(|b| b.package_name).or_else(|| {
        let after_pkgs = list_third_party_packages(&adb);
        after_pkgs.difference(&before_pkgs).next().cloned()
    });

    if let Some(pkg) = pkg_name {
        focus_android_window();
        let _ = cmd_hidden(&adb)
            .args(["shell", "monkey", "-p", &pkg, "-c", "android.intent.category.LAUNCHER", "1"])
            .output();
    }

    Ok(())
}

fn avd_config_ini_path(avd_name: &str) -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(
        PathBuf::from(home)
            .join(".android")
            .join("avd")
            .join(format!("{avd_name}.avd"))
            .join("config.ini"),
    )
}

pub fn get_avd_config(avd_name: &str) -> Result<AvdEngineConfig, String> {
    let ini = avd_config_ini_path(avd_name)
        .ok_or_else(|| "Could not resolve .android/avd path".to_string())?;
    let content = std::fs::read_to_string(&ini)
        .map_err(|e| format!("Failed reading {}: {e}", ini.display()))?;

    let mut cores = 4u32;
    let mut ram_mb = 4096u32;
    let mut heap_mb = 576u32;
    let mut width = 1280u32;
    let mut height = 720u32;
    let mut gpu_mode = "host".to_string();

    for line in content.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let key = k.trim();
        let val = v.trim();
        match key {
            "hw.cpu.ncore" => {
                if let Ok(n) = val.parse::<u32>() { cores = n; }
            }
            "hw.ramSize" => {
                let clean = val.trim_end_matches(|c: char| !c.is_ascii_digit());
                if let Ok(n) = clean.parse::<u32>() {
                    ram_mb = if val.ends_with('G') { n * 1024 } else { n };
                }
            }
            "vm.heapSize" => {
                let clean = val.trim_end_matches(|c: char| !c.is_ascii_digit());
                if let Ok(n) = clean.parse::<u32>() { heap_mb = n; }
            }
            "hw.lcd.width" => {
                if let Ok(n) = val.parse::<u32>() { width = n; }
            }
            "hw.lcd.height" => {
                if let Ok(n) = val.parse::<u32>() { height = n; }
            }
            "hw.gpu.mode" => {
                if !val.is_empty() { gpu_mode = val.to_string(); }
            }
            _ => {}
        }
    }

    Ok(AvdEngineConfig {
        avd_name: avd_name.to_string(),
        cores,
        ram_mb,
        heap_mb,
        width,
        height,
        gpu_mode,
    })
}

pub fn save_avd_config(cfg: &AvdEngineConfig) -> Result<(), String> {
    let ini = avd_config_ini_path(&cfg.avd_name)
        .ok_or_else(|| "Could not resolve .android/avd path".to_string())?;
    let content = std::fs::read_to_string(&ini).unwrap_or_default();
    let managed_keys = [
        "hw.cpu.ncore",
        "hw.ramSize",
        "vm.heapSize",
        "hw.lcd.width",
        "hw.lcd.height",
        "hw.gpu.enabled",
        "hw.gpu.mode",
        "fastboot.forceFastBoot",
    ];
    let mut lines: Vec<String> = content
        .lines()
        .filter(|l| {
            let k = l.split_once('=').map(|(a, _)| a.trim()).unwrap_or("");
            !managed_keys.contains(&k)
        })
        .map(|s| s.to_string())
        .collect();

    lines.push(format!("hw.cpu.ncore={}", cfg.cores.clamp(1, 16)));
    lines.push(format!("hw.ramSize={}", cfg.ram_mb.clamp(1024, 16384)));
    lines.push(format!("vm.heapSize={}", cfg.heap_mb.clamp(128, 1024)));
    lines.push(format!("hw.lcd.width={}", cfg.width.clamp(640, 3840)));
    lines.push(format!("hw.lcd.height={}", cfg.height.clamp(480, 2160)));
    lines.push("hw.gpu.enabled=yes".to_string());
    lines.push(format!("hw.gpu.mode={}", cfg.gpu_mode));
    lines.push("fastboot.forceFastBoot=yes".to_string());

    std::fs::write(&ini, lines.join("\n") + "\n")
        .map_err(|e| format!("Failed saving {}: {e}", ini.display()))
}

fn find_cmdline_tool(name: &str) -> Option<PathBuf> {
    let sdk = sdk_root()?;
    let candidates = [
        sdk.join("cmdline-tools").join("latest").join("bin").join(name),
        sdk.join("cmdline-tools").join("bin").join(name),
    ];
    candidates.into_iter().find(|p| p.exists())
}

pub async fn create_android_instance(
    name: String,
    api_level: String,
    tag: String,
    abi: String,
    cores: u32,
    ram_mb: u32,
    width: u32,
    height: u32,
) -> Result<String, String> {
    let sdk_pkg = format!("system-images;{api_level};{tag};{abi}");
    let sdkmanager = find_cmdline_tool(if cfg!(target_os = "windows") {
        "sdkmanager.bat"
    } else {
        "sdkmanager"
    })
    .ok_or_else(|| "sdkmanager not found in Android SDK cmdline-tools".to_string())?;
    let avdmanager = find_cmdline_tool(if cfg!(target_os = "windows") {
        "avdmanager.bat"
    } else {
        "avdmanager"
    })
    .ok_or_else(|| "avdmanager not found in Android SDK cmdline-tools".to_string())?;

    let sdk_pkg_clone = sdk_pkg.clone();
    let name_clone = name.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        // 1. Install system image if missing (auto-accepting licenses)
        let install_out = if cfg!(target_os = "windows") {
            let mut c = cmd_hidden("cmd");
            c.args([
                "/C",
                &format!(
                    "echo y | \"{}\" \"{}\"",
                    sdkmanager.to_string_lossy(),
                    sdk_pkg_clone
                ),
            ]);
            c.output()
        } else {
            cmd_hidden(&sdkmanager).args([&sdk_pkg_clone]).output()
        }
        .map_err(|e| format!("Failed running sdkmanager: {e}"))?;

        if !install_out.status.success() {
            return Err(format!(
                "sdkmanager failed: {}",
                String::from_utf8_lossy(&install_out.stderr)
            ));
        }

        // 2. Create AVD
        let create_out = if cfg!(target_os = "windows") {
            let mut c = cmd_hidden("cmd");
            c.args([
                "/C",
                &format!(
                    "echo no | \"{}\" create avd -f -n \"{}\" -k \"{}\"",
                    avdmanager.to_string_lossy(),
                    name_clone,
                    sdk_pkg_clone
                ),
            ]);
            c.output()
        } else {
            cmd_hidden(&avdmanager)
                .args(["create", "avd", "-f", "-n", &name_clone, "-k", &sdk_pkg_clone])
                .output()
        }
        .map_err(|e| format!("Failed running avdmanager: {e}"))?;

        if !create_out.status.success() {
            return Err(format!(
                "avdmanager failed: {}",
                String::from_utf8_lossy(&create_out.stderr)
            ));
        }

        // 3. Apply BlueStacks-like gaming config
        let cfg = AvdEngineConfig {
            avd_name: name_clone,
            cores,
            ram_mb,
            heap_mb: 576,
            width,
            height,
            gpu_mode: "host".to_string(),
        };
        save_avd_config(&cfg)?;
        Ok(())
    })
    .await
    .map_err(|e| format!("Create AVD task panicked: {e}"))??;

    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_badging_package_version_and_abis() {
        let sample = "package: name='org.azahar_emu.azahar' versionCode='34394983' versionName='2127.0.1-vanilla'\n\
                      sdkVersion:'29'\n\
                      native-code: 'arm64-v8a' 'x86_64'\n";
        let info = parse_badging_output(sample).unwrap();
        assert_eq!(info.package_name, "org.azahar_emu.azahar");
        assert_eq!(info.version_code.as_deref(), Some("34394983"));
        assert_eq!(info.native_abis, vec!["arm64-v8a", "x86_64"]);
    }

    #[test]
    fn abi_compatibility_rejects_32bit_only_on_64bit_avd() {
        let abis = vec!["armeabi-v7a".to_string()];
        assert!(check_abi_compatibility(&abis, "x86_64,arm64-v8a").is_err());
        assert!(check_abi_compatibility(&["arm64-v8a".to_string()], "x86_64,arm64-v8a").is_ok());
        assert!(check_abi_compatibility(&[], "x86_64,arm64-v8a").is_ok());
    }
}
