use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// Returns expected total uncompressed bytes when known from archive metadata.
pub fn expected_uncompressed_bytes(archive_path: &Path) -> u64 {
    let ext = archive_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "nx6r" {
        if let Ok(info) = nexus_compress::nx6r::read_info(archive_path) {
            return info.raw_total_bytes;
        }
    }
    fs::metadata(archive_path).map(|m| m.len()).unwrap_or(0)
}

/// Computes current total bytes written inside `dir` for real extraction progress tracking.
pub fn dir_size_bytes(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(md) = entry.metadata() {
                total = total.saturating_add(md.len());
            }
        }
    }
    total
}

/// Detects archive type from magic bytes first, then falls back to file extension.
fn detect_archive_format(archive_path: &Path) -> Result<&'static str, String> {
    let ext = archive_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if let Ok(mut f) = File::open(archive_path) {
        use std::io::Read;
        let mut magic = [0u8; 6];
        let n = f.read(&mut magic).unwrap_or(0);
        if n >= 4 && (magic[..4].eq_ignore_ascii_case(b"<!DO") || magic[..4].eq_ignore_ascii_case(b"<htm")) {
            return Err("Downloaded file is an HTML web page, not a game archive.".to_string());
        }
        if n >= 4 && &magic[..4] == b"NXS\0" {
            return Ok("nx6r");
        }
        if n >= 4 && &magic[..4] == b"NXS6" {
            return Ok("nxs6");
        }
        if n >= 4 && &magic[..4] == b"NXAR" {
            return Ok("nxar");
        }
        if n >= 4 && &magic[..4] == b"PK\x03\x04" {
            if ext == "apk" {
                return Ok("apk");
            }
            // Even if a mirror saved an APK with .zip or generic extension, detect AndroidManifest.xml at root.
            if let Ok(zf) = File::open(archive_path) {
                if let Ok(mut za) = zip::ZipArchive::new(zf) {
                    if za.by_name("AndroidManifest.xml").is_ok() {
                        return Ok("apk");
                    }
                }
            }
            return Ok("zip");
        }
        if n >= 6 && &magic[..6] == b"7z\xBC\xAF\x27\x1C" {
            return Ok("7z");
        }
        if n >= 4 && &magic[..4] == b"Rar!" {
            return Ok("rar");
        }
    }

    match ext.as_str() {
        "apk" => Ok("apk"),
        "nx6r" => Ok("nx6r"),
        "nxar" => Ok("nxar"),
        "nxs6" | "nxs" => Ok("nxs6"),
        "zip" => Ok("zip"),
        "7z" => Ok("7z"),
        "rar" => Ok("rar"),
        "iso" => Ok("iso"),
        other => Err(format!("Unsupported archive format: .{other}")),
    }
}

/// Extracts any supported archive (.nx6r, .nxs6, .nxar, .zip, .7z, or preserves .apk) into `output_dir`.
/// Uses the embedded `nexus_compress` crate natively for all Nexus formats.
pub fn extract_archive(archive_path: &Path, output_dir: &Path) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(output_dir).map_err(|e| format!("Failed to create output dir: {e}"))?;

    match detect_archive_format(archive_path)? {
        "apk" => {
            let fname = archive_path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| {
                    if n.to_ascii_lowercase().ends_with(".apk") {
                        n.to_string()
                    } else {
                        format!("{n}.apk")
                    }
                })
                .unwrap_or_else(|| "app.apk".to_string());
            let dest = output_dir.join(fname);
            fs::copy(archive_path, &dest).map_err(|e| format!("Failed to copy APK: {e}"))?;
            Ok(vec![dest])
        }
        "nx6r" => nexus_compress::nx6r::unpack_nx6r(archive_path, output_dir)
            .map_err(|e| format!("NX6R extraction failed: {e}")),
        "nxar" => {
            let res = nexus_compress::nxar::decompress_directory_from_path(archive_path, output_dir)
                .map_err(|e| format!("NXAR extraction failed: {e}"))?;
            Ok(res
                .entries
                .into_iter()
                .map(|entry| output_dir.join(entry.path))
                .collect())
        }
        "nxs6" => extract_solid_archive(archive_path, output_dir),
        "zip" => extract_zip(archive_path, output_dir),
        "7z" => {
            if let Err(err) = sevenz_rust::decompress_file(archive_path, output_dir) {
                if extract_with_7z_cli(archive_path, output_dir).is_ok()
                    || extract_with_bsdtar(archive_path, output_dir, "7z").is_ok()
                {
                    return collect_files(output_dir);
                }
                return Err(format!("7z extraction failed: {err}"));
            }
            collect_files(output_dir)
        }
        "rar" => {
            if extract_with_7z_cli(archive_path, output_dir).is_ok()
                || extract_with_unrar(archive_path, output_dir).is_ok()
            {
                return collect_files(output_dir);
            }
            extract_with_bsdtar(archive_path, output_dir, "RAR")
        }
        "iso" => extract_iso(archive_path, output_dir),
        other => Err(format!("Unsupported archive format: .{other}")),
    }
}

