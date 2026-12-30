<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="desktop/assets/icons/logo_dark_mode.png">
    <source media="(prefers-color-scheme: light)" srcset="desktop/assets/icons/logo_light_mode.png">
    <img src="desktop/assets/icons/logo_dark_mode.png" alt="TotoFish logo" width="120">
  </picture>
</p>

# TotoFish

Local-first native Stockfish game review, full-history diagnostics, and blunder training.

TotoFish runs native multi-threaded Stockfish directly on your machine over UCI instead of relying on depth-capped browser WebAssembly. Your games, engine reviews, cached deep evaluations, opening repertoires, drill schedules, and Woodpecker cycles stay in a local SQLite database.

No server, subscription, or cloud account is required for core analysis. Optional online calls handle game syncing, external opening explorer lookups, 7-piece endgame tablebase verdicts, and an off-by-default Coach LLM narrator.

## Project Overview

TotoFish organizes local chess analysis and training into four main workflows inside one web UI and CLI:

- **Review & Annotated PGN Export:** Import games from Chess.com, Lichess, or multi-game PGN files, run backward native Stockfish reviews for transposition-table reuse, inspect Lichess win-probability accuracy, phase accuracy, estimated performance Elo, 10 move grades, ECO opening names, tactical explanations, and download annotated PGNs.
- **Deep Dive, Opening Explorer & 7-Piece Tablebase:** Stream live `MultiPV 1-5` evaluations with an `Auto-follow` toggle, cache results in SQLite, run Smart Deep Review on key turning points, query `Personal` / `Masters` / `Club` opening explorers with W/D/L bars, and view automatic 7-piece endgame tablebase verdicts (`DTM`/`DTZ`).
- **Opening Repertoire Builder & SRS Trainer:** Build White or Black repertoires from any starting FEN, import and export branching PGN variations, recognize transpositions automatically by EPD, add moves on the board or from the explorer, and drill due lines with `1`-`4` recall hotkeys.
- **Whole-History Diagnostics, Blunder Drills & Sparring:** Queue background batch reviews, track a 7-day activity streak and Today's Plan, inspect opening eval bleed, `%clk` time-trouble blunder rates, blown wins (`>= 80%` win chance unconverted), and recurring tactical motifs, practice `MultiPV 2`-verified SM-2 blunder drills and filtered Woodpecker cycles with SVG progression charts, and spar positions against isolated Stockfish or custom UCI engines (such as Maia).

## Tech Stack

| Technology | Purpose |
|---|---|
| Python 3.11+ | Backend engine control, analysis modules, importers, and CLI |
| FastAPI / Uvicorn | Local REST API, Server-Sent Events (SSE) streams, and static SPA serving |
| python-chess | PGN parsing, EPD keys, move validation, variations, and NAG export |
| Stockfish (native UCI) | Multi-threaded game review, streaming MultiPV Deep Dive, and sparring |
| SQLite (stdlib) | Local persistence for games, reviews, deep eval cache, repertoires, drills, and settings |
| httpx / Pydantic | Chess.com, Lichess, explorer, tablebase, and optional LLM HTTP clients plus validation |
| React 19 / TypeScript / Vite | Single-page desktop web interface and production bundle |
| chessground / chess.js | Interactive board rendering, arrows, themes, and client-side move state |
| Web Audio API | Synthesized move, capture, check, and drill sound effects |
| pytest / GitHub Actions | Unit, Windows compatibility, and Stockfish API tests on Linux and Windows CI |

## Project Structure

