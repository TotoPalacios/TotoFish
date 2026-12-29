from __future__ import annotations

import os
import platform
import shutil
import stat
import subprocess
import tarfile
import tempfile
import zipfile
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

import httpx

GITHUB_RELEASES_URL = "https://api.github.com/repos/official-stockfish/Stockfish/releases/latest"
USER_AGENT = "TotoFish/0.1 (https://github.com/TotoPalacios/TotoFish)"


@dataclass(frozen=True)
class EngineInfo:
    path: str
    name: str
    author: str


def _binary_filename() -> str:
    return "stockfish.exe" if os.name == "nt" else "stockfish"


def _common_candidates(bin_dir: Path | None) -> list[Path]:
    candidates: list[Path] = []
    if bin_dir is not None:
        candidates.append(bin_dir / _binary_filename())
    which = shutil.which("stockfish")
    if which:
        candidates.append(Path(which))

    if os.name == "nt":
        for root in (
            Path(os.environ.get("ProgramFiles", r"C:\Program Files")),
            Path(os.environ.get("LOCALAPPDATA", "")) if os.environ.get("LOCALAPPDATA") else None,
            Path.home() / "Downloads",
        ):
            if root is None:
                continue
            candidates.append(root / "stockfish" / "stockfish.exe")
            candidates.append(root / "Stockfish" / "stockfish.exe")
    else:
        candidates.extend([
            Path("/usr/games/stockfish"),
            Path("/usr/local/bin/stockfish"),
            Path("/usr/bin/stockfish"),
            Path("/opt/homebrew/bin/stockfish"),
        ])
    return candidates


def detect_stockfish(configured_path: str | None = None, bin_dir: Path | None = None) -> Path | None:
    checks: list[Path] = []
    if configured_path:
        checks.append(Path(configured_path).expanduser())
    env_path = os.environ.get("STOCKFISH_PATH")
    if env_path:
        checks.append(Path(env_path).expanduser())
    checks.extend(_common_candidates(bin_dir))

    seen: set[str] = set()
    for candidate in checks:
        key = str(candidate)
        if key in seen:
            continue
        seen.add(key)
        if candidate.is_file() and (os.name == "nt" or os.access(candidate, os.X_OK)):
            return candidate.resolve()
    return None


def verify_stockfish(binary: Path, timeout: float = 8.0) -> EngineInfo:
    if not binary.is_file():
        raise FileNotFoundError(f"Stockfish binary not found at {binary}")
    creationflags = getattr(subprocess, "CREATE_NO_WINDOW", 0) if os.name == "nt" else 0
    proc = subprocess.Popen(
        [str(binary)],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        creationflags=creationflags,
    )
    name = binary.name
    author = ""
    ok = False
    try:
        assert proc.stdin is not None and proc.stdout is not None
        proc.stdin.write("uci\nquit\n")
        proc.stdin.flush()
        out, err = proc.communicate(timeout=timeout)
        for line in out.splitlines():
            if line.startswith("id name "):
                name = line[len("id name "):].strip()
            elif line.startswith("id author "):
                author = line[len("id author "):].strip()
            elif line.strip() == "uciok":
                ok = True
        if not ok:
            raise RuntimeError(f"Binary did not respond with uciok. stderr={err.strip()[:200]}")
    finally:
        if proc.poll() is None:
            proc.kill()
    return EngineInfo(path=str(binary.resolve()), name=name, author=author)


def _select_asset(assets: list[dict]) -> dict:
    sys_name = platform.system().lower()
    machine = platform.machine().lower()
    is_arm = "arm" in machine or "aarch64" in machine

    if sys_name == "windows":
        preferred = ["windows-arm64-universal.zip"] if is_arm else ["windows-x86-64-universal.zip", "windows-x86-64"]
    elif sys_name == "darwin":
        preferred = ["macos-universal.tar.gz", "macos"]
    else:
        preferred = ["linux-arm64-universal.tar.gz"] if is_arm else ["linux-x86-64-universal.tar.gz", "ubuntu-x86-64"]

    for token in preferred:
        for asset in assets:
            name = (asset.get("name") or "").lower()
            if token in name and (name.endswith(".zip") or name.endswith(".tar.gz")):
                return asset
    raise RuntimeError(f"No compatible Stockfish release asset found for {sys_name}/{machine}.")


