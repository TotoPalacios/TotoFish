from __future__ import annotations

import os
import sys
from dataclasses import asdict, dataclass
from pathlib import Path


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
    # leave half the logical cores free so the desktop stays responsive
    return max(1, min(4, (os.cpu_count() or 2) // 2))


@dataclass
class EngineSettings:
    stockfish_path: str | None = None
    threads: int = 0
    hash_mb: int = 256
    review_depth: int = 18
    deep_depth: int = 26
    deep_multipv: int = 3
    syzygy_path: str | None = None

    def __post_init__(self) -> None:
        if self.threads <= 0:
            self.threads = default_threads()

    def to_dict(self) -> dict:
        return asdict(self)

    @classmethod
    def from_dict(cls, data: dict) -> EngineSettings:
        defaults = cls()
        return cls(
            stockfish_path=data.get("stockfish_path") or None,
            threads=int(data.get("threads", defaults.threads) or defaults.threads),
            hash_mb=max(16, int(data.get("hash_mb", defaults.hash_mb))),
            review_depth=max(6, min(36, int(data.get("review_depth", defaults.review_depth)))),
            deep_depth=max(10, min(50, int(data.get("deep_depth", defaults.deep_depth)))),
            deep_multipv=max(1, min(5, int(data.get("deep_multipv", defaults.deep_multipv)))),
            syzygy_path=data.get("syzygy_path") or None,
        )