```text
TotoFish/
├── backend/
│   └── totofish/
│       ├── api/
│       │   ├── __init__.py
│       │   └── app.py                  # FastAPI routes, SSE streams, PGN exports, static SPA fallback
│       ├── analysis/
│       │   ├── __init__.py
│       │   ├── batch.py                # Background batch review queue and drill extraction manager
│       │   ├── diagnostics.py          # Activity streak, daily plan, phase accuracy, bleed, clock & motif analytics
│       │   ├── drills.py               # MultiPV=2 blunder puzzle extractor, SM-2 scheduler, Woodpecker filters
│       │   ├── explainer.py            # Deterministic tactical motif detector grounded in Stockfish PVs
│       │   ├── explorer.py             # Personal SQLite / Masters / Club explorer and 7-piece tablebase client
│       │   ├── llm_explainer.py        # Optional off-by-default Ollama / OpenAI-compatible move narrator
│       │   ├── openings.py             # Transposition-aware ECO opening lookup from bundled TSV tables
│       │   ├── repertoire.py           # Branching PGN import/export and EPD-keyed repertoire SRS trainer
│       │   ├── reviewer.py             # Reversed-order Stockfish game review, Smart Deep Review, annotated PGN export
│       │   └── scoring.py              # Lichess win% curve, ACPL, volatility-weighted accuracy, 10 move grades
│       ├── data/
│       │   └── openings/               # Bundled Lichess CC0 ECO tables (a.tsv through e.tsv) and LICENSE.txt
│       ├── db/
│       │   ├── __init__.py
│       │   └── store.py                # Thread-safe SQLite store (games, reviews, deep_evals, repertoires, drills, settings)
│       ├── engine/
│       │   ├── __init__.py
│       │   ├── installer.py            # Cross-platform Stockfish auto-downloader, resolver, and UCI verifier
│       │   └── uci.py                  # Threaded UCI controller for review, streaming MultiPV Deep Dive, and sparring
│       ├── importers/
│       │   ├── __init__.py
│       │   ├── chesscom.py             # Chess.com PubAPI monthly archive sync client
│       │   ├── lichess.py              # Lichess NDJSON game export client
│       │   └── pgn.py                  # Multi-game PGN parser with %clk extraction, think-time math, and deduplication
│       ├── __init__.py
│       ├── cli.py                      # `totofish` / `tf` CLI entrypoints (serve, install-engine, doctor, batch-review)
│       └── config.py                   # OS-native data paths and EngineSettings defaults/validation
│
├── frontend/                           # React 19 + TypeScript + Vite SPA
│   ├── public/
│   │   └── favicon.svg
│   ├── src/
│   │   ├── components/
│   │   │   ├── ChessBoardPanel.tsx     # Interactive chessground board, arrows, themes, and playback controls
│   │   │   ├── DiagnosticsView.tsx     # Today's Plan, 7-day streak, phase accuracy, opening bleed, clock & motif charts
│   │   │   ├── DrillsView.tsx          # SM-2 blunder drills, filtered Woodpecker cycles + SVG chart, conversion sparring
│   │   │   ├── EngineSettingsModal.tsx # Engine threads/hash/depth, Syzygy, board theme, Coach LLM, and sparring config
│   │   │   ├── EvalBar.tsx             # Vertical mate/centipawn advantage bar
│   │   │   ├── EvalChart.tsx           # Interactive game win-probability / eval graph
│   │   │   ├── ExplorerPanel.tsx       # Personal / Masters / Club explorer with W/D/L bars and local game links
│   │   │   ├── ImportModal.tsx         # Chess.com sync, Lichess sync, PGN upload/paste, and FEN quick launch
│   │   │   ├── RepertoireView.tsx      # Build & Train repertoire UI with PGN I/O, explorer, and 1-4 recall keys
│   │   │   └── ReviewPanel.tsx         # Summary, Move Review, Explorer, and streaming Deep Dive + tablebase tabs
│   │   ├── utils/
│   │   │   ├── chess.ts                # Eval formatting, clock display, material diff, and chess.js helpers
│   │   │   └── sound.ts                # Synthesized Web Audio move, capture, check, and drill sound effects
│   │   ├── App.tsx                     # Top-level layout, navigation, game library sidebar, and global hotkeys
│   │   ├── api.ts                      # Typed REST and Server-Sent Events API client
│   │   ├── index.css                   # Dark-mode design tokens and 3 board themes (Slate, Graphite, Emerald)
│   │   ├── main.tsx                    # React entry point
│   │   └── types.ts                    # Shared TypeScript interfaces
│   ├── index.html
│   ├── package.json
│   ├── package-lock.json
│   ├── tsconfig.json                   # Plus tsconfig.app.json and tsconfig.node.json
│   └── vite.config.ts                  # Dev proxy (/api -> 127.0.0.1:8000) and production build config
│
├── desktop/                            # Native Rust desktop app (eframe / egui, zero WebView)
│   ├── assets/
│   │   ├── openings/                   # Embedded Lichess CC0 ECO tables (a.tsv through e.tsv)
│   │   └── pieces/                     # Embedded SVG piece set rasterized via resvg
│   ├── src/
│   │   ├── academy/                    # Chess Academy core (curriculum, openings SRS, master studies, endgame lab, tactics)
│   │   ├── analysis/                   # Scoring, openings, explainer, LLM, reviewer, explorer, repertoire, drills, diagnostics
│   │   ├── db/store.rs                 # Shared 11-table SQLite schema + 6 additive academy_* tables
│   │   ├── engine/                     # Stockfish auto-downloader/verifier and warm multi-worker UCI pool
│   │   ├── importers/                  # PGN parser (%clk + think-time), Chess.com PubAPI, Lichess NDJSON
│   │   ├── ui/                         # eframe shell, painted board, EvalBar, charts, modals, 5 views (incl. Academy)
│   │   ├── audio.rs                    # Pure-Rust WAV sound synthesizer (no ALSA dev dep)
│   │   ├── chess_util.rs               # shakmaty helpers, legal moves, SAN/PV, formatting
│   │   ├── config.rs                   # OS data dirs, EngineSettings, ReviewMode presets, BoardTheme
│   │   ├── lib.rs                      # Library crate exposing core and UI modules
│   │   ├── main.rs                     # Native desktop binary entrypoint
│   │   └── models.rs                   # Serde models matching SQLite and review payloads
│   ├── tests/
│   │   ├── academy_tests.rs            # Academy legality, SQLite roundtrip, session, and Stockfish puzzle checks
│   │   └── core_tests.rs               # Offline unit, SQLite compat, and live Stockfish tests
│   └── Cargo.toml
│
├── scripts/
│   ├── setup.ps1                       # Windows PowerShell bootstrap (venv, frontend build, Stockfish install)
│   └── run.ps1                         # Windows PowerShell launcher for `totofish serve`
│
├── tests/                              # Automated pytest unit, Windows compatibility, and Stockfish API tests
│   ├── test_api_integration.py
│   ├── test_diagnostics.py
│   ├── test_drills_sparring.py
│   ├── test_explainer.py
│   ├── test_explorer_and_pgn.py
│   ├── test_llm_explainer.py
│   ├── test_openings.py
│   ├── test_pgn_importers.py
│   ├── test_repertoire.py
│   ├── test_review_speed.py
│   ├── test_scoring.py
│   ├── test_store.py
│   └── test_windows_compat.py
│
├── .github/
│   └── workflows/
│       └── ci.yml                      # CI matrix: backend (ubuntu/windows), frontend build, desktop (ubuntu/windows)
│
├── .gitignore
├── LICENSE                             # GPL-3.0-or-later
├── pyproject.toml                      # Package metadata, dependencies, and `totofish` / `tf` CLI scripts
└── README.md
```

