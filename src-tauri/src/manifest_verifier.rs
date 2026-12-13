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
    let trimmed_slug = slug.trim();
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|e| e.to_string())?;

    // Try fast Edge manifest cache first when targeting api.hextapp.com
    if base.contains("api.hextapp.com") {
        let edge_url = format!("http://23.239.114.233/api/manifests/{}", trimmed_slug);
        if let Ok(resp) = client
            .get(&edge_url)
            .timeout(std::time::Duration::from_secs(3))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    return Ok(json);
                }
            }
        }
    }

    let url = format!("{}/api/manifests/{}", base, trimmed_slug);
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

static GOFILE_WT_CACHE: std::sync::OnceLock<tokio::sync::Mutex<Option<(String, std::time::Instant)>>> =
    std::sync::OnceLock::new();
static GOFILE_GUEST_TOKEN_CACHE: std::sync::OnceLock<tokio::sync::Mutex<Option<(String, std::time::Instant)>>> =
    std::sync::OnceLock::new();
static GOFILE_API_BLOCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn jitter_ms(max_ms: u64) -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(137);
    if max_ms == 0 {
        0
    } else {
        nanos % max_ms
    }
}

async fn get_gofile_website_token(client: &reqwest::Client) -> String {
    let lock = GOFILE_WT_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    let mut guard = lock.lock().await;
    if let Some((ref wt, ts)) = *guard {
        if ts.elapsed() < std::time::Duration::from_secs(600) {
            return wt.clone();
        }
    }
    let mut detected = "4fd6sg89d7s6".to_string();
    if let Ok(resp) = client
        .get("https://gofile.io/dist/js/global.js")
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .timeout(std::time::Duration::from_secs(6))
        .send()
        .await
    {
        if let Ok(body) = resp.text().await {
            if let Some(pos) = body.find("appdata.wt") {
                let slice = &body[pos..body.len().min(pos + 80)];
                if let Some(q1) = slice.find('"') {
                    let rest = &slice[q1 + 1..];
                    if let Some(q2) = rest.find('"') {
                        let cand = rest[..q2].trim();
                        if cand.len() >= 8 && cand.len() <= 32 {
                            detected = cand.to_string();
                        }
                    }
                }
            }
        }
    }
    *guard = Some((detected.clone(), std::time::Instant::now()));
    detected
}

async fn ensure_gofile_guest_token(client: &reqwest::Client) -> Result<String, String> {
    let lock = GOFILE_GUEST_TOKEN_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    {
        let guard = lock.lock().await;
        if let Some((ref tok, ts)) = *guard {
            if ts.elapsed() < std::time::Duration::from_secs(1800) && !tok.is_empty() {
                return Ok(tok.clone());
            }
        }
    }

    let mut last_err = String::from("GoFile guest auth failed");
    for attempt in 0..3u32 {
        if attempt > 0 {
            let wait_ms = (1500u64 << attempt) + jitter_ms(700);
            tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
        }
        match client
            .post("https://api.gofile.io/accounts")
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .send()
            .await
        {
            Ok(resp) => {
                if resp.status().as_u16() == 429 {
                    last_err = "GoFile guest auth rate limited (429)".to_string();
                    continue;
                }
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(tok) = json
                        .get("data")
                        .and_then(|d| d.get("token"))
                        .and_then(|t| t.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        let mut guard = lock.lock().await;
                        *guard = Some((tok.to_string(), std::time::Instant::now()));
                        return Ok(tok.to_string());
                    }
                    last_err = format!("GoFile guest auth error: {}", json);
                }
            }
            Err(e) => {
                last_err = format!("GoFile guest auth error: {}", e);
            }
        }
    }
    Err(last_err)
}

