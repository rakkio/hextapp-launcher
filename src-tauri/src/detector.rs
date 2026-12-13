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

fn dir_has_xbox360_cues(dir: &Path) -> bool {
    if dir.join("$SystemUpdate").exists() {
        return true;
    }
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                let low = ext.to_ascii_lowercase();
                if low == "xex" || low == "dvd" {
                    return true;
                }
            }
        }
    }
    false
}

fn read_slice_at(file: &mut fs::File, offset: u64, len: usize) -> Vec<u8> {
    use std::io::{Read, Seek, SeekFrom};
    if file.seek(SeekFrom::Start(offset)).is_err() {
        return Vec::new();
    }
    let mut buf = vec![0u8; len];
    let n = file.read(&mut buf).unwrap_or(0);
    buf.truncate(n);
    buf
}

fn bytes_contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Inspects an `.iso` (plus sibling files and binary magic) to classify whether it
/// belongs to a retro console (`"xbox360"`, `"gamecube-wii"`, `"psp"`, `"ps2"`, `"ps1"`)
/// or is a PC Windows ISO (`None`).
pub fn classify_iso_console(iso_path: &Path, install_dir: &Path) -> Option<&'static str> {
    let fname = iso_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    // 1. Filename / extension cues that are unambiguous
    if fname.ends_with(".nkit.iso")
        || fname.ends_with(".rvz")
        || fname.ends_with(".wbfs")
        || fname.ends_with(".gcm")
        || fname.ends_with(".gcz")
        || fname.ends_with(".ciso")
        || fname.contains("(wii)")
        || fname.contains("(gamecube)")
    {
        return Some("gamecube-wii");
    }

    // 2. Sibling folder cues for Xbox 360 (.dvd, .xex, $SystemUpdate)
    if dir_has_xbox360_cues(install_dir)
        || iso_path
            .parent()
            .map(dir_has_xbox360_cues)
            .unwrap_or(false)
    {
        return Some("xbox360");
    }

    // 3. Binary header / magic inspection (< 1 ms, bounded reads)
    if let Ok(mut f) = fs::File::open(iso_path) {
        let head = read_slice_at(&mut f, 0, 64);
        if head.len() >= 0x20 {
            // Wii disc magic at 0x18: 5D 1C 9E A3
            if &head[0x18..0x1C] == [0x5D, 0x1C, 0x9E, 0xA3] {
                return Some("gamecube-wii");
            }
            // GameCube disc magic at 0x1C: C2 33 9F 3D
            if &head[0x1C..0x20] == [0xC2, 0x33, 0x9F, 0x3D] {
                return Some("gamecube-wii");
            }
        }

        // Xbox / Xbox 360 XGD magic at known partition offsets
        for off in [0x0001_0000u64, 0x0004_0000, 0x0209_0000, 0x0FD9_0000, 0x1831_0000] {
            let sig = read_slice_at(&mut f, off, 32);
            if bytes_contains(&sig, b"MICROSOFT*XBOX*MEDIA") {
                return Some("xbox360");
            }
        }

        // ISO9660 primary volume descriptor + root directory (32 KB .. 256 KB)
        let iso_region = read_slice_at(&mut f, 0x8000, 224 * 1024);
        if !iso_region.is_empty() {
            if bytes_contains(&iso_region, b"PSP_GAME")
                || bytes_contains(&iso_region, b"UMD_DATA.BIN")
            {
                return Some("psp");
            }
            if bytes_contains(&iso_region, b"BOOT2")
                || bytes_contains(&iso_region, b"cdrom0:")
                || bytes_contains(&iso_region, b"SLUS_")
                || bytes_contains(&iso_region, b"SLES_")
                || bytes_contains(&iso_region, b"SCUS_")
                || bytes_contains(&iso_region, b"SLPM_")
            {
                return Some("ps2");
            }
            if bytes_contains(&iso_region, b"PLAYSTATION")
                && !bytes_contains(&iso_region, b"SETUP.EXE")
            {
                return Some("ps1");
            }
        }
    }

    // 4. Fallback filename cues when header didn't match PC-like markers
    if fname.contains("xbox360") || fname.contains("xbox 360") || fname.contains(".360.") || fname.contains("x360") {
        return Some("xbox360");
    }
    if fname.contains("(psp)") || fname.contains("[psp]") {
        return Some("psp");
    }
    if fname.contains("(ps2)") || fname.contains("[ps2]") {
        return Some("ps2");
    }
    if fname.contains("(ps1)") || fname.contains("(psx)") || fname.contains("[ps1]") {
        return Some("ps1");
    }

    None
}

