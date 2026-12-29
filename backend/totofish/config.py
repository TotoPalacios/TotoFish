from __future__ import annotations

import os
import sys
from dataclasses import asdict, dataclass
from pathlib import Path


REVIEW_MODE_PRESETS: dict[str, dict[str, int | None]] = {
    "ultra": {"depth": 16, "node_limit": 25_000, "pass2_depth": 14, "pass2_nodes": 20_000},
    "fast": {"depth": 18, "node_limit": 50_000, "pass2_depth": 16, "pass2_nodes": 30_000},
    "strong": {"depth": 22, "node_limit": 180_000, "pass2_depth": 18, "pass2_nodes": 50_000},
    "exact": {"depth": 22, "node_limit": None, "pass2_depth": 18, "pass2_nodes": 120_000},
}

VALID_REVIEW_MODES = tuple(REVIEW_MODE_PRESETS.keys())


def resolve_data_dir() -> Path:
    override = os.environ.get("TOTOFISH_DATA_DIR") or os.environ.get("TOTO_FISH_DATA_DIR")
    if override:
        return Path(override).expanduser().resolve()
    if sys.platform == "win32":
        local_app_data = os.environ.get("LOCALAPPDATA")
        base = Path(local_app_data) if local_app_data else Path.home() / "AppData" / "Local"
        return base / "TotoFish"
    if sys.platform == "darwin":
        return Path.home() / "Library" / "Application Support" / "TotoFish"
    xdg = os.environ.get("XDG_DATA_HOME")
    base = Path(xdg) if xdg else Path.home() / ".local" / "share"
    return base / "totofish"


@dataclass(frozen=True)
class AppPaths:
    data_dir: Path
    db_path: Path
    bin_dir: Path

    @classmethod
    def default(cls) -> AppPaths:
        data_dir = resolve_data_dir()
        return cls(
            data_dir=data_dir,
            db_path=data_dir / "totofish.db",
            bin_dir=data_dir / "bin",
        )

    def ensure_dirs(self) -> None:
        self.data_dir.mkdir(parents=True, exist_ok=True)
        self.bin_dir.mkdir(parents=True, exist_ok=True)


def default_threads() -> int:
    # keep one core free on larger machines so the UI stays responsive during Deep Dive
    cores = os.cpu_count() or 2
    return cores if cores <= 2 else max(2, min(12, cores - 1))


def default_review_workers() -> int:
    cores = os.cpu_count() or 2
    if cores <= 4:
        return max(1, cores)
    return max(2, min(16, cores - 1))


@dataclass
class EngineSettings:
    stockfish_path: str | None = None
    threads: int = 0
    review_workers: int = 0
    review_mode: str = "fast"
    hash_mb: int = 256
    review_depth: int = 18
    deep_depth: int = 26
    deep_multipv: int = 3
    syzygy_path: str | None = None
    # optional LLM coach phrasing (disabled by default)
    llm_enabled: bool = False
    llm_provider: str = "ollama"
    llm_base_url: str = "http://127.0.0.1:11434"
    llm_model: str = "llama3.2:3b"
    llm_api_key: str | None = None
    llm_auto_key_moments: bool = False
    # conversion sparring defaults
    sparring_elo: int = 1600
    sparring_engine_cmd: str | None = None

    def __post_init__(self) -> None:
        if self.threads <= 0:
            self.threads = default_threads()
        if self.review_workers <= 0:
            self.review_workers = default_review_workers()
        if self.review_mode not in REVIEW_MODE_PRESETS:
            self.review_mode = "fast"
        if self.llm_provider not in ("ollama", "openai"):
            self.llm_provider = "ollama"

    def to_dict(self) -> dict:
        return asdict(self)

    @classmethod
    def from_dict(cls, data: dict) -> EngineSettings:
        defaults = cls()
        provider = str(data.get("llm_provider") or defaults.llm_provider).strip().lower()
        if provider not in ("ollama", "openai"):
            provider = "ollama"
        mode = str(data.get("review_mode") or defaults.review_mode).strip().lower()
        if mode not in REVIEW_MODE_PRESETS:
            mode = "fast"
        raw_workers = int(data.get("review_workers", 0) or 0)
        review_workers = max(1, min(32, raw_workers)) if raw_workers > 0 else default_review_workers()
        return cls(
            stockfish_path=data.get("stockfish_path") or None,
            threads=int(data.get("threads", defaults.threads) or defaults.threads),
            review_workers=review_workers,
            review_mode=mode,
            hash_mb=max(16, int(data.get("hash_mb", defaults.hash_mb))),
            review_depth=max(6, min(36, int(data.get("review_depth", defaults.review_depth)))),
            deep_depth=max(10, min(50, int(data.get("deep_depth", defaults.deep_depth)))),
            deep_multipv=max(1, min(5, int(data.get("deep_multipv", defaults.deep_multipv)))),
            syzygy_path=data.get("syzygy_path") or None,
            llm_enabled=bool(data.get("llm_enabled", False)),
            llm_provider=provider,
            llm_base_url=(str(data.get("llm_base_url") or defaults.llm_base_url)).strip().rstrip("/"),
            llm_model=(str(data.get("llm_model") or defaults.llm_model)).strip(),
            llm_api_key=data.get("llm_api_key") or None,
            llm_auto_key_moments=bool(data.get("llm_auto_key_moments", False)),
            sparring_elo=max(1320, min(3190, int(data.get("sparring_elo", defaults.sparring_elo)))),
            sparring_engine_cmd=(str(data.get("sparring_engine_cmd")).strip() or None)
            if data.get("sparring_engine_cmd")
            else None,
        )
