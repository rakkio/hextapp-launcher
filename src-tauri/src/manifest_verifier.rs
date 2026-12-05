use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCheckIssue {
    pub path: String,
    pub expected_size: u64,
    pub actual_size: u64,
    pub expected_sha256: String,
    pub actual_sha256: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestVerifyReport {
    pub ok: bool,
    pub total_files: usize,
    pub verified_files: usize,
    pub missing_files: Vec<FileCheckIssue>,
    pub corrupted_files: Vec<FileCheckIssue>,
    pub bytes_to_repair: u64,
    pub p2p_magnet: Option<String>,
    pub http_mirrors: Vec<String>,
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("Failed to open {}: {}", path.display(), e))?;
    let mut reader = BufReader::with_capacity(1024 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Read error on {}: {}", path.display(), e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{:02x}", b)).collect())
}

fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    let mut out = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(c) => out.push(c),
            Component::CurDir => {}
            _ => return None, // Reject path traversal (.., root, prefix)
        }
    }
    Some(out)
}

#[tauri::command]
pub async fn verify_chunk_sha256(file_path: String, expected_sha256: String) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        let actual = sha256_file(Path::new(&file_path))?;
        Ok(actual.eq_ignore_ascii_case(expected_sha256.trim()))
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn verify_install_manifest(
    install_dir: String,
    manifest: serde_json::Value,
) -> Result<ManifestVerifyReport, String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(&install_dir);
        if !root.exists() {
            return Err(format!("Install directory does not exist: {}", install_dir));
        }

        let files_arr = manifest
            .get("files")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "Manifest missing 'files' array".to_string())?;

        let mut verified_files = 0usize;
        let mut missing_files = Vec::new();
        let mut corrupted_files = Vec::new();
        let mut bytes_to_repair = 0u64;

        for entry in files_arr {
            // Supports both compact v2.1 tuple [path, size, sha256] and verbose object {path, size, sha256}
            let (rel_path, exp_size, exp_sha) = if let Some(arr) = entry.as_array() {
                if arr.len() < 3 {
                    continue;
                }
                (
                    arr[0].as_str().unwrap_or("").to_string(),
                    arr[1].as_u64().unwrap_or(0),
                    arr[2].as_str().unwrap_or("").to_string(),
                )
            } else if let Some(obj) = entry.as_object() {
                (
                    obj.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    obj.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                    obj.get("sha256").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                )
            } else {
                continue;
            };

            if rel_path.is_empty() {
                continue;
            }

            let target = match safe_join(&root, &rel_path) {
                Some(p) => p,
                None => continue,
            };

            if !target.exists() {
                bytes_to_repair += exp_size;
                missing_files.push(FileCheckIssue {
                    path: rel_path,
                    expected_size: exp_size,
                    actual_size: 0,
                    expected_sha256: exp_sha,
                    actual_sha256: String::new(),
                    reason: "missing".into(),
                });
                continue;
            }

            let actual_size = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
            if exp_size > 0 && actual_size != exp_size {
                bytes_to_repair += exp_size;
                corrupted_files.push(FileCheckIssue {
                    path: rel_path,
                    expected_size: exp_size,
                    actual_size,
                    expected_sha256: exp_sha,
                    actual_sha256: String::new(),
                    reason: "size_mismatch".into(),
                });
                continue;
            }

            if !exp_sha.is_empty() {
                match sha256_file(&target) {
                    Ok(actual_sha) if actual_sha.eq_ignore_ascii_case(&exp_sha) => {
                        verified_files += 1;
                    }
                    Ok(actual_sha) => {
                        bytes_to_repair += exp_size;
                        corrupted_files.push(FileCheckIssue {
                            path: rel_path,
                            expected_size: exp_size,
                            actual_size,
                            expected_sha256: exp_sha,
                            actual_sha256: actual_sha,
                            reason: "hash_mismatch".into(),
                        });
                    }
                    Err(err) => {
                        bytes_to_repair += exp_size;
                        corrupted_files.push(FileCheckIssue {
                            path: rel_path,
                            expected_size: exp_size,
                            actual_size,
                            expected_sha256: exp_sha,
                            actual_sha256: String::new(),
                            reason: err,
                        });
                    }
                }
            } else {
                verified_files += 1;
            }
        }

        let p2p_magnet = manifest
            .get("p2p")
            .and_then(|p| p.get("magnet"))
            .and_then(|m| m.as_str())
            .map(|s| s.to_string());

        let http_mirrors = manifest
            .get("mirrors")
            .and_then(|m| m.get("http"))
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let total_files = verified_files + missing_files.len() + corrupted_files.len();
        Ok(ManifestVerifyReport {
            ok: missing_files.is_empty() && corrupted_files.is_empty(),
            total_files,
            verified_files,
            missing_files,
            corrupted_files,
            bytes_to_repair,
            p2p_magnet,
            http_mirrors,
        })
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn fetch_remote_manifest(
    api_base: String,
    slug: String,
) -> Result<serde_json::Value, String> {
    let base = api_base.trim_end_matches('/');
    let url = format!("{}/api/manifests/{}", base, slug.trim());
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Manifest HTTP {}", resp.status()));
    }
    resp.json::<serde_json::Value>()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn fetch_remote_security_badge(
    api_base: String,
    slug: String,
) -> Result<serde_json::Value, String> {
    let base = api_base.trim_end_matches('/');
    let url = format!("{}/api/manifests/{}/security", base, slug.trim());
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Security API HTTP {}", resp.status()));
    }
    resp.json::<serde_json::Value>()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn report_dead_http_mirror(api_base: String, slug: String) -> Result<bool, String> {
    let base = api_base.trim_end_matches('/');
    let url = format!("{}/api/manifests/{}/report-dead", base, slug.trim());
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .post(&url)
        .json(&serde_json::json!({ "slug": slug, "source": "hextapp-launcher" }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    Ok(resp.status().is_success())
}
