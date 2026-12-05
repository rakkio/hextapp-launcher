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
];

const INSTALLER_NAMES: &[&str] = &["setup.exe", "install.exe", "installer.exe"];

/// Scans `root` recursively for launchable PC executables, filtering out
/// common redistributables, crash reporters, and uninstallers.
pub fn scan_pc_executables(root: &Path) -> Vec<ExecutableCandidate> {
    let mut candidates = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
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

            let is_installer = INSTALLER_NAMES.iter().any(|s| lower == *s);
            let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);

            candidates.push(ExecutableCandidate {
                path: path.to_string_lossy().to_string(),
                name,
                size_bytes,
                is_installer,
            });
        }
    }

    // Prefer non-installers first, then larger binaries (usually main game executable).
    candidates.sort_by(|a, b| {
        a.is_installer
            .cmp(&b.is_installer)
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
