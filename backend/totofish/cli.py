from __future__ import annotations

import argparse
import platform
import sys
import webbrowser

import uvicorn

from totofish import __version__
from totofish.config import AppPaths, EngineSettings
from totofish.db.store import Store
from totofish.engine.installer import detect_stockfish, install_stockfish, verify_stockfish


def cmd_serve(args: argparse.Namespace) -> int:
    from totofish.api.app import create_app

    app = create_app()
    url = f"http://{args.host}:{args.port}"
    print(f"TotoFish v{__version__} listening on {url}")
    if not args.no_browser:
        webbrowser.open(url)
    uvicorn.run(app, host=args.host, port=args.port, log_level="info")
    return 0


def cmd_install_engine(_: argparse.Namespace) -> int:
    paths = AppPaths.default()
    paths.ensure_dirs()
    try:
        info = install_stockfish(paths.bin_dir, progress_cb=print)
    except Exception as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1

    store = Store(paths.db_path)
    try:
        raw = store.get_settings()
        raw["stockfish_path"] = info.path
        store.update_settings(EngineSettings.from_dict(raw).to_dict())
    finally:
        store.close()
    print(f"Installed {info.name} at {info.path}")
    return 0


def cmd_doctor(_: argparse.Namespace) -> int:
    paths = AppPaths.default()
    paths.ensure_dirs()
    store = Store(paths.db_path)
    try:
        settings = EngineSettings.from_dict(store.get_settings())
    finally:
        store.close()

    print(f"TotoFish:  v{__version__}")
    print(f"Platform:  {platform.system()} {platform.release()} ({platform.machine()})")
    print(f"Data dir:  {paths.data_dir}")
    print(f"Database:  {paths.db_path}")
    print(f"Threads:   {settings.threads} | Hash: {settings.hash_mb} MB | Review depth: {settings.review_depth}")

    binary = detect_stockfish(settings.stockfish_path, paths.bin_dir)
    if not binary:
        print("Stockfish: missing (run `totofish install-engine`)")
        return 1
    try:
        info = verify_stockfish(binary)
    except Exception as exc:
        print(f"Stockfish: found at {binary} but failed UCI check: {exc}")
        return 1
    print(f"Stockfish: {info.name} ({info.path})")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="totofish", description="Local-first native Stockfish chess suite")
    sub = parser.add_subparsers(dest="command", required=True)

    serve = sub.add_parser("serve", help="Start the local TotoFish web server")
    serve.add_argument("--host", default="127.0.0.1")
    serve.add_argument("--port", type=int, default=8000)
    serve.add_argument("--no-browser", action="store_true")
    serve.set_defaults(func=cmd_serve)

    install = sub.add_parser("install-engine", help="Download and verify the latest native Stockfish release")
    install.set_defaults(func=cmd_install_engine)

    doctor = sub.add_parser("doctor", help="Check local data directory and Stockfish status")
    doctor.set_defaults(func=cmd_doctor)
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
