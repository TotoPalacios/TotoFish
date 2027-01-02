use std::env;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use flate2::read::GzDecoder;
use tar::Archive;
use zip::ZipArchive;

use crate::models::EngineInfo;

const GITHUB_RELEASES_URL: &str =
    "https://api.github.com/repos/official-stockfish/Stockfish/releases/latest";
const USER_AGENT: &str = "TotoFish/0.11 (https://github.com/TotoPalacios/TotoFish)";

pub fn binary_filename() -> &'static str {
    if cfg!(windows) {
        "stockfish.exe"
    } else {
        "stockfish"
    }
}

#[cfg(target_os = "windows")]
pub fn apply_no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
pub fn apply_no_window(_cmd: &mut Command) {}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            return (meta.permissions().mode() & 0o111) != 0;
        }
        false
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let cand = dir.join(name);
        if is_executable_file(&cand) {
            return Some(cand);
        }
    }
    None
}

fn common_candidates(bin_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = bin_dir {
        out.push(dir.join(binary_filename()));
    }
    if let Some(p) = find_in_path(binary_filename()) {
        out.push(p);
    }
    #[cfg(target_os = "windows")]
    {
        for env_key in ["ProgramFiles", "LOCALAPPDATA"] {
            if let Some(val) = env::var_os(env_key).filter(|v| !v.is_empty()) {
                let root = PathBuf::from(val);
                out.push(root.join("stockfish").join("stockfish.exe"));
                out.push(root.join("Stockfish").join("stockfish.exe"));
            }
        }
        if let Some(base) = directories::BaseDirs::new() {
            let dl = base.home_dir().join("Downloads");
            out.push(dl.join("stockfish").join("stockfish.exe"));
            out.push(dl.join("Stockfish").join("stockfish.exe"));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        for p in [
            "/usr/games/stockfish",
            "/usr/local/bin/stockfish",
            "/usr/bin/stockfish",
            "/opt/homebrew/bin/stockfish",
        ] {
            out.push(PathBuf::from(p));
        }
    }
    out
}

pub fn detect_stockfish(configured_path: Option<&str>, bin_dir: Option<&Path>) -> Option<PathBuf> {
    let mut checks: Vec<PathBuf> = Vec::new();
    if let Some(p) = configured_path.map(str::trim).filter(|s| !s.is_empty()) {
        checks.push(expand_tilde(p));
    }
    if let Some(env_p) = env::var_os("STOCKFISH_PATH").filter(|v| !v.is_empty()) {
        checks.push(expand_tilde(&env_p.to_string_lossy()));
    }
    checks.extend(common_candidates(bin_dir));

    for cand in checks {
        if is_executable_file(&cand) {
            return Some(fs::canonicalize(&cand).unwrap_or(cand));
        }
    }
    None
}

/// Checks the configured path first, then falls back through STOCKFISH_PATH, bin_dir, PATH,
/// and common system paths, returning the first executable that passes the UCI handshake.
pub fn detect_and_verify_stockfish(
    configured_path: Option<&str>,
    bin_dir: Option<&Path>,
) -> Option<EngineInfo> {
    detect_and_verify_with_candidates(configured_path, common_candidates(bin_dir))
}

fn detect_and_verify_with_candidates(
    configured_path: Option<&str>,
    candidates: Vec<PathBuf>,
) -> Option<EngineInfo> {
    let mut checks: Vec<PathBuf> = Vec::new();
    if let Some(p) = configured_path.map(str::trim).filter(|s| !s.is_empty()) {
        checks.push(expand_tilde(p));
    }
    if let Some(env_p) = env::var_os("STOCKFISH_PATH").filter(|v| !v.is_empty()) {
        checks.push(expand_tilde(&env_p.to_string_lossy()));
    }
    checks.extend(candidates);

    let mut seen: Vec<PathBuf> = Vec::new();
    for cand in checks {
        if !is_executable_file(&cand) {
            continue;
        }
        let canon = fs::canonicalize(&cand).unwrap_or(cand);
        if seen.contains(&canon) {
            continue;
        }
        seen.push(canon.clone());
        if let Ok(info) = verify_stockfish(&canon) {
            return Some(info);
        }
    }
    None
}

fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(base) = directories::BaseDirs::new() {
            return base.home_dir().join(rest);
        }
    }
    PathBuf::from(path)
}

pub fn verify_stockfish(binary: &Path) -> Result<EngineInfo> {
    if !binary.is_file() {
        return Err(anyhow!("Stockfish binary not found at {}", binary.display()));
    }
    let mut cmd = Command::new(binary);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_no_window(&mut cmd);

    let mut child = cmd
        .spawn()
        .with_context(|| format!("Failed to spawn {}", binary.display()))?;

    {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("Failed to open stdin for Stockfish"))?;
        stdin.write_all(b"uci\nquit\n")?;
        stdin.flush()?;
    }

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("Failed to open stdout for Stockfish"))?;
    let mut name = binary
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "stockfish".to_string());
    let mut author = String::new();
    let mut ok = false;

    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(rest) = line.strip_prefix("id name ") {
            name = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("id author ") {
            author = rest.trim().to_string();
        } else if line.trim() == "uciok" {
            ok = true;
            break;
        }
    }

    let _ = child.wait();
    if !ok {
        return Err(anyhow!(
            "Binary at {} did not respond with uciok",
            binary.display()
        ));
    }

    Ok(EngineInfo {
        path: fs::canonicalize(binary)
            .unwrap_or_else(|_| binary.to_path_buf())
            .to_string_lossy()
            .to_string(),
        name,
        author,
    })
}

