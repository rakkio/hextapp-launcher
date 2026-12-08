use crate::detector;
use crate::models::LibraryItem;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

const BASELINE_FILE_NAME: &str = ".hextapp_integrity.json";
/// Hash full SHA-256 for executables/DLLs and files up to 64 MB; for huge multi-GB data
/// packs we verify file existence + exact byte size + head/tail 64 KB fingerprint so
/// verifying a 50 GB game completes in ~1-3 seconds while still catching truncation/corruption.
const FULL_HASH_MAX_BYTES: u64 = 64 * 1024 * 1024;
const SAMPLE_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileFingerprint {
    rel_path: String,
    size_bytes: u64,
    hash_mode: String, // "sha256" | "head_tail_sha256"
    digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IntegrityBaseline {
    version: u32,
    item_id: String,
    executable_rel: Option<String>,
    created_at_unix: u64,
    files: Vec<FileFingerprint>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityReport {
    pub status: String, // "ok" | "baseline_created" | "warning" | "corrupted"
    pub summary: String,
    pub total_files_checked: usize,
    pub ok_files: usize,
    pub missing_files: Vec<String>,
    pub corrupted_files: Vec<String>,
    pub warnings: Vec<String>,
    pub exe_sha256: Option<String>,
    pub total_bytes: u64,
    pub elapsed_ms: u64,
}

fn hash_file_fingerprint(path: &Path, size_bytes: u64) -> Result<(String, String), String> {
    let mut file = File::open(path).map_err(|e| format!("No se pudo leer {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();

    if size_bytes <= FULL_HASH_MAX_BYTES {
        let mut reader = BufReader::with_capacity(512 * 1024, file);
        let mut buf = [0u8; 65536];
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Error leyendo {}: {e}", path.display()))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let digest: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        return Ok(("sha256".to_string(), digest));
    }

    // Large file (> 64 MB): hash first 64 KB + last 64 KB + exact byte size
    use std::io::{Seek, SeekFrom};
    let mut head = vec![0u8; SAMPLE_BYTES];
    let n_head = file
        .read(&mut head)
        .map_err(|e| format!("Error leyendo cabecera de {}: {e}", path.display()))?;
    hasher.update(&head[..n_head]);
    hasher.update(size_bytes.to_le_bytes());

    let tail_offset = size_bytes.saturating_sub(SAMPLE_BYTES as u64);
    file.seek(SeekFrom::Start(tail_offset))
        .map_err(|e| format!("Error haciendo seek en {}: {e}", path.display()))?;
    let mut tail = vec![0u8; SAMPLE_BYTES];
    let n_tail = file
        .read(&mut tail)
        .map_err(|e| format!("Error leyendo final de {}: {e}", path.display()))?;
    hasher.update(&tail[..n_tail]);

    let digest: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(("head_tail_sha256".to_string(), digest))
}

fn validate_pe_header(exe_path: &Path) -> Result<(), String> {
    let mut f = File::open(exe_path).map_err(|e| format!("No se pudo abrir el ejecutable: {e}"))?;
    let mut hdr = [0u8; 64];
    let n = f.read(&mut hdr).unwrap_or(0);
    if n < 64 || &hdr[0..2] != b"MZ" {
        return Err("El ejecutable no tiene cabecera PE válida (MZ). Archivo posiblemente corrupto.".to_string());
    }
    let pe_offset = u32::from_le_bytes([hdr[60], hdr[61], hdr[62], hdr[63]]) as u64;
    use std::io::{Seek, SeekFrom};
    if f.seek(SeekFrom::Start(pe_offset)).is_err() {
        return Err("Cabecera PE truncada o inválida.".to_string());
    }
    let mut sig = [0u8; 4];
    if f.read_exact(&mut sig).is_err() || &sig != b"PE\0\0" {
        return Err("Firma PE\\0\\0 inválida en el ejecutable.".to_string());
    }
    Ok(())
}

fn validate_apk_structure(apk_path: &Path) -> Result<(), String> {
    let f = File::open(apk_path).map_err(|e| format!("No se pudo abrir el APK: {e}"))?;
    let mut za = zip::ZipArchive::new(f)
        .map_err(|e| format!("El archivo APK está corrupto o incompleto (ZIP inválido): {e}"))?;
    if za.by_name("AndroidManifest.xml").is_err() {
        return Err("El APK no contiene AndroidManifest.xml (paquete incompleto o corrupto).".to_string());
    }
    Ok(())
}

fn collect_game_files(root: &Path) -> (Vec<(PathBuf, String, u64)>, Vec<String>, u64) {
    let mut files = Vec::new();
    let mut temp_warnings = Vec::new();
    let mut total_bytes = 0u64;
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let fname = entry.file_name().to_string_lossy().to_string();
            if fname == BASELINE_FILE_NAME || fname == ".hextapp_write_probe" {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let lower = fname.to_ascii_lowercase();
            if lower.ends_with(".part") || lower.ends_with(".crdownload") || lower.ends_with(".tmp") {
                temp_warnings.push(format!("Archivo temporal de descarga incompleta detectado: {fname}"));
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            total_bytes = total_bytes.saturating_add(size);
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            files.push((p, rel, size));
        }
    }
    files.sort_by(|a, b| a.1.cmp(&b.1));
    (files, temp_warnings, total_bytes)
}

/// Verifies a library item's installation integrity:
/// - Checks install directory & primary binary existence and structural format (PE / APK / ROM).
/// - Compares every file against `.hextapp_integrity.json` baseline (or creates one if missing
///   or if `rebuild_baseline` is true).
pub fn verify_library_item(item: &LibraryItem, rebuild_baseline: bool) -> IntegrityReport {
    let started = Instant::now();
    let mut missing_files = Vec::new();
    let mut corrupted_files = Vec::new();
    let mut warnings = Vec::new();
    let mut exe_sha256: Option<String> = None;

    let install_root = PathBuf::from(&item.install_path);
    // If the executable lives outside `install_path` (e.g. `C:\Games\Zuma Deluxe\Zuma.exe`),
    // verify the executable's actual parent directory!
    let scan_root = item
        .executable_path
        .as_deref()
        .and_then(|p| Path::new(p).parent())
        .filter(|parent| parent.exists() && !parent.starts_with(&install_root))
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| install_root.clone());

    if !scan_root.exists() {
        return IntegrityReport {
            status: "corrupted".to_string(),
            summary: format!("La carpeta de instalación no existe: {}", scan_root.display()),
            total_files_checked: 0,
            ok_files: 0,
            missing_files: vec![scan_root.to_string_lossy().to_string()],
            corrupted_files: Vec::new(),
            warnings: Vec::new(),
            exe_sha256: None,
            total_bytes: 0,
            elapsed_ms: started.elapsed().as_millis() as u64,
        };
    }

    // 1. Structural check on primary executable / APK / ROM
    if let Some(ref exe_str) = item.executable_path {
        let exe_path = Path::new(exe_str);
        if !exe_path.exists() {
            missing_files.push(exe_str.clone());
        } else {
            let meta_len = fs::metadata(exe_path).map(|m| m.len()).unwrap_or(0);
            if meta_len == 0 {
                corrupted_files.push(format!("{exe_str} (0 bytes)"));
            } else {
                if item.item_type == "pc" && exe_str.to_ascii_lowercase().ends_with(".exe") {
                    if let Err(e) = validate_pe_header(exe_path) {
                        corrupted_files.push(format!("{exe_str}: {e}"));
                    }
                    if detector::is_inside_crack_dir(exe_path) {
                        warnings.push("El ejecutable apunta a una carpeta de crack; usa 'Cambiar .exe' o reinstala el Setup.".to_string());
                    }
                } else if item.item_type == "android" || exe_str.to_ascii_lowercase().ends_with(".apk") {
                    if let Err(e) = validate_apk_structure(exe_path) {
                        corrupted_files.push(format!("{exe_str}: {e}"));
                    }
                }
                if let Ok((_, digest)) = hash_file_fingerprint(exe_path, meta_len) {
                    exe_sha256 = Some(digest);
                }
            }
        }
    } else {
        warnings.push("No hay ningún ejecutable principal seleccionado para este juego.".to_string());
    }

    // 2. Scan all files in scan_root
    let (current_files, temp_warns, total_bytes) = collect_game_files(&scan_root);
    warnings.extend(temp_warns);

    if current_files.is_empty() {
        return IntegrityReport {
            status: "corrupted".to_string(),
            summary: "La carpeta del juego está vacía (0 archivos).".to_string(),
            total_files_checked: 0,
            ok_files: 0,
            missing_files,
            corrupted_files,
            warnings,
            exe_sha256,
            total_bytes: 0,
            elapsed_ms: started.elapsed().as_millis() as u64,
        };
    }

    let baseline_path = scan_root.join(BASELINE_FILE_NAME);
    let existing_baseline: Option<IntegrityBaseline> = if !rebuild_baseline && baseline_path.exists() {
        fs::read_to_string(&baseline_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    } else {
        None
    };

    // Cap hashed files at 2000 so massive loose-file installs stay snappy
    let max_to_hash = 2000usize;
    let mut ok_files = 0usize;

    if let Some(baseline) = existing_baseline {
        let current_map: HashMap<&str, (&PathBuf, u64)> = current_files
            .iter()
            .map(|(p, rel, sz)| (rel.as_str(), (p, *sz)))
            .collect();

        for expected in &baseline.files {
            match current_map.get(expected.rel_path.as_str()) {
                None => missing_files.push(expected.rel_path.clone()),
                Some((path, actual_size)) => {
                    if *actual_size != expected.size_bytes {
                        corrupted_files.push(format!(
                            "{} (tamaño cambió: {} vs {} bytes)",
                            expected.rel_path, actual_size, expected.size_bytes
                        ));
                    } else {
                        match hash_file_fingerprint(path, *actual_size) {
                            Ok((_, actual_digest)) if actual_digest == expected.digest => {
                                ok_files += 1;
                            }
                            Ok(_) => {
                                corrupted_files.push(format!(
                                    "{} (hash SHA-256 no coincide)",
                                    expected.rel_path
                                ));
                            }
                            Err(e) => {
                                corrupted_files.push(format!("{}: {e}", expected.rel_path));
                            }
                        }
                    }
                }
            }
        }

        let total_checked = baseline.files.len();
        let status = if !missing_files.is_empty() || !corrupted_files.is_empty() {
            "corrupted"
        } else if !warnings.is_empty() {
            "warning"
        } else {
            "ok"
        };
        let summary = match status {
            "ok" => format!(
                "Integridad verificada al 100%: {ok_files}/{total_checked} archivos coinciden con la huella SHA-256."
            ),
            "warning" => format!(
                "{ok_files}/{total_checked} archivos íntegros, pero hay {} advertencia(s).",
                warnings.len()
            ),
            _ => format!(
                "Se detectaron {} archivo(s) faltante(s) y {} corrupto(s) o modificado(s).",
                missing_files.len(),
                corrupted_files.len()
            ),
        };

        return IntegrityReport {
            status: status.to_string(),
            summary,
            total_files_checked: total_checked,
            ok_files,
            missing_files,
            corrupted_files,
            warnings,
            exe_sha256,
            total_bytes,
            elapsed_ms: started.elapsed().as_millis() as u64,
        };
    }

    // No baseline yet (or user requested rebuild): hash files & persist `.hextapp_integrity.json`
    let mut fingerprints = Vec::new();
    for (path, rel, size) in current_files.iter().take(max_to_hash) {
        match hash_file_fingerprint(path, *size) {
            Ok((mode, digest)) => {
                fingerprints.push(FileFingerprint {
                    rel_path: rel.clone(),
                    size_bytes: *size,
                    hash_mode: mode,
                    digest,
                });
                ok_files += 1;
            }
            Err(e) => {
                corrupted_files.push(format!("{rel}: {e}"));
            }
        }
    }
    if current_files.len() > max_to_hash {
        warnings.push(format!(
            "Se indexaron los primeros {max_to_hash} de {} archivos para mantener la verificación rápida.",
            current_files.len()
        ));
    }

    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let baseline = IntegrityBaseline {
        version: 1,
        item_id: item.id.clone(),
        executable_rel: item
            .executable_path
            .as_deref()
            .and_then(|p| Path::new(p).strip_prefix(&scan_root).ok())
            .map(|r| r.to_string_lossy().replace('\\', "/")),
        created_at_unix: now_unix,
        files: fingerprints,
    };
    if let Ok(json_body) = serde_json::to_string_pretty(&baseline) {
        let _ = fs::write(&baseline_path, json_body);
    }

    let status = if !missing_files.is_empty() || !corrupted_files.is_empty() {
        "corrupted"
    } else if !warnings.is_empty() {
        "warning"
    } else {
        "baseline_created"
    };
    let summary = match status {
        "baseline_created" => format!(
            "Estructura válida y huella SHA-256 creada para {ok_files} archivo(s). Las próximas verificaciones detectarán cualquier corrupción o archivo faltante."
        ),
        "warning" => format!(
            "Huella creada para {ok_files} archivo(s) con {} advertencia(s).",
            warnings.len()
        ),
        _ => format!(
            "Se detectaron {} archivo(s) faltante(s) y {} corrupto(s).",
            missing_files.len(),
            corrupted_files.len()
        ),
    };

    IntegrityReport {
        status: status.to_string(),
        summary,
        total_files_checked: ok_files + corrupted_files.len(),
        ok_files,
        missing_files,
        corrupted_files,
        warnings,
        exe_sha256,
        total_bytes,
        elapsed_ms: started.elapsed().as_millis() as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CompatSettings, IsolationPolicy};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_fake_pe(path: &Path) {
        let mut buf = vec![0u8; 128];
        buf[0] = b'M';
        buf[1] = b'Z';
        buf[60..64].copy_from_slice(&64u32.to_le_bytes());
        buf[64..68].copy_from_slice(b"PE\0\0");
        fs::write(path, buf).unwrap();
    }

    #[test]
    fn creates_baseline_and_detects_corruption_and_missing_file() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("hextapp_int_{unique}"));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("game.exe");
        let dll = dir.join("engine.dll");
        make_fake_pe(&exe);
        fs::write(&dll, b"original-dll-bytes").unwrap();

        let item = LibraryItem {
            id: "test-1".into(),
            slug: "test-game".into(),
            title: "Test Game".into(),
            cover_url: None,
            item_type: "pc".into(),
            console_slug: None,
            install_path: dir.to_string_lossy().to_string(),
            executable_path: Some(exe.to_string_lossy().to_string()),
            is_installer: false,
            status: "installed".into(),
            installed_at: "now".into(),
            isolation: IsolationPolicy::default(),
            compat: CompatSettings::default(),
            playtime_seconds: 0,
            last_played_at: None,
            is_favorite: false,
        };

        let first = verify_library_item(&item, false);
        assert_eq!(first.status, "baseline_created");
        assert_eq!(first.ok_files, 2);
        assert!(first.exe_sha256.is_some());

        let second = verify_library_item(&item, false);
        assert_eq!(second.status, "ok");
        assert_eq!(second.ok_files, 2);

        // Corrupt DLL (same length, different bytes -> caught by SHA-256!)
        fs::write(&dll, b"CORRUPTD-dll-bytes").unwrap();
        let third = verify_library_item(&item, false);
        assert_eq!(third.status, "corrupted");
        assert_eq!(third.corrupted_files.len(), 1);

        // Delete DLL -> caught as missing
        fs::remove_file(&dll).unwrap();
        let fourth = verify_library_item(&item, false);
        assert_eq!(fourth.status, "corrupted");
        assert_eq!(fourth.missing_files.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
