use crate::models::ExecutableCandidate;
use std::fs;
use std::path::{Path, PathBuf};

const IGNORED_EXE_SUBSTRINGS: &[&str] = &[
    "unins",
    "vc_redist",
    "vcredist",
    "dxsetup",
    "directx",
    "dotnet",
    "crashhandler",
    "crashreport",
    "crashpad",
    "createdump",
    "unitycrashhandler",
    "ue4prereq",
    "ueprereq",
    "redist",
    "updater",
    "easyanticheat",
    "battleye",
    "quicksfv",
    "physx",
    "oalinst",
    "openal",
    "xnafx",
    "ndp4",
    "webview2",
    "7za",
    "demo32",
    "hlm-intr",
    "cracktro",
    "autorun",
    "keygen",
];

const INSTALLER_NAMES: &[&str] = &["setup.exe", "install.exe", "installer.exe"];

fn looks_like_installer_name(lower: &str) -> bool {
    if INSTALLER_NAMES.iter().any(|s| lower == *s) {
        return true;
    }
    lower.starts_with("setup_")
        || lower.starts_with("setup-")
        || lower.ends_with("_setup.exe")
        || lower.ends_with("-setup.exe")
        || lower.starts_with("install_")
        || lower.starts_with("install-")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallerKind {
    InnoSetup,
    Nsis,
    InstallShield,
    Generic,
}

/// Inspects the first ~512 KB of an installer `.exe` (and sibling files) to identify
/// Inno Setup, NSIS, or InstallShield so we can launch/automate them reliably.
pub fn detect_installer_kind(exe_path: &Path) -> InstallerKind {
    let fname_lower = exe_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if looks_like_installer_name(&fname_lower) {
        if let Some(parent) = exe_path.parent() {
            if let Ok(rd) = fs::read_dir(parent) {
                for entry in rd.flatten() {
                    let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if matches!(
                        lower.as_str(),
                        "data1.cab" | "data1.hdr" | "setup.inx" | "_setup.dll" | "ikernel.ex_"
                    ) {
                        return InstallerKind::InstallShield;
                    }
                }
            }
        }
    }
    let Ok(mut f) = fs::File::open(exe_path) else {
        return InstallerKind::Generic;
    };
    use std::io::Read;
    let mut buf = vec![0u8; 512 * 1024];
    let n = f.read(&mut buf).unwrap_or(0);
    let slice = &buf[..n];
    if slice.windows(10).any(|w| w == b"Inno Setup")
        || slice.windows(13).any(|w| w == b"JR.Inno.Setup")
    {
        return InstallerKind::InnoSetup;
    }
    if slice.windows(12).any(|w| w == b"NullsoftInst")
        || slice.windows(23).any(|w| w == b"Nullsoft Install System")
    {
        return InstallerKind::Nsis;
    }
    if slice.windows(13).any(|w| w == b"InstallShield") {
        return InstallerKind::InstallShield;
    }
    InstallerKind::Generic
}

const CRACK_DIR_NAMES: &[&str] = &[
    "crack",
    "crack only",
    "steam_crack",
    "codex",
    "rune",
    "skidrow",
    "flt",
    "tenoke",
    "plaza",
    "goldberg",
    "nodvd",
    "nocd",
    "no-dvd",
    "no-cd",
    "hoodlum",
    "razor1911",
    "empress",
    "reloaded",
    "prophet",
    "fairlight",
    "darksiders",
];

pub fn is_crack_dir_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    CRACK_DIR_NAMES.iter().any(|c| lower == *c)
}

