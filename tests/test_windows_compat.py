import zipfile
from pathlib import Path

import pytest

from totofish.config import resolve_data_dir
from totofish.engine.installer import _fallback_asset_name, _safe_extract_zip, _select_asset
from totofish.engine.uci import split_engine_cmd


def test_windows_data_dir_resolution(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> None:
    monkeypatch.delenv("TOTOFISH_DATA_DIR", raising=False)
    monkeypatch.delenv("TOTO_FISH_DATA_DIR", raising=False)
    monkeypatch.setattr("sys.platform", "win32")
    monkeypatch.setenv("LOCALAPPDATA", str(tmp_path / "Local"))
    resolved = resolve_data_dir()
    assert resolved == tmp_path / "Local" / "TotoFish"


def test_windows_stockfish_asset_selection(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr("platform.system", lambda: "Windows")
    monkeypatch.setattr("platform.machine", lambda: "AMD64")
    assets = [
        {"name": "stockfish-linux-x86-64-universal.tar.gz"},
        {"name": "stockfish-windows-x86-64-universal.zip"},
        {"name": "stockfish-windows-arm64-universal.zip"},
    ]
    assert _select_asset(assets)["name"] == "stockfish-windows-x86-64-universal.zip"
    assert _fallback_asset_name() == "stockfish-windows-x86-64-universal.zip"

    monkeypatch.setattr("platform.machine", lambda: "ARM64")
    assert _select_asset(assets)["name"] == "stockfish-windows-arm64-universal.zip"
    assert _fallback_asset_name() == "stockfish-windows-arm64-universal.zip"


def test_safe_extract_zip_picks_nested_exe_and_blocks_zip_slip(tmp_path: Path) -> None:
    archive = tmp_path / "sf.zip"
    out_dir = tmp_path / "bin"
    out_dir.mkdir()
    with zipfile.ZipFile(archive, "w") as zf:
        zf.writestr("stockfish/Copying.txt", "gpl")
        zf.writestr("stockfish/src/stockfish-helper.exe", b"ignore-src")
        zf.writestr("stockfish/stockfish-windows-x86-64-universal.exe", b"MZ" + b"0" * 1024)
        zf.writestr("../evil.exe", b"nope")

    extracted = _safe_extract_zip(archive, out_dir)
    assert extracted.parent == out_dir.resolve()
    assert extracted.read_bytes().startswith(b"MZ")
    assert not (tmp_path / "evil.exe").exists()


def test_windows_custom_uci_command_preserves_backslashes() -> None:
    cmd = r'"C:\Program Files\lc0\lc0.exe" --weights="C:\models\maia-1500.pb.gz"'
    argv = split_engine_cmd(cmd, is_windows=True)
    assert argv == [
        r"C:\Program Files\lc0\lc0.exe",
        r"--weights=C:\models\maia-1500.pb.gz",
    ]