def _is_candidate_binary(member_name: str, is_windows: bool) -> bool:
    norm = member_name.replace("\\", "/")
    parts = norm.split("/")
    if any(p.lower() in ("src", "wiki", "scripts", "tests") for p in parts[:-1]):
        return False
    base = parts[-1].lower()
    if not base or not base.startswith("stockfish"):
        return False
    if is_windows:
        return base.endswith(".exe")
    blocked_ext = (".txt", ".md", ".pdf", ".json", ".yml", ".yaml", ".nnue", ".cpp", ".h", ".py", ".sh", ".bat")
    return not base.endswith(blocked_ext)


def _safe_extract_zip(archive_path: Path, out_dir: Path) -> Path:
    with zipfile.ZipFile(archive_path, "r") as zf:
        candidates = [info for info in zf.infolist() if not info.is_dir() and _is_candidate_binary(info.filename, True)]
        if not candidates:
            raise RuntimeError("Could not locate stockfish.exe inside release archive.")
        # prefer the largest matching binary if multiple builds exist
        target = max(candidates, key=lambda i: i.file_size)
        dest = (out_dir / _binary_filename()).resolve()
        if out_dir.resolve() not in dest.parents:
            raise RuntimeError("Invalid extraction target path.")
        with zf.open(target) as src, dest.open("wb") as dst:
            shutil.copyfileobj(src, dst)
        return dest


def _safe_extract_tar(archive_path: Path, out_dir: Path) -> Path:
    with tarfile.open(archive_path, "r:gz") as tf:
        candidates = [m for m in tf.getmembers() if m.isfile() and _is_candidate_binary(m.name, False)]
        if not candidates:
            raise RuntimeError("Could not locate Stockfish binary inside release archive.")
        target = max(candidates, key=lambda m: m.size)
        extracted = tf.extractfile(target)
        if extracted is None:
            raise RuntimeError("Failed to read Stockfish binary from archive.")
        dest = (out_dir / _binary_filename()).resolve()
        if out_dir.resolve() not in dest.parents:
            raise RuntimeError("Invalid extraction target path.")
        with extracted, dest.open("wb") as dst:
            shutil.copyfileobj(extracted, dst)
        current_mode = dest.stat().st_mode
        dest.chmod(current_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
        return dest


def _fallback_asset_name() -> str:
    sys_name = platform.system().lower()
    machine = platform.machine().lower()
    is_arm = "arm" in machine or "aarch64" in machine
    if sys_name == "windows":
        return "stockfish-windows-arm64-universal.zip" if is_arm else "stockfish-windows-x86-64-universal.zip"
    if sys_name == "darwin":
        return "stockfish-macos-universal.tar.gz"
    return "stockfish-linux-arm64-universal.tar.gz" if is_arm else "stockfish-linux-x86-64-universal.tar.gz"


def install_stockfish(
    dest_dir: Path,
    progress_cb: Callable[[str], None] | None = None,
) -> EngineInfo:
    dest_dir.mkdir(parents=True, exist_ok=True)
    if progress_cb:
        progress_cb("Querying latest Stockfish release...")

    with httpx.Client(headers={"User-Agent": USER_AGENT}, timeout=60.0, follow_redirects=True) as client:
        release_resp = client.get(GITHUB_RELEASES_URL)
        if release_resp.status_code == 200:
            release = release_resp.json()
            asset = _select_asset(release.get("assets") or [])
            download_url = asset["browser_download_url"]
            asset_name = asset["name"]
        else:
            # avoid unauthenticated api.github.com rate limits on shared networks
            asset_name = _fallback_asset_name()
            download_url = (
                f"https://github.com/official-stockfish/Stockfish/releases/latest/download/{asset_name}"
            )

        if progress_cb:
            progress_cb(f"Downloading {asset_name}...")

        with tempfile.TemporaryDirectory() as tmp:
            archive_path = Path(tmp) / asset_name
            with client.stream("GET", download_url) as resp:
                resp.raise_for_status()
                with archive_path.open("wb") as out:
                    for chunk in resp.iter_bytes(chunk_size=1024 * 256):
                        out.write(chunk)

            if progress_cb:
                progress_cb("Extracting and verifying Stockfish...")

            if asset_name.lower().endswith(".zip"):
                binary = _safe_extract_zip(archive_path, dest_dir)
            else:
                binary = _safe_extract_tar(archive_path, dest_dir)

    return verify_stockfish(binary)