pub async fn resolve_gofile_direct_url(
    client: &reqwest::Client,
    gofile_url: &str,
    cached_token: &mut Option<String>,
) -> Result<String, String> {
    let code = gofile_url
        .split("/d/")
        .nth(1)
        .and_then(|s| s.split(['/', '?', '#']).next())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Invalid GoFile URL: {}", gofile_url))?;

    if GOFILE_API_BLOCKED.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("GOFILE_API_BLOCKED: use WebView fallback".to_string());
    }

    let wt = get_gofile_website_token(client).await;
    let api_url = format!("https://api.gofile.io/contents/{}?wt={}", code, wt);
    let mut last_err = String::from("GoFile API error");

    for attempt in 0..2u32 {
        if attempt > 0 {
            let wait_ms = 2000 + jitter_ms(750);
            tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
        }
        if cached_token.is_none() {
            *cached_token = Some(ensure_gofile_guest_token(client).await?);
        }
        let token = cached_token.as_deref().unwrap_or("");
        let resp = match client
            .get(&api_url)
            .header("Authorization", format!("Bearer {}", token))
            .header("X-Website-Token", &wt)
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .header("Referer", "https://gofile.io/")
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("GoFile API request failed: {}", e);
                continue;
            }
        };

        let status_code = resp.status().as_u16();
        if status_code == 404 {
            return Err("GOFILE_DEAD: 404 Not Found".to_string());
        }
        if status_code == 401 || status_code == 403 {
            // GoFile requires premium for /contents API; fail fast so we don't burn rate-limit
            GOFILE_API_BLOCKED.store(true, std::sync::atomic::Ordering::Relaxed);
            return Err(format!("GOFILE_API_BLOCKED: HTTP {}", status_code));
        }
        if status_code == 429 || status_code >= 500 {
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            if retry_after > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(retry_after.min(10))).await;
            }
            last_err = format!("GoFile rate limit / HTTP {}", status_code);
            continue;
        }

        let json: serde_json::Value = match resp.json().await {
            Ok(j) => j,
            Err(e) => {
                last_err = e.to_string();
                continue;
            }
        };
        let api_status = json.get("status").and_then(|s| s.as_str()).unwrap_or("error");
        if api_status != "ok" {
            if api_status.contains("rateLimit") || api_status.contains("notAuth") || api_status.contains("token") {
                *cached_token = None;
                last_err = format!("GoFile API {}", api_status);
                continue;
            }
            return Err(format!("GOFILE_DEAD: {}", api_status));
        }

        let children = json
            .get("data")
            .and_then(|d| d.get("children"))
            .and_then(|c| c.as_object())
            .ok_or_else(|| "GOFILE_DEAD: empty folder".to_string())?;

        for (_id, entry) in children {
            if let Some(link) = entry.get("link").and_then(|l| l.as_str()) {
                if !link.is_empty() {
                    return Ok(link.to_string());
                }
            }
        }
        return Err("GOFILE_DEAD: no downloadable file in folder".to_string());
    }
    Err(last_err)
}

async fn download_url_to_file(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    gofile_token: Option<&str>,
    byte_cb: Option<&(dyn Fn(u64) + Send + Sync)>,
) -> Result<(), String> {
    use futures_util::StreamExt;
    use std::io::Write;

    let mut last_err = String::from("Download failed");
    for attempt in 0..4u32 {
        if attempt > 0 {
            let wait_ms = (2000u64 << (attempt - 1)) + jitter_ms(900);
            tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
        }
        let mut req = client
            .get(url)
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36");
        if let Some(tok) = gofile_token {
            req = req
                .header("Cookie", format!("accountToken={}", tok))
                .header("Referer", "https://gofile.io/");
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("Download error: {}", e);
                continue;
            }
        };
        let status = resp.status();
        let code = status.as_u16();
        if code == 429 || code == 503 || code == 502 {
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            if retry_after > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(retry_after.min(25))).await;
            }
            last_err = format!("HTTP {} downloading {}", status, url);
            continue;
        }
        if !status.is_success() {
            return Err(format!("HTTP {} downloading {}", status, url));
        }

        let mut file = File::create(dest).map_err(|e| format!("Create file error: {}", e))?;
        let mut stream = resp.bytes_stream();
        let mut stream_err = None;
        let mut part_done: u64 = 0;
        let mut last_tick = std::time::Instant::now();
        while let Some(chunk_res) = stream.next().await {
            match chunk_res {
                Ok(bytes) => {
                    file.write_all(&bytes).map_err(|e| format!("Write error: {}", e))?;
                    part_done = part_done.saturating_add(bytes.len() as u64);
                    if let Some(cb) = byte_cb {
                        if last_tick.elapsed() >= std::time::Duration::from_millis(300) {
                            cb(part_done);
                            last_tick = std::time::Instant::now();
                        }
                    }
                }
                Err(e) => {
                    stream_err = Some(format!("Stream read error: {}", e));
                    break;
                }
            }
        }
        if let Some(cb) = byte_cb {
            cb(part_done);
        }
        if let Some(err) = stream_err {
            last_err = err;
            continue;
        }
        return Ok(());
    }
    Err(last_err)
}

fn copy_dir_filtered(
    src_root: &Path,
    dst_root: &Path,
    only_rel_paths: Option<&std::collections::HashSet<String>>,
) -> Result<usize, String> {
    let mut copied = 0usize;
    let mut stack = vec![src_root.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let entries = std::fs::read_dir(&cur).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let rel = p
                .strip_prefix(src_root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            if let Some(filter) = only_rel_paths {
                if !filter.contains(&rel) {
                    continue;
                }
            }
            if let Some(target) = safe_join(dst_root, &rel) {
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                std::fs::copy(&p, &target).map_err(|e| format!("Copy {} failed: {}", rel, e))?;
                copied += 1;
            }
        }
    }
    Ok(copied)
}