## Core Modules & Workflow

### 1. Game Sync, Library & Position Launch

`importers/chesscom.py`, `importers/lichess.py`, `importers/pgn.py`, and `ImportModal.tsx` handle bringing games and positions into the workspace.

- Fetches games from Chess.com PubAPI monthly archives and Lichess NDJSON exports, or accepts multi-game PGN paste/upload.
- Parses `%clk` annotations and computes elapsed time spent per move, storing games in SQLite with `pgn_hash` deduplication and source/search filtering.
- Supports launching directly from a pasted FEN into Deep Dive or sparring without saving a game.

### 2. Fast Parallel Game Review, Scoring & PGN Export

`analysis/reviewer.py`, `analysis/scoring.py`, `analysis/openings.py`, `analysis/explainer.py`, and `analysis/llm_explainer.py` power full-game review.

- Uses a pre-warmed multi-worker native Stockfish pool (`Threads=1, Hash=64 MB` per worker), 4-ply backward micro-batches for transposition-table reuse, forced single-move skipping, two-pass selective `MultiPV=2` (only on blunders, sacrifices, and tactical/forcing candidates), and a persistent SQLite `position_evals` cache.
- Offers 4 review speed presets: `Ultra` (`d16`, 25k nodes), `Fast` (`d18`, 50k nodes, default), `Strong` (`d22`, 180k nodes), and `Exact` (uncapped depth).
- Computes Lichess win-probability accuracy (volatility-weighted mean blended with a floor-guarded harmonic mean), ACPL (centipawn loss clamped to `1000`), phase accuracy (opening/middlegame/endgame), and an estimated performance Elo heuristic.
- Detects openings with transpositions using bundled CC0 ECO TSV files (`a.tsv` through `e.tsv`), rejecting book labels whenever a move allows mate or loses more than `10%` win probability.
- Produces deterministic rule-based tactical explanations grounded in Stockfish PVs, with an optional off-by-default Coach LLM narrator (Ollama or OpenAI-compatible API).
- Exports downloadable annotated PGNs containing `[%eval]`, `[%clk]`, NAGs, comments, and best-line variations.

