# TotoFish

Local-first native Stockfish game review, full-history diagnostics, and blunder training.

TotoFish runs native Stockfish directly on your machine over UCI instead of relying on depth-capped browser WebAssembly. Your games, engine reviews, cached deep evaluations, opening repertoires, drill schedules, and Woodpecker cycles stay in a local SQLite database.

## Included Features (v0.3)

- **Game Sync, Library & Position Launch:** Import from Chess.com PubAPI, Lichess API, multi-game PGN paste/upload, or jump straight into a pasted FEN for Deep Dive or sparring. Stores games with deduplication, clocks (`%clk`), time spent per move, and search/source filters in SQLite.
- **Reversed Full Game Review & Annotated PGN Export:** Evaluates backward from the final position so Stockfish reuses hash entries along the game. Produces Lichess win-probability accuracy, ACPL, phase accuracy (opening/middlegame/endgame), estimated performance Elo, 10 move grades, bundled ECO opening detection with transpositions, deterministic tactical explanations, and downloadable annotated PGNs (`[%eval]`, `[%clk]`, NAGs, comments, and best-line variations).
- **Opening Explorer, 7-Piece Tablebase & Live Deep Dive:** Query your local SQLite library (`Personal`), master games, or club games with W/D/L bars directly beside the board. Deep Dive streams `MultiPV 1-5` with an `Auto-follow` toggle, SQLite eval caching, automatic 7-piece endgame tablebase verdicts (`DTM`/`DTZ`), and one-click Smart Deep Review of key turning points.
- **Opening Repertoire Builder & SRS Trainer:** Create White or Black repertoires from any starting FEN, import/export branching PGN variations, add moves by dragging on the board or clicking explorer candidates, recognize transpositions automatically by EPD, and drill due lines with 1-4 recall rating shortcuts (`Again` / `Hard` / `Good` / `Easy`).
- **Whole-History Diagnostics & Daily Plan:** Background batch review queue (`totofish batch-review` or in-app button), 7-day activity streak strip, Today's Plan quick actions, phase accuracy averages, opening eval bleed by color, `%clk` and think-time blunder rates, blown winning positions (`>= 80%` win chance not converted), and recurring tactical motifs.
- **Blunder Drills, Woodpecker Sets & Conversion Sparring:** `MultiPV 2`-verified blunder puzzles automatically extracted from reviewed games with SM-2 spaced repetition, motif/color/PV-gap filtered Woodpecker sets with cycle-over-cycle accuracy and speedup charts, and conversion sparring against Stockfish (`UCI_LimitStrength` / `UCI_Elo` on an isolated process) or an optional custom UCI engine command (such as Maia via `lc0`).
- **Desktop Polish & Optional Coach LLM:** Synthesized Web Audio move/capture/check sounds (with topbar mute toggle), 3 board themes (`Slate`, `Graphite`, `Emerald`), and an optional off-by-default Coach LLM narrator (local Ollama or OpenAI-compatible API) grounded strictly in Stockfish facts.

## Quickstart

### Prerequisites

- Python 3.11+
- Node.js 20+ (only needed to build the frontend bundle)

### Windows (PowerShell)

Use the helper scripts (recommended):

```powershell
git clone https://github.com/TotoPalacios/TotoFish.git
cd TotoFish
.\scripts\setup.ps1
.\scripts\run.ps1
```

Or run the steps manually:

```powershell
python -m venv .venv
.\.venv\Scripts\Activate.ps1
pip install -e .

cd frontend
npm ci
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

cd frontend && npm ci && npm run build && cd ..

totofish install-engine
totofish doctor
totofish serve
```

Open `http://127.0.0.1:8000` (the CLI opens it automatically unless `--no-browser` is passed). Both `totofish` and `tf` are installed as CLI aliases.

### CLI Commands

- `totofish serve [--host 127.0.0.1] [--port 8000] [--no-browser]` - start the local FastAPI server and web UI
- `totofish install-engine` - download and verify the latest native Stockfish release (falls back to direct GitHub release download if API rate limits hit)
- `totofish doctor` - inspect platform paths, SQLite location, engine settings, and Stockfish UCI health
- `totofish batch-review [--limit 50] [--depth 18] [--player USERNAME]` - review unreviewed games in SQLite and extract blunder drills

### Optional Coach LLM & Maia Sparring

- **Ollama (local):** Install Ollama, pull a model (for example `ollama pull llama3.2:3b`), then open `Settings -> Coach LLM`, enable it, and click `Test Connection`.
- **OpenAI-compatible API:** Pick `OpenAI-compatible API`, set Base URL and Model, and enter an API key (or export `TOTOFISH_LLM_API_KEY`). Saved keys are masked by `GET /api/settings`.
- **Maia / custom UCI sparring:** Open `Settings -> Sparring` and provide your UCI engine command, such as `"C:\tools\lc0\lc0.exe" --weights="C:\models\maia-1500.pb.gz"`. Sparring runs on its own process so review and Deep Dive engines stay untouched.

### Optional Dev Mode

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
  api/          FastAPI routes, SSE streams, PGN exports, and static SPA fallback
  analysis/     Scoring, openings, explainer, LLM narrator, reviewer, explorer, repertoire, diagnostics, batch, drills
  db/           Thread-safe SQLite store (games, reviews, move_reviews, deep_evals, repertoires, drills, woodpecker_cycles, settings)
  engine/       Cross-platform Stockfish installer/verifier and threaded UCI service (review, deep dive, sparring)
  importers/    PGN parser (with %clk math), Chess.com PubAPI, and Lichess NDJSON clients
  data/openings Bundled Lichess CC0 ECO TSV files (a.tsv through e.tsv)
  cli.py        totofish / tf CLI entrypoints
frontend/src/
  components/   ChessBoardPanel, EvalBar, EvalChart, ExplorerPanel, ReviewPanel, RepertoireView, DiagnosticsView, DrillsView, ImportModal, EngineSettingsModal
  utils/        Eval formatting, clock display, material diff, chess.js helpers, and synthesized Web Audio sounds
scripts/        Windows PowerShell setup.ps1 and run.ps1 helpers
tests/          Unit, Windows compatibility, and Stockfish 19 API integration tests
.github/        GitHub Actions CI running on ubuntu-latest and windows-latest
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

`tests/test_api_integration.py` expects a working local Stockfish binary (run `totofish install-engine` first). GitHub Actions CI runs the full backend test suite on both `ubuntu-latest` and `windows-latest` with live Stockfish downloads, plus the frontend production build.

## Legal & License

TotoFish is licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE) for the full text.

- **Stockfish** is called as a separate native process over UCI and is licensed under GPLv3. Source code: <https://github.com/official-stockfish/Stockfish>
- **python-chess** and **chessground** are licensed under GPL-3.0-or-later.
- **ECO Opening Data** (`backend/totofish/data/openings/a.tsv` through `e.tsv`) comes from [lichess-org/chess-openings](https://github.com/lichess-org/chess-openings) under CC0 1.0 Public Domain.

TotoFish is an independent open-source project and is not affiliated with, endorsed by, or sponsored by the Stockfish developers, Chess.com, or Lichess.