type ChunkProgressCb = std::sync::Arc<dyn Fn(usize, usize, u64, u64) + Send + Sync>;

async fn download_chunks_and_extract(
    api_base: String,
    slug: String,
    install_dir: String,
    only_repair_paths: Option<Vec<String>>,
    on_progress: Option<ChunkProgressCb>,
) -> Result<ManifestVerifyReport, String> {
    let raw_resp = fetch_remote_manifest(api_base.clone(), slug.clone()).await?;
    let manifest = raw_resp
        .get("manifest")
        .cloned()
        .unwrap_or_else(|| raw_resp.clone());

    let mut chunks = manifest
        .get("chunks")
        .and_then(|c| c.as_array())
        .cloned()
        .ok_or_else(|| "Manifest does not contain 'chunks' array".to_string())?;
    if chunks.is_empty() {
        return Err("Manifest has 0 chunks".to_string());
    }
    chunks.sort_by_key(|c| c.get("i").and_then(|v| v.as_u64()).unwrap_or(0));

    let archive_name = manifest
        .get("archive")
        .and_then(|a| a.get("name"))
        .and_then(|n| n.as_str())
        .unwrap_or("package.nx6r")
        .to_string();
    let expected_archive_sha = manifest
        .get("archive")
        .and_then(|a| a.get("sha256"))
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();

    let work_dir = std::env::temp_dir().join(format!("hextapp_repair_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work_dir).map_err(|e| e.to_string())?;

    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .read_timeout(std::time::Duration::from_secs(45))
        .build()
        .map_err(|e| e.to_string())?;

    let mut gofile_token: Option<String> = None;
    let assembled_path = work_dir.join(&archive_name);
    let total_chunks = chunks.len();
    let total_expected_bytes: u64 = chunks
        .iter()
        .filter_map(|c| c.get("s").and_then(|v| v.as_u64()))
        .sum();
    let first_chunk_sha = chunks
        .first()
        .and_then(|c| c.get("h"))
        .and_then(|h| h.as_str())
        .unwrap_or("")
        .to_string();
    let is_nexus_split = total_chunks > 1
        && (archive_name.to_ascii_lowercase().ends_with(".nxs6")
            || archive_name.to_ascii_lowercase().ends_with(".nxar"));
    let mut downloaded_bytes_sum: u64 = 0;
    let mut chunk_paths: Vec<PathBuf> = Vec::with_capacity(total_chunks);

    for (idx, ch) in chunks.iter().enumerate() {
        let urls = ch
            .get("u")
            .and_then(|u| u.as_array())
            .cloned()
            .unwrap_or_default();
        let expected_chunk_sha = ch.get("h").and_then(|h| h.as_str()).unwrap_or("");
        let chunk_size = ch.get("s").and_then(|v| v.as_u64()).unwrap_or(0);
        let chunk_file = if is_nexus_split {
            work_dir.join(format!("{}.{:03}", archive_name, idx + 1))
        } else {
            work_dir.join(format!("chunk_{:04}.part", idx))
        };

        if let Some(ref cb) = on_progress {
            cb(idx + 1, total_chunks, downloaded_bytes_sum, total_expected_bytes);
        }

        let mut downloaded = false;
        let mut last_err = String::from("No mirror URLs for chunk");

        for u_val in urls {
            let Some(mirror_url) = u_val.as_str() else { continue };
            let part_cb_storage = on_progress.as_ref().map(|cb| {
                let cb = cb.clone();
                let part_num = idx + 1;
                let base_done = downloaded_bytes_sum;
                let tot = total_expected_bytes;
                move |part_bytes: u64| {
                    cb(part_num, total_chunks, base_done.saturating_add(part_bytes), tot);
                }
            });
            let part_cb_ref: Option<&(dyn Fn(u64) + Send + Sync)> =
                part_cb_storage.as_ref().map(|f| f as &(dyn Fn(u64) + Send + Sync));
            let dl_res = if mirror_url.contains("gofile.io/d/") {
                if idx > 0 && idx % 15 == 0 {
                    gofile_token = None; // Proactive guest token rotation
                }
                if idx > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(250 + jitter_ms(300))).await;
                }
                match resolve_gofile_direct_url(&client, mirror_url, &mut gofile_token).await {
                    Ok(direct) => {
                        download_url_to_file(&client, &direct, &chunk_file, gofile_token.as_deref(), part_cb_ref).await
                    }
                    Err(e) => Err(e),
                }
            } else {
                download_url_to_file(&client, mirror_url, &chunk_file, None, part_cb_ref).await
            };

            match dl_res {
                Ok(()) => {
                    if !expected_chunk_sha.is_empty() {
                        let actual_sha = sha256_file(&chunk_file)?;
                        if !actual_sha.eq_ignore_ascii_case(expected_chunk_sha) {
                            last_err = format!("Chunk {} SHA-256 mismatch", idx);
                            let _ = std::fs::remove_file(&chunk_file);
                            continue;
                        }
                    }
                    downloaded = true;
                    break;
                }
                Err(e) => {
                    last_err = e;
                }
            }
        }

        if !downloaded {
            if last_err.contains("GOFILE_DEAD") || last_err.contains("404") {
                let _ = report_dead_http_mirror(api_base.clone(), slug.clone()).await;
            }
            let _ = std::fs::remove_dir_all(&work_dir);
            return Err(format!("Failed to download chunk {}: {}", idx, last_err));
        }
        chunk_paths.push(chunk_file);
        downloaded_bytes_sum = downloaded_bytes_sum.saturating_add(chunk_size);
        if let Some(ref cb) = on_progress {
            cb(idx + 1, total_chunks, downloaded_bytes_sum, total_expected_bytes);
        }
    }

    let extract_target = if is_nexus_split {
        chunk_paths[0].clone()
    } else {
        // Reassemble chunks into archive_name
        {
            use std::io::{Read, Write};
            let mut out = File::create(&assembled_path).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 1024 * 1024];
            for cp in &chunk_paths {
                let mut f = File::open(cp).map_err(|e| e.to_string())?;
                loop {
                    let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                }
                let _ = std::fs::remove_file(cp);
            }
        }

        // Only verify archive-level SHA-256 when it's a single-chunk archive or when
        // archive.sha256 is distinct from chunk[0].h (multi-part manifests store part-0 hash).
        let should_check_archive_sha = !expected_archive_sha.is_empty()
            && (total_chunks == 1 || !expected_archive_sha.eq_ignore_ascii_case(&first_chunk_sha));
        if should_check_archive_sha {
            let actual = sha256_file(&assembled_path)?;
            if !actual.eq_ignore_ascii_case(&expected_archive_sha) {
                let _ = std::fs::remove_dir_all(&work_dir);
                return Err("Reassembled archive SHA-256 mismatch".to_string());
            }
        }
        assembled_path.clone()
    };

    let extract_stage = work_dir.join("extracted");
    std::fs::create_dir_all(&extract_stage).map_err(|e| e.to_string())?;

    let stage_clone = extract_stage.clone();
    tokio::task::spawn_blocking(move || crate::nexus_extractor::extract_archive(&extract_target, &stage_clone))
        .await
        .map_err(|e| format!("Extract join error: {}", e))??;

    let install_root = PathBuf::from(&install_dir);
    std::fs::create_dir_all(&install_root).map_err(|e| e.to_string())?;

    let filter_set: Option<std::collections::HashSet<String>> = only_repair_paths.map(|paths| {
        paths.into_iter().map(|p| p.replace('\\', "/")).collect()
    });
    copy_dir_filtered(&extract_stage, &install_root, filter_set.as_ref())?;
    let _ = std::fs::remove_dir_all(&work_dir);

    verify_install_manifest(install_dir, manifest).await
}