/// Scans `install_dir` for unambiguous console ROMs or console ISOs, returning
/// `(console_slug, rom_path)` matching keys in `emulators-registry.json`.
pub fn detect_non_pc_rom(install_dir: &Path) -> Option<(&'static str, PathBuf)> {
    const EXT_CONSOLE_MAP: &[(&str, &str)] = &[
        (".xex", "xbox360"),
        (".rvz", "gamecube-wii"),
        (".wbfs", "gamecube-wii"),
        (".gcm", "gamecube-wii"),
        (".gcz", "gamecube-wii"),
        (".ciso", "gamecube-wii"),
        (".z64", "n64"),
        (".n64", "n64"),
        (".v64", "n64"),
        (".nds", "nds"),
        (".dsi", "nds"),
        (".gba", "gba"),
        (".gbc", "game-boy"),
        (".gb", "game-boy"),
        (".sfc", "snes"),
        (".smc", "snes"),
        (".nes", "nes"),
        (".cso", "psp"),
        (".cdi", "dreamcast"),
        (".gdi", "dreamcast"),
        (".md", "mega-drive"),
        (".gen", "mega-drive"),
        (".pbp", "ps1"),
    ];

    for (ext, console) in EXT_CONSOLE_MAP {
        if let Some(p) = find_rom_file(install_dir, &[(*ext).to_string()]) {
            return Some((*console, p));
        }
    }

    if let Some(iso_path) = find_rom_file(install_dir, &[".iso".to_string()]) {
        if let Some(console) = classify_iso_console(&iso_path, install_dir) {
            return Some((console, iso_path));
        }
    }

    if let Some(chd_or_cue) = find_rom_file(install_dir, &[".chd".to_string(), ".cue".to_string()]) {
        let lower = chd_or_cue.to_string_lossy().to_ascii_lowercase();
        let console = if lower.contains("dreamcast") {
            "dreamcast"
        } else if lower.contains("ps2") || lower.contains("playstation 2") {
            "ps2"
        } else if lower.contains("psp") {
            "psp"
        } else {
            "ps1"
        };
        return Some((console, chd_or_cue));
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

    #[test]
    fn classifies_console_isos_vs_pc_isos() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hextapp_iso_cls_{unique}"));
        fs::create_dir_all(&dir).unwrap();

        // 1. Wii magic at 0x18
        let wii_iso = dir.join("game_wii.iso");
        let mut wii_bytes = vec![0u8; 64];
        wii_bytes[0x18..0x1C].copy_from_slice(&[0x5D, 0x1C, 0x9E, 0xA3]);
        fs::write(&wii_iso, wii_bytes).unwrap();
        assert_eq!(classify_iso_console(&wii_iso, &dir), Some("gamecube-wii"));

        // 2. GameCube magic at 0x1C
        let gc_iso = dir.join("game_gc.iso");
        let mut gc_bytes = vec![0u8; 64];
        gc_bytes[0x1C..0x20].copy_from_slice(&[0xC2, 0x33, 0x9F, 0x3D]);
        fs::write(&gc_iso, gc_bytes).unwrap();
        assert_eq!(classify_iso_console(&gc_iso, &dir), Some("gamecube-wii"));

        // 3. PC Scene ISO (no console magic/cues)
        let pc_iso = dir.join("codex-ben.10.iso");
        fs::write(&pc_iso, vec![0u8; 128]).unwrap();
        assert_eq!(classify_iso_console(&pc_iso, &dir), None);

        // 4. Xbox 360 via .dvd sibling cue
        let x360_dir = dir.join("x360");
        fs::create_dir_all(&x360_dir).unwrap();
        let x360_iso = x360_dir.join("mkke.iso");
        fs::write(&x360_iso, vec![0u8; 64]).unwrap();
        fs::write(x360_dir.join("mkke.dvd"), b"LayerBreak=1913760").unwrap();
        assert_eq!(classify_iso_console(&x360_iso, &x360_dir), Some("xbox360"));

        let _ = fs::remove_dir_all(&dir);
    }
}