fn extract_with_bsdtar(archive_path: &Path, output_dir: &Path, label: &str) -> Result<Vec<PathBuf>, String> {
    let mut cmd = std::process::Command::new("tar");
    cmd.arg("-xf").arg(archive_path).arg("-C").arg(output_dir);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Failed to run tar for {label}: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{label} extraction failed: {}", stderr.trim()));
    }
    collect_files(output_dir)
}

fn extract_with_7z_cli(archive_path: &Path, output_dir: &Path) -> Result<(), String> {
    let candidates: &[&str] = &[
        "7z",
        r"C:\Program Files\7-Zip\7z.exe",
        r"C:\Program Files (x86)\7-Zip\7z.exe",
        r"C:\Program Files\NVIDIA Corporation\NVIDIA App\7z.exe",
    ];
    let out_arg = format!("-o{}", output_dir.display());
    for bin in candidates {
        let mut cmd = std::process::Command::new(bin);
        cmd.arg("x").arg("-y").arg(&out_arg).arg(archive_path);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                return Ok(());
            }
        }
    }
    Err("7z CLI not available or failed".to_string())
}

fn extract_with_unrar(archive_path: &Path, output_dir: &Path) -> Result<(), String> {
    let candidates: &[&str] = &[
        "unrar",
        r"C:\Program Files\WinRAR\UnRAR.exe",
        r"C:\Program Files (x86)\WinRAR\UnRAR.exe",
    ];
    let mut dest = output_dir.to_string_lossy().to_string();
    if !dest.ends_with('\\') && !dest.ends_with('/') {
        dest.push(std::path::MAIN_SEPARATOR);
    }
    for bin in candidates {
        let mut cmd = std::process::Command::new(bin);
        cmd.arg("x").arg("-y").arg("-o+").arg(archive_path).arg(&dest);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                return Ok(());
            }
        }
    }
    Err("UnRAR not available or failed".to_string())
}

fn is_secondary_rar_volume(name_lower: &str) -> bool {
    if !name_lower.ends_with(".rar") {
        return false;
    }
    let stem = &name_lower[..name_lower.len() - 4];
    if let Some(pos) = stem.rfind(".part") {
        let digits = &stem[pos + 5..];
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            return digits.parse::<u32>().map(|n| n > 1).unwrap_or(false);
        }
    }
    false
}

/// Recursively unpacks nested archives (.rar, .7z, .zip, .nx6r, .nxs6, .nxs) and
/// PC-only .iso files (when `should_extract_iso(path)` returns true) up to 2 passes.
/// Console ISOs (Xbox 360, Wii, GameCube, PS2, PSP, PS1) and APKs are never unpacked.
pub fn unpack_nested_archives<F>(root: &Path, delete_after: bool, should_extract_iso: F) -> usize
where
    F: Fn(&Path) -> bool,
{
    let mut extracted_count = 0usize;
    let mut attempted: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();

    for _pass in 0..2 {
        let mut found_archives: Vec<PathBuf> = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = fs::read_dir(&dir) else { continue };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if attempted.contains(&p) {
                    continue;
                }
                let name_lower = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if is_secondary_rar_volume(&name_lower) {
                    continue;
                }
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let is_nested = match ext.as_str() {
                    "rar" | "7z" | "nx6r" | "nxs6" | "nxs" | "nxar" => true,
                    "zip" => {
                        // Only unpack nested .zip if it's large (> 5 MB) so tiny asset zips inside games stay intact
                        fs::metadata(&p).map(|m| m.len() >= 5 * 1024 * 1024).unwrap_or(false)
                    }
                    "iso" => should_extract_iso(&p),
                    _ => false,
                };
                if is_nested {
                    found_archives.push(p);
                }
            }
        }

        if found_archives.is_empty() {
            break;
        }

        let mut extracted_this_pass = 0usize;
        for arc in found_archives {
            attempted.insert(arc.clone());
            let target_dir = arc.parent().unwrap_or(root).to_path_buf();
            if extract_archive(&arc, &target_dir).is_ok() {
                extracted_count += 1;
                extracted_this_pass += 1;
                if delete_after {
                    let name_lower = arc
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    // If this was .part1.rar / .part01.rar, also clean sibling .partN.rar volumes
                    if name_lower.ends_with(".rar") {
                        let stem = &name_lower[..name_lower.len() - 4];
                        if let Some(pos) = stem.rfind(".part") {
                            let prefix = &stem[..pos + 5];
                            if let Ok(rd) = fs::read_dir(&target_dir) {
                                for entry in rd.flatten() {
                                    let ep = entry.path();
                                    let en = ep
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("")
                                        .to_ascii_lowercase();
                                    if en.starts_with(prefix) && en.ends_with(".rar") {
                                        let _ = fs::remove_file(&ep);
                                    }
                                }
                            }
                        }
                    }
                    let _ = fs::remove_file(&arc);
                }
            }
        }
        if extracted_this_pass == 0 {
            break;
        }
    }

    extracted_count
}