**Move grading rules (`scoring.py`)**

| Grade | Rule |
|---|---|
| `book` | Matches bundled ECO book line (rejected if allowing mate or `win_loss > 10.0%`) |
| `brilliant` | Top move (or `win_loss <= 1.5%`), sacrifice, `win_before < 85.0%`, `win_after >= 55.0%`, and `pv_gap_win >= 5.0%` |
| `great` | Top move (or `win_loss <= 1.5%`), `pv_gap_win >= 12.0%`, and `win_before < 90.0%` |
| `best` | Stockfish top choice or `win_loss <= 0.5%` |
| `excellent` | `0.5% < win_loss <= 2.5%` |
| `good` | `2.5% < win_loss <= 5.0%` |
| `inaccuracy` | `5.0% < win_loss <= 10.0%` |
| `mistake` | `10.0% < win_loss <= 20.0%` |
| `missed_win` | `win_before >= 75.0%`, `35.0% <= win_after < 58.0%`, and `win_loss >= 15.0%` |
| `blunder` | `win_loss > 20.0%` or allows a forced mate when none existed before |

### 3. Opening Explorer, 7-Piece Tablebase & Live Deep Dive

`analysis/explorer.py`, `engine/uci.py`, `ExplorerPanel.tsx`, and `ReviewPanel.tsx` cover interactive position exploration.

- Queries your local SQLite library (`Personal`), master games (`Masters`), or club games (`Club`) with W/D/L bars and links to matching local games.
- Streams `MultiPV 1-5` evaluations over SSE with an `Auto-follow` toggle, persisting lines in `deep_evals` for instant reuse.
- Runs automatic 7-piece endgame tablebase lookups (`DTM`/`DTZ`) inside Deep Dive when 7 or fewer pieces remain, and supports one-click Smart Deep Review of key turning points.

### 4. Opening Repertoire Builder & SRS Trainer

`analysis/repertoire.py` and `RepertoireView.tsx` provide spaced-repetition opening prep.

- Creates White or Black repertoires from any starting FEN and imports or exports branching PGN variations.
- Keys nodes by EPD so transpositions merge automatically inside a repertoire tree.
- Lets you add moves by dragging on the board or clicking explorer candidates, then drill due lines with `1`-`4` recall hotkeys (`Again` / `Hard` / `Good` / `Easy`).

### 5. Whole-History Diagnostics & Batch Review

`analysis/batch.py`, `analysis/diagnostics.py`, and `DiagnosticsView.tsx` turn reviewed games into long-term analytics.

- Runs unreviewed games through a background batch review queue (or `totofish batch-review`) and extracts new blunder drills automatically.
- Displays Today's Plan quick actions, a 7-day activity streak strip, and average phase accuracy across reviewed games.
- Measures opening eval bleed by color, `%clk` and think-time blunder rates, blown winning positions (`>= 80%` win chance not converted), and recurring tactical motifs.

### 6. Blunder Drills, Woodpecker Cycles & Conversion Sparring

`analysis/drills.py`, `engine/uci.py`, and `DrillsView.tsx` handle targeted practice.

- Extracts `MultiPV 2`-verified blunder puzzles from reviewed games and schedules them with SM-2 spaced repetition (with an `Auto-next` toggle).
- Builds Woodpecker sets filtered by motif, color, and minimum PV gap, tracking cycle-over-cycle accuracy and elapsed time with inline SVG charts and speedup tables.
- Runs conversion sparring against Stockfish (`UCI_LimitStrength` / `UCI_Elo`, `1320`-`3190`) or a custom UCI command (such as Maia via `lc0`) on an isolated engine process so reviews and Deep Dive stay unaffected.

## Installation

### Prerequisites

- Python 3.11+
- Node.js 20+ (only needed to build the frontend bundle)

### Windows (PowerShell)

Use the helper scripts:

```powershell
git clone https://github.com/TotoPalacios/TotoFish.git
cd TotoFish
.\scripts\setup.ps1
.\scripts\run.ps1
```

If Python 3.11+ or Node.js 20+ is missing (or `python` triggers the Microsoft Store alias), install them with `winget install Python.Python.3.12` and `winget install OpenJS.NodeJS.LTS`, reopen PowerShell, and re-run `.\scripts\setup.ps1` (or pass `-Python "C:\path\to\python.exe"`).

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