pub fn fallback_asset_name() -> &'static str {
    let is_arm = matches!(env::consts::ARCH, "aarch64" | "arm");
    match env::consts::OS {
        "windows" => {
            if is_arm {
                "stockfish-windows-arm64-universal.zip"
            } else {
                "stockfish-windows-x86-64-universal.zip"
            }
        }
        "macos" => "stockfish-macos-universal.tar.gz",
        _ => {
            if is_arm {
                "stockfish-linux-arm64-universal.tar.gz"
            } else {
                "stockfish-linux-x86-64-universal.tar.gz"
            }
        }
    }
}

pub fn is_candidate_binary(member_name: &str, is_windows: bool) -> bool {
    let norm = member_name.replace('\\', "/");
    let parts: Vec<&str> = norm.split('/').collect();
    if parts.len() > 1
        && parts[..parts.len() - 1]
            .iter()
            .any(|p| matches!(p.to_ascii_lowercase().as_str(), "src" | "wiki" | "scripts" | "tests"))
    {
        return false;
    }
    let base = parts.last().copied().unwrap_or("").to_ascii_lowercase();
    if base.is_empty() || !base.starts_with("stockfish") {
        return false;
    }
    if is_windows {
        return base.ends_with(".exe");
    }
    let blocked = [
        ".txt", ".md", ".pdf", ".json", ".yml", ".yaml", ".nnue", ".cpp", ".h", ".py", ".sh", ".bat",
    ];
    !blocked.iter().any(|ext| base.ends_with(ext))
}

fn safe_extract_zip(archive_path: &Path, out_dir: &Path) -> Result<PathBuf> {
    let file = File::open(archive_path)?;
    let mut zf = ZipArchive::new(file)?;
    let mut best_idx: Option<usize> = None;
    let mut best_size: u64 = 0;

    for i in 0..zf.len() {
        let entry = zf.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        if let Ok(name) = entry.name() {
            if is_candidate_binary(&name, true) && entry.size() >= best_size {
                best_idx = Some(i);
                best_size = entry.size();
            }
        }
    }

    let idx = best_idx.ok_or_else(|| anyhow!("Could not locate stockfish.exe in archive"))?;
    let mut entry = zf.by_index(idx)?;
    let dest = out_dir.join(binary_filename());
    let tmp_dest = out_dir.join(format!("{}.tmp", binary_filename()));
    {
        let mut out = File::create(&tmp_dest)?;
        std::io::copy(&mut entry, &mut out)?;
        out.sync_all()?;
    }
    fs::rename(&tmp_dest, &dest)?;
    Ok(dest)
}

fn safe_extract_tar_gz(archive_path: &Path, out_dir: &Path) -> Result<PathBuf> {
    let file = File::open(archive_path)?;
    let dec = GzDecoder::new(file);
    let mut tar = Archive::new(dec);
    let mut best_buf: Option<Vec<u8>> = None;

    for entry in tar.entries()? {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let name = entry.path()?.to_string_lossy().to_string();
        if !is_candidate_binary(&name, false) {
            continue;
        }
        let size = entry.header().size().unwrap_or(0);
        if best_buf
            .as_ref()
            .map(|b| size >= b.len() as u64)
            .unwrap_or(true)
        {
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            best_buf = Some(buf);
        }
    }

    let buf = best_buf.ok_or_else(|| anyhow!("Could not locate Stockfish binary in archive"))?;
    let dest = out_dir.join(binary_filename());
    let tmp_dest = out_dir.join(format!("{}.tmp", binary_filename()));
    {
        let mut out = File::create(&tmp_dest)?;
        out.write_all(&buf)?;
        out.sync_all()?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&tmp_dest)?.permissions();
        perms.set_mode(perms.mode() | 0o755);
        fs::set_permissions(&tmp_dest, perms)?;
    }
    fs::rename(&tmp_dest, &dest)?;
    Ok(dest)
}

fn select_asset(assets: &[serde_json::Value]) -> Option<(String, String)> {
    let is_arm = matches!(env::consts::ARCH, "aarch64" | "arm");
    let preferred: Vec<&str> = match env::consts::OS {
        "windows" => {
            if is_arm {
                vec!["windows-arm64-universal.zip"]
            } else {
                vec!["windows-x86-64-universal.zip", "windows-x86-64"]
            }
        }
        "macos" => vec!["macos-universal.tar.gz", "macos"],
        _ => {
            if is_arm {
                vec!["linux-arm64-universal.tar.gz"]
            } else {
                vec!["linux-x86-64-universal.tar.gz", "ubuntu-x86-64"]
            }
        }
    };

    for token in preferred {
        for asset in assets {
            let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let url = asset
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let low = name.to_ascii_lowercase();
            if low.contains(token) && (low.ends_with(".zip") || low.ends_with(".tar.gz")) && !url.is_empty() {
                return Some((name.to_string(), url.to_string()));
            }
        }
    }
    None
}