pub async fn install_from_chunked_manifest_with_progress(
    api_base: String,
    slug: String,
    install_dir: String,
    on_progress: Option<ChunkProgressCb>,
) -> Result<ManifestVerifyReport, String> {
    download_chunks_and_extract(api_base, slug, install_dir, None, on_progress).await
}

#[tauri::command]
pub async fn install_from_chunked_manifest(
    api_base: String,
    slug: String,
    install_dir: String,
) -> Result<ManifestVerifyReport, String> {
    download_chunks_and_extract(api_base, slug, install_dir, None, None).await
}

#[tauri::command]
pub async fn repair_install_from_manifest(
    api_base: String,
    slug: String,
    install_dir: String,
) -> Result<ManifestVerifyReport, String> {
    let raw_resp = fetch_remote_manifest(api_base.clone(), slug.clone()).await?;
    let manifest = raw_resp
        .get("manifest")
        .cloned()
        .unwrap_or_else(|| raw_resp.clone());

    let pre_report = verify_install_manifest(install_dir.clone(), manifest).await?;
    if pre_report.ok {
        return Ok(pre_report);
    }

    let mut repair_paths: Vec<String> = Vec::new();
    for f in pre_report.missing_files {
        repair_paths.push(f.path);
    }
    for f in pre_report.corrupted_files {
        repair_paths.push(f.path);
    }

    download_chunks_and_extract(api_base, slug, install_dir, Some(repair_paths), None).await
}
