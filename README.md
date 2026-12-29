# TotoFish

Local-first native Stockfish game review, full-history diagnostics, and blunder training.

TotoFish runs native Stockfish directly on your machine over UCI instead of relying on depth-capped browser WebAssembly. Your games, engine reviews, and cached deep evaluations stay in a local SQLite database.

## Status (v0.1)

Included in this version (Pillars 1 and 2):

- **Game Sync & Library:** Import from Chess.com PubAPI, Lichess API, or multi-game PGN paste/upload. Stores games with deduplication, clocks (`%clk`), time spent per move, and search/source filters in SQLite.
- **Full Game Review:** Fast native Stockfish pass (configurable depth, default 18, `MultiPV 2`), Lichess win-probability accuracy curve, ACPL, 10 move grades (`Brilliant`, `Great`, `Best`, `Excellent`, `Good`, `Book`, `Inaccuracy`, `Mistake`, `Missed Win`, `Blunder`), bundled Lichess CC0 ECO openings with transposition matching, and deterministic rule-based tactical explanations grounded in engine lines.
- **Deep Dive & Smart Deep Review:** Live interactive `MultiPV 1-5` streaming analysis for any game move or explored variation (with cached results in SQLite), plus one-click Smart Deep Review that re-checks up to 10 key turning points at higher depth.
- **Cross-Platform Engine Setup:** Auto-detects Stockfish on Windows, macOS, and Linux, or downloads and verifies the latest official release via `totofish install-engine` or the in-app Settings modal.

Planned next (Pillars 3 and 4; schema groundwork like the `drills` table is already in place):

- **Whole-History Diagnostics:** Background batch analysis of 100-1,000+ games for opening eval bleed, time-trouble blunders, blown winning positions, and recurring tactical themes.
- **Blunder Drills & Conversion Sparring:** `MultiPV 2`-verified puzzles from your own games with spaced repetition, plus sparring against Stockfish or Maia.

## Quickstart

### Prerequisites

- Python 3.11+
- Node.js 20+ (only needed to build the frontend bundle)

### Windows (PowerShell)

```powershell
git clone https://github.com/TotoPalacios/TotoFish.git
cd TotoFish

python -m venv .venv
.\.venv\Scripts\Activate.ps1
pip install -e .

cd frontend
npm install
npm run build
cd ..

totofish install-engine
totofish doctor
totofish serve
```

### macOS / Linux

```bash
git clone https://github.com/TotoPalacios/TotoFish.git
cd TotoFish

python3 -m venv .venv
source .venv/bin/activate
pip install -e .

cd frontend && npm install && npm run build && cd ..

totofish install-engine
totofish doctor
totofish serve
```

Open `http://127.0.0.1:8000` (the CLI opens it automatically unless `--no-browser` is passed). Both `totofish` and `tf` are installed as CLI aliases.

### CLI Commands

- `totofish serve [--host 127.0.0.1] [--port 8000] [--no-browser]` - start the local FastAPI server and web UI
- `totofish install-engine` - download and verify the latest native Stockfish release (falls back to direct GitHub release download if API rate limits hit)
- `totofish doctor` - inspect platform paths, SQLite location, engine settings, and Stockfish UCI health

### Optional Dev Mode

Run backend and Vite dev server separately with hot reload:

```bash
totofish serve --no-browser
```

```bash
cd frontend
npm run dev
```

Vite proxies `/api` requests to `http://127.0.0.1:8000`.

## Project Layout

```text
backend/totofish/
  api/          FastAPI routes, SSE streams, and static SPA fallback
  analysis/     Scoring curves, move grading, ECO book, tactical explainer, reviewer pipeline
  db/           Thread-safe SQLite store (games, reviews, move_reviews, deep_evals, drills, settings)
  engine/       Cross-platform Stockfish installer/verifier and threaded UCI service
  importers/    PGN parser (with %clk math), Chess.com PubAPI, and Lichess NDJSON clients
  data/openings Bundled Lichess CC0 ECO TSV files (a.tsv through e.tsv)
  cli.py        totofish / tf CLI entrypoints
frontend/src/
  components/   ChessBoardPanel, EvalBar, EvalChart, ReviewPanel, ImportModal, EngineSettingsModal
  utils/        Eval formatting, clock display, material diff, and chess.js legal move helpers
tests/          Unit and Stockfish 19 API integration tests
```

## Local Data Locations

Override with `TOTOFISH_DATA_DIR` (or `TOTO_FISH_DATA_DIR`). By default, TotoFish stores `totofish.db` and any downloaded Stockfish binary under:

- Windows: `%LOCALAPPDATA%\TotoFish`
- macOS: `~/Library/Application Support/TotoFish`
- Linux: `~/.local/share/totofish`

## Development & Tests

```bash
pip install -e ".[dev]"
pytest -v
```

Note that `tests/test_api_integration.py` expects a working local Stockfish binary (run `totofish install-engine` first).

## Legal & License

TotoFish is licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE) for the full text.

- **Stockfish** is called as a separate native process over UCI and is licensed under GPLv3. Source code: <https://github.com/official-stockfish/Stockfish>
- **python-chess** and **chessground** are licensed under GPL-3.0-or-later.
- **ECO Opening Data** (`backend/totofish/data/openings/a.tsv` through `e.tsv`) comes from [lichess-org/chess-openings](https://github.com/lichess-org/chess-openings) under CC0 1.0 Public Domain.

TotoFish is an independent open-source project and is not affiliated with, endorsed by, or sponsored by the Stockfish developers, Chess.com, or Lichess.