### Optional Dev Mode

Run the backend and Vite dev server separately (Vite proxies `/api` requests to `http://127.0.0.1:8000`):

```bash
totofish serve --no-browser
```

```bash
cd frontend
npm run dev
```

## Native Rust Desktop App (`desktop/`)

A standalone native desktop binary built with `eframe` / `egui` (`glow` + `persistence`) lives under `desktop/`. It embeds the ECO opening tables and SVG chess pieces, reuses the exact same 11-table SQLite database (`totofish.db`) plus 6 additive `academy_*` tables, and has no WebView, Electron, or Tauri dependency.

The desktop app also includes the built-in **Academy** tab with five local training modules:

- **Structured Curriculum:** Four-tier learning path (12 lessons covering opening principles, strategic core, pawn structures, and tournament mastery) with board walkthroughs and guided exercises.
- **Spaced-Repetition Opening Trainer:** Five built-in repertoires plus custom PGN import, pairing a Study Mode (strategic idea per move) with an SRS Drill Mode (`1`-`4` recall hotkeys).
- **Middlegame Master Game Trainer:** Six annotated classic-style games oriented to the winning side, scoring candidate moves against the study move and background Stockfish evaluations.
- **Endgame Lab:** Eighteen drills across six categories (king and pawn, rook endgames, minor pieces, opposite-colored bishops, queen vs pawn, and fortresses) played live against local Stockfish over UCI.
- **Tactics & Calculation Trainer:** Twenty-four Stockfish-verified multi-ply puzzles across six motifs with a rated Standard mode and repeatable Timed Drill runs.