pub fn install_stockfish(dest_dir: &Path, mut on_progress: impl FnMut(&str)) -> Result<EngineInfo> {
    fs::create_dir_all(dest_dir)?;
    on_progress("Querying latest Stockfish release...");

    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(120))
        .build()?;

    let (asset_name, download_url) = match client.get(GITHUB_RELEASES_URL).send() {
        Ok(resp) if resp.status().is_success() => {
            let json: serde_json::Value = resp.json().unwrap_or_default();
            let assets = json
                .get("assets")
                .and_then(|v| v.as_array())
                .map(|a| a.as_slice())
                .unwrap_or(&[]);
            select_asset(assets).unwrap_or_else(|| {
                let name = fallback_asset_name().to_string();
                let url = format!(
                    "https://github.com/official-stockfish/Stockfish/releases/latest/download/{}",
                    name
                );
                (name, url)
            })
        }
        _ => {
            // fall back directly to releases/latest/download to avoid API rate limits
            let name = fallback_asset_name().to_string();
            let url = format!(
                "https://github.com/official-stockfish/Stockfish/releases/latest/download/{}",
                name
            );
            (name, url)
        }
    };

    on_progress(&format!("Downloading {}...", asset_name));
    let mut resp = client.get(&download_url).send()?;
    if !resp.status().is_success() {
        return Err(anyhow!(
            "Download failed with HTTP {} for {}",
            resp.status(),
            download_url
        ));
    }

    let tmp_archive = std::env::temp_dir().join(format!("totofish-{}", asset_name));
    {
        let total = resp.content_length();
        let mut out = File::create(&tmp_archive)?;
        let mut buf = [0u8; 64 * 1024];
        let mut downloaded: u64 = 0;
        let mut last_report = Instant::now();
        let mut last_bucket: u64 = u64::MAX;

        loop {
            let n = resp.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            downloaded += n as u64;

            let now = Instant::now();
            let elapsed_ok = now.duration_since(last_report) >= Duration::from_millis(200);
            if let Some(total_bytes) = total.filter(|&t| t > 0) {
                let pct = ((downloaded as f64 / total_bytes as f64) * 100.0).min(100.0) as u64;
                let bucket = pct / 10;
                if bucket != last_bucket || elapsed_ok {
                    on_progress(&format!("Downloading Stockfish... {}%", pct));
                    last_report = now;
                    last_bucket = bucket;
                }
            } else if elapsed_ok {
                let mb = downloaded as f64 / (1024.0 * 1024.0);
                on_progress(&format!("Downloading Stockfish... {:.1} MB", mb));
                last_report = now;
            }
        }
        out.sync_all()?;
    }

    on_progress("Extracting and verifying Stockfish...");
    let binary_res = if asset_name.to_ascii_lowercase().ends_with(".zip") {
        safe_extract_zip(&tmp_archive, dest_dir)
    } else {
        safe_extract_tar_gz(&tmp_archive, dest_dir)
    };
    let _ = fs::remove_file(&tmp_archive);
    let binary = binary_res?;
    verify_stockfish(&binary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("{}-{}-{}", prefix, std::process::id(), nanos))
    }

    #[test]
    fn detect_and_verify_rejects_invalid_configured_path() {
        let dir = unique_temp_dir("totofish-sf-invalid");
        fs::create_dir_all(&dir).unwrap();
        let bogus = dir.join("fake-stockfish");
        fs::write(&bogus, b"#!/bin/sh\necho not-uci\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&bogus).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&bogus, perms).unwrap();
        }

        // bogus configured path and missing path must both fail verification cleanly
        let found = detect_and_verify_with_candidates(Some(bogus.to_str().unwrap()), Vec::new());
        assert!(found.is_none());

        let missing = dir.join("does-not-exist");
        let found_missing =
            detect_and_verify_with_candidates(Some(missing.to_str().unwrap()), Vec::new());
        assert!(found_missing.is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "live network Stockfish download verification"]
    fn live_auto_download_stockfish_into_temp_dir() {
        let dir = unique_temp_dir("totofish-sf-live");
        let mut messages: Vec<String> = Vec::new();
        let started = Instant::now();
        let res = install_stockfish(&dir, |msg| {
            eprintln!("[stockfish install] {}", msg);
            messages.push(msg.to_string());
        });
        let elapsed_ms = started.elapsed().as_millis();
        let info = res.expect("live stockfish auto-download should succeed");
        eprintln!(
            "[stockfish install] ok in {}ms: name='{}' path='{}' msgs={}",
            elapsed_ms,
            info.name,
            info.path,
            messages.len()
        );
        assert!(info.name.to_ascii_lowercase().contains("stockfish"));
        let bin = PathBuf::from(&info.path);
        assert!(bin.is_file());
        let recheck = verify_stockfish(&bin).expect("installed binary should pass uciok");
        assert_eq!(recheck.name, info.name);
        assert!(!messages.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