fn extract_iso(iso_path: &Path, output_dir: &Path) -> Result<Vec<PathBuf>, String> {
    // On Windows, prefer native kernel Mount-DiskImage + robocopy for ALL ISOs
    // regardless of size so hybrid ISO9660/UDF scene images never miss UDF files.
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let esc = |s: &str| s.replace('\'', "''");
        let iso_s = esc(&iso_path.to_string_lossy());
        let out_s = esc(&output_dir.to_string_lossy());
        let ps = format!(
            "$ErrorActionPreference = 'Stop'; \
             $img = Mount-DiskImage -ImagePath '{iso_s}' -PassThru; \
             try {{ \
               $drive = $null; \
               for ($i = 0; $i -lt 24 -and -not $drive; $i++) {{ \
                 Start-Sleep -Milliseconds 250; \
                 $vol = Get-Volume -DiskImage $img -ErrorAction SilentlyContinue | Select-Object -First 1; \
                 if ($vol -and $vol.DriveLetter) {{ $drive = \"$($vol.DriveLetter):\\\" }} \
               }}; \
               if (-not $drive) {{ throw 'No se pudo asignar letra de unidad a la ISO.' }}; \
               New-Item -ItemType Directory -Force -Path '{out_s}' | Out-Null; \
               & robocopy $drive '{out_s}' /E /R:1 /W:1 /NFL /NDL /NJH /NJS /NC /NS | Out-Null; \
               if ($LASTEXITCODE -ge 8) {{ throw \"robocopy falló con código $LASTEXITCODE\" }} \
             }} finally {{ \
               Dismount-DiskImage -ImagePath '{iso_s}' -ErrorAction SilentlyContinue | Out-Null \
             }}"
        );
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps]);
        cmd.creation_flags(0x0800_0000);
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let files = collect_files(output_dir)?;
                if !files.is_empty() {
                    return Ok(files);
                }
            }
        }
    }

    // Fallback 1: 7z CLI (handles ISO9660 + UDF reliably when Mount-DiskImage fails)
    if extract_with_7z_cli(iso_path, output_dir).is_ok() {
        let files = collect_files(output_dir)?;
        if !files.is_empty() {
            return Ok(files);
        }
    }

    // Fallback 2 (or non-Windows): bsdtar for standard ISO9660 images.
    let mut cmd = std::process::Command::new("tar");
    cmd.arg("-xf").arg(iso_path).arg("-C").arg(output_dir);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let files = collect_files(output_dir)?;
            if !files.is_empty() {
                return Ok(files);
            }
        }
    }

    Err("ISO extraction failed (could not mount or read ISO contents).".to_string())
}

fn extract_solid_archive(archive_path: &Path, output_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let bytes = fs::read(archive_path)
        .map_err(|e| format!("Failed to read NXS6 archive: {e}"))?;

    // Try chunked extraction first; fall back to single-stream solid decompress.
    if let Ok(names) = nexus_compress::solid_archive::extract_files_chunked(&bytes, None, output_dir)
    {
        return Ok(names.into_iter().map(|n| output_dir.join(n)).collect());
    }

    let (entries, payload) = nexus_compress::solid_archive::decompress(&bytes)
        .map_err(|e| format!("NXS6 extraction failed: {e}"))?;

    let mut extracted = Vec::with_capacity(entries.len());
    let mut offset = 0usize;
    for entry in entries {
        let len = entry.original_size as usize;
        let end = offset.saturating_add(len).min(payload.len());
        let dest = sanitize_join(output_dir, &entry.name)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Create dir failed: {e}"))?;
        }
        fs::write(&dest, &payload[offset..end])
            .map_err(|e| format!("Write extracted file failed: {e}"))?;
        extracted.push(dest);
        offset = end;
    }
    Ok(extracted)
}

fn extract_zip(archive_path: &Path, output_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let file = File::open(archive_path).map_err(|e| format!("Open zip failed: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip: {e}"))?;
    let mut out = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Zip entry error: {e}"))?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let dest = output_dir.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&dest).map_err(|e| format!("Create zip dir failed: {e}"))?;
        } else {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Create zip parent failed: {e}"))?;
            }
            let mut outfile =
                File::create(&dest).map_err(|e| format!("Create zip file failed: {e}"))?;
            io::copy(&mut entry, &mut outfile)
                .map_err(|e| format!("Extract zip file failed: {e}"))?;
            out.push(dest);
        }
    }
    Ok(out)
}

fn sanitize_join(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let clean = rel.trim_start_matches(['/', '\\']);
    let rel_path = Path::new(clean);
    for comp in rel_path.components() {
        if matches!(comp, std::path::Component::ParentDir) {
            return Err(format!("Unsafe path traversal in archive entry: {rel}"));
        }
    }
    Ok(base.join(rel_path))
}

fn collect_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let rd = fs::read_dir(&cur).map_err(|e| format!("Read dir failed: {e}"))?;
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    Ok(out)
}