Build and run from the repository root (or download the prebuilt `TotoFish.exe` from [GitHub Releases](https://github.com/TotoPalacios/TotoFish/releases/latest) and double-click to open):

```bash
cargo build --release --manifest-path desktop/Cargo.toml
cargo run --release --manifest-path desktop/Cargo.toml
```

Run the Rust tests (including live Stockfish checks when a Stockfish binary is present):

```bash
cargo test --manifest-path desktop/Cargo.toml
```

On Linux, building requires `pkg-config`, `libssl-dev`, `libgl1-mesa-dev`, `libx11-dev`, `libxcb1-dev`, `libxkbcommon-dev`, and `libwayland-dev`. On Windows, no extra system libraries are needed.

## Configuration

### Local Data Directory

By default, TotoFish stores `totofish.db` and any downloaded Stockfish binary under an OS-native data directory (override with `TOTOFISH_DATA_DIR` or `TOTO_FISH_DATA_DIR`):

- Windows: `%LOCALAPPDATA%\TotoFish`
- macOS: `~/Library/Application Support/TotoFish`
- Linux: `~/.local/share/totofish`

### Stockfish Resolution Order

`engine/installer.py` resolves the Stockfish binary in the following order:

1. Saved `stockfish_path` in SQLite settings (`Settings -> Engine`).
2. `STOCKFISH_PATH` environment variable.
3. Managed binary inside `<data_dir>/bin/stockfish.exe` (Windows) or `<data_dir>/bin/stockfish` (macOS/Linux), installed via `totofish install-engine`.
4. System `PATH` (`stockfish` / `stockfish.exe`) and common OS install locations (`Program Files`, `%LOCALAPPDATA%`, and `~/Downloads` on Windows; `/usr/games/stockfish`, `/usr/local/bin/stockfish`, `/usr/bin/stockfish`, and `/opt/homebrew/bin/stockfish` on Unix/macOS).

Default engine settings (`config.py`) use `threads = max(1, min(4, cpu_count // 2))`, `hash_mb = 256`, `review_depth = 18`, `deep_depth = 26`, `deep_multipv = 3`, and `sparring_elo = 1600`.

### Optional Coach LLM & Custom UCI Sparring

- **Ollama (local):** Install Ollama, pull a model (for example `ollama pull llama3.2:3b`), open `Settings -> Coach LLM`, enable it, and click `Test Connection`.
- **OpenAI-compatible API:** Select `OpenAI-compatible API`, configure Base URL and Model, and provide an API key (or export `TOTOFISH_LLM_API_KEY`). Saved keys are masked by `GET /api/settings`.
- **Maia / custom UCI sparring:** Open `Settings -> Sparring` and set a custom UCI engine command, such as `"C:\tools\lc0\lc0.exe" --weights="C:\models\maia-1500.pb.gz"`.

### UI Preferences

Choose from 3 board themes (`Slate`, `Graphite`, `Emerald`) under `Settings` and toggle synthesized Web Audio sounds from the topbar.

## Testing

Install dev dependencies and run the backend test suite (35 tests):

```bash
pip install -e ".[dev]"
pytest -v
```

`tests/test_api_integration.py` expects a working local Stockfish binary (run `totofish install-engine` first).

Build and lint the frontend:

```bash
npm --prefix frontend run build
npm --prefix frontend run lint
```

GitHub Actions CI (`.github/workflows/ci.yml`) runs the full backend suite with live Stockfish downloads on both `ubuntu-latest` and `windows-latest`, plus the frontend production build.

## Usage

Both `totofish` and `tf` are installed as CLI aliases.

### 1. Install and verify native Stockfish

Downloads the latest official Stockfish release (falling back to a direct GitHub release URL if API rate limits hit) and checks UCI health:

```bash
totofish install-engine
totofish doctor
```

### 2. Launch the web app

Starts FastAPI and opens `http://127.0.0.1:8000` in your default browser (pass `--no-browser` when running headless):

```bash
totofish serve [--host 127.0.0.1] [--port 8000] [--no-browser]
```

On Windows, you can also use the launcher script:

```powershell
.\scripts\run.ps1
```

### 3. Batch-review unreviewed games

Reviews unreviewed games already imported into SQLite and extracts verified blunder drills:

```bash
totofish batch-review [--limit 50] [--mode ultra|fast|strong|exact] [--depth 18] [--player USERNAME]
```

## Local Storage & Outputs

All persistent data lives inside `<data_dir>/totofish.db` unless you export PGNs manually:

| Table / Artifact | Description |
|---|---|
| `games` | Imported Chess.com, Lichess, and PGN games with metadata, ECO, PGN text, and `pgn_hash` deduplication |
| `reviews` | Per-game review summaries (engine name, depth, accuracy, ACPL, opening, `summary_json`, deep-review flag) |
| `move_reviews` | Move-by-move evaluations, win% before/after, clock and think times, PVs, grades, explanations, and tactical tags |
| `deep_evals` | Cached Deep Dive `MultiPV` results keyed by `(fen_key, depth, multipv)` |
| `position_evals` | Persistent review cache keyed by `fen_key` so repeated openings and re-reviews skip Stockfish |
| `repertoires` | User opening repertoires (name, color, starting `root_fen`) |
| `repertoire_nodes` | EPD-keyed repertoire moves with comments and SM-2 scheduling state |
| `drills` | `MultiPV 2`-verified blunder puzzles with SM-2 interval, ease factor, reps, lapses, and due date |
| `woodpecker_cycles` | Filtered Woodpecker set definitions, progress counters, cycle number, and elapsed time |
| `drill_attempts` | Per-attempt solve status and response timing for SM-2 and Woodpecker sessions |
| `settings` | Persisted engine, Coach LLM, sparring, and UI settings |
| Annotated `.pgn` export | On-demand download with `[%eval]`, `[%clk]`, NAGs, comments, and best-line variations |

## Limitations & Notes

- Games reviewed before v0.3 keep null `phase_accuracy` and `estimated_elo` until re-reviewed.
- `Masters` / `Club` Explorer and 7-piece Tablebase lookups query public Lichess APIs when online and return unavailable offline (`Personal` explorer runs 100% locally on SQLite).
- Clock and time-trouble diagnostics depend on PGN `[%clk]` annotations.
- Estimated performance Elo is an accuracy-derived heuristic, not an official rating.
- Coach LLM phrasing is off by default and requires a local Ollama server or a user-supplied API key.

## Legal & License

TotoFish is licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE) for the full text and [LICENSE-TotoFish](LICENSE-TotoFish) for copyright details.

- **Stockfish** is called as a separate native process over UCI and is licensed under GPLv3. Source code: <https://github.com/official-stockfish/Stockfish>
- **python-chess** and **chessground** are licensed under GPL-3.0-or-later.
- **ECO Opening Data** (`backend/totofish/data/openings/a.tsv` through `e.tsv`) comes from [lichess-org/chess-openings](https://github.com/lichess-org/chess-openings) under CC0 1.0 Public Domain.

TotoFish is an independent open-source project and is not affiliated with, endorsed by, or sponsored by the Stockfish developers, Chess.com, or Lichess.