pub fn is_inside_crack_dir(path: &Path) -> bool {
    path.parent()
        .map(|p| {
            p.components().any(|comp| {
                comp.as_os_str()
                    .to_str()
                    .map(is_crack_dir_name)
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

/// Returns true when `root` looks like an extracted DVD/ISO installer media
/// (contains `SETUP.EXE`/`INSTALL.EXE` alongside installer archives like `DATA1.CAB`,
/// `SETUP.INI`, `AUTORUN.INF`, or `SETUP-1.BIN`) and has no installed game inside `installed/`.
pub fn is_uninstalled_iso_root(root: &Path) -> bool {
    let Ok(rd) = fs::read_dir(root) else {
        return false;
    };
    let mut has_root_installer = false;
    let mut has_media_marker = false;
    for entry in rd.flatten() {
        if !entry.path().is_file() {
            continue;
        }
        let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if looks_like_installer_name(&lower) {
            has_root_installer = true;
        }
        if matches!(
            lower.as_str(),
            "data1.cab"
                | "data1.hdr"
                | "engine32.cab"
                | "setup.ini"
                | "setup.inx"
                | "autorun.inf"
                | "setup-1.bin"
                | "fg-01.bin"
        ) {
            has_media_marker = true;
        }
    }
    if !(has_root_installer && has_media_marker) {
        return false;
    }
    let installed_dir = root.join("installed");
    if installed_dir.exists() {
        let installed_exes = scan_pc_executables_inner(&installed_dir, false);
        if installed_exes.iter().any(|c| !c.is_installer) {
            return false;
        }
    }
    true
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> usize {
    let mut copied = 0usize;
    let Ok(rd) = fs::read_dir(src) else {
        return 0;
    };
    let _ = fs::create_dir_all(dst);
    for entry in rd.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copied += copy_dir_recursive(&p, &target);
        } else if p.is_file() && fs::copy(&p, &target).is_ok() {
            copied += 1;
        }
    }
    copied
}

/// Searches `install_root` for common scene crack folders (`Crack/`, `CODEX/`, `RUNE/`, etc.)
/// and overlays their contents onto `game_dir` after a setup wizard finishes.
pub fn apply_crack_folder_if_present(install_root: &Path, game_dir: &Path) -> usize {
    let mut stack = vec![install_root.to_path_buf()];
    let mut total = 0usize;
    while let Some(dir) = stack.pop() {
        if dir == game_dir {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_dir() || p == game_dir {
                continue;
            }
            let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if CRACK_DIR_NAMES.iter().any(|c| lower == *c) {
                total += copy_dir_recursive(&p, game_dir);
            } else {
                stack.push(p);
            }
        }
    }
    total
}

/// Scans `root` recursively for launchable PC executables, filtering out
/// common redistributables, crash reporters, and uninstallers.
pub fn scan_pc_executables(root: &Path) -> Vec<ExecutableCandidate> {
    scan_pc_executables_inner(root, true)
}

fn scan_pc_executables_inner(root: &Path, check_iso_root: bool) -> Vec<ExecutableCandidate> {
    let uninstalled_iso = check_iso_root && is_uninstalled_iso_root(root);
    let mut candidates = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                // Skip scene crack folders (HOODLUM/, CODEX/, RUNE/, Crack/, etc.) so
                // bare cracked executables without DLLs are never chosen over SETUP.EXE
                // or the real installed game binary.
                let dir_name = entry.file_name().to_string_lossy().to_string();
                if is_crack_dir_name(&dir_name) {
                    continue;
                }
                // On an uninstalled DVD/ISO root (e.g. GTA SA with SETUP.EXE + DATA1.CAB),
                // skip DVD helper folders like `BIN/` that only hold autorun menus or
                // bare crack copies without DLLs.
                if uninstalled_iso && dir == root && !dir_name.eq_ignore_ascii_case("installed") {
                    continue;
                }
                stack.push(path);
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !ext.eq_ignore_ascii_case("exe") {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            let lower = name.to_ascii_lowercase();

            if IGNORED_EXE_SUBSTRINGS.iter().any(|s| lower.contains(s)) {
                continue;
            }

            let is_installer = looks_like_installer_name(&lower)
                || detect_installer_kind(&path) != InstallerKind::Generic;
            let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);

            candidates.push(ExecutableCandidate {
                path: path.to_string_lossy().to_string(),
                name,
                size_bytes,
                is_installer,
            });
        }
    }

    // Prefer non-installers first, then executables inside an `installed` subfolder,
    // then `setup.exe` over `install.exe` (DemoShield menus), then larger binaries.
    let installed_dir = root.join("installed");
    candidates.sort_by(|a, b| {
        let a_in_installed = Path::new(&a.path).starts_with(&installed_dir);
        let b_in_installed = Path::new(&b.path).starts_with(&installed_dir);
        let a_is_setup = a.name.eq_ignore_ascii_case("setup.exe");
        let b_is_setup = b.name.eq_ignore_ascii_case("setup.exe");
        a.is_installer
            .cmp(&b.is_installer)
            .then_with(|| b_in_installed.cmp(&a_in_installed))
            .then_with(|| b_is_setup.cmp(&a_is_setup))
            .then_with(|| b.size_bytes.cmp(&a.size_bytes))
    });

    candidates
}

/// Finds the best matching ROM/ISO file inside `root` following the ordered
/// extension priority list from `emulators-registry.json`.
pub fn find_rom_file(root: &Path, extensions: &[String]) -> Option<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }

    for ext in extensions {
        let normalized = ext.trim_start_matches('.').to_ascii_lowercase();
        if let Some(found) = files.iter().find(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case(&normalized))
                .unwrap_or(false)
        }) {
            return Some(found.clone());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn filters_redistributables_and_ranks_game_exe_first() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hextapp_det_{unique}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("unins000.exe"), vec![0u8; 50]).unwrap();
        fs::write(dir.join("vc_redist.x64.exe"), vec![0u8; 50]).unwrap();
        fs::write(dir.join("setup.exe"), vec![0u8; 200]).unwrap();
        fs::write(dir.join("MyGame.exe"), vec![0u8; 100]).unwrap();

        let found = scan_pc_executables(&dir);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "MyGame.exe");
        assert!(!found[0].is_installer);
        assert_eq!(found[1].name, "setup.exe");
        assert!(found[1].is_installer);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn skips_crack_folder_exes_and_prefers_setup_until_installed() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hextapp_crack_{unique}"));
        let hoodlum = dir.join("HOODLUM");
        fs::create_dir_all(&hoodlum).unwrap();
        fs::write(hoodlum.join("GTA_SA.EXE"), vec![0u8; 500]).unwrap();
        fs::write(dir.join("SETUP.EXE"), vec![0u8; 200]).unwrap();

        let found = scan_pc_executables(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "SETUP.EXE");
        assert!(found[0].is_installer);

        let installed = dir.join("installed");
        fs::create_dir_all(&installed).unwrap();
        fs::write(installed.join("gta_sa.exe"), vec![0u8; 300]).unwrap();

        let found_after = scan_pc_executables(&dir);
        assert_eq!(found_after[0].name, "gta_sa.exe");
        assert!(!found_after[0].is_installer);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn picks_rom_by_extension_priority() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hextapp_rom_{unique}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("disc.bin"), b"bin").unwrap();
        fs::write(dir.join("disc.cue"), b"cue").unwrap();

        let exts = vec![".chd".into(), ".cue".into(), ".bin".into()];
        let picked = find_rom_file(&dir, &exts).unwrap();
        assert_eq!(picked.file_name().unwrap(), "disc.cue");

        let _ = fs::remove_dir_all(&dir);
    }
}
