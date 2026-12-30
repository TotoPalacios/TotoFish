# Graph Report - TotoFish  (2026-12-30)

## Corpus Check
- cluster-only mode — file stats not available

## Summary
- 2244 nodes · 6265 edges · 95 communities (72 shown, 23 thin omitted)
- Extraction: 90% EXTRACTED · 10% INFERRED · 0% AMBIGUOUS · INFERRED: 639 edges (avg confidence: 0.86)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `b2fc188a`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- render_repertoire_view
- uci.rs
- cli.py
- Store
- pgn.rs
- reviewer.py
- create_app
- Store
- AcademyBoardSession
- with
- app.py
- reviewer.rs
- ReviewPanel.tsx
- config.rs
- api.ts
- drills_view.rs
- normalize_fen_key
- src/models.rs
- theme.rs
- home_view.rs
- tactics_tab.rs
- review_panel.rs
- TotoFishApp
- academy/openings.rs
- repertoire.rs
- StockfishService
- chess
- OpeningBook
- DrillsView.tsx
- store.rs
- parse_fen
- RepertoireView.tsx
- AudioPlayer
- pieces.rs
- board.rs
- pgn.py
- package.json
- EngineSettings
- diagnostics.rs
- types.ts
- academy_tests.rs
- react
- app.rs
- explorer.rs
- CurriculumTier
- TacticsTabState
- AppEvent
- compilerOptions
- explainer.rs
- explorer_panel.rs
- charts.rs
- render_settings_modal
- endgame_lab.rs
- compilerOptions
- .new
- AcademyViewState
- repertoire_view.rs
- audio.rs
- EngineSettingsModal.tsx
- render_guess_move_tab
- drills.rs
- normalize_fen_key
- AcademyHotkey
- EndgameTabState
- AppView
- scoring.rs
- CurriculumTabState
- TacticMotif
- guess_move.rs
- MoveResolution
- DrillItem
- ImportAction
- ImportModalState
- SrsUpdate
- AcademySubTab
- .oxlintrc.json
- AnalysisTab
- setup.ps1
- .start_batch_review
- tsconfig.json
- totofish
- totofish-desktop

## God Nodes (most connected - your core abstractions)
1. `create_app()` - 84 edges
2. `Store` - 71 edges
3. `TotoFishApp` - 69 edges
4. `render_repertoire_view()` - 65 edges
5. `Store` - 64 edges
6. `parse_fen()` - 59 edges
7. `RepertoireViewState` - 46 edges
8. `uci_to_move()` - 44 edges
9. `AcademyBoardSession` - 40 edges
10. `review_game()` - 37 edges

## Surprising Connections (you probably didn't know these)
- `_line()` --uses--> `EngineLine`  [INFERRED]
  tests/test_review_speed.py → backend/totofish/engine/uci.py
- `_RecordingMockEngine` --uses--> `EngineLine`  [INFERRED]
  tests/test_review_speed.py → backend/totofish/engine/uci.py
- `test_two_pass_runs_multipv2_only_on_candidates()` --uses--> `EngineLine`  [INFERRED]
  tests/test_review_speed.py → backend/totofish/engine/uci.py
- `test_real_stockfish_ultra_mode_and_eval_cache_speed()` --uses--> `StockfishService`  [INFERRED]
  tests/test_review_speed.py → backend/totofish/engine/uci.py
- `test_real_stockfish_ultra_mode_and_eval_cache_speed()` --uses--> `RuleBasedExplainer`  [INFERRED]
  tests/test_review_speed.py → backend/totofish/analysis/explainer.py

## Import Cycles
- 2-file cycle: `desktop/src/academy/endgame_lab.rs -> desktop/src/academy/session.rs -> desktop/src/academy/endgame_lab.rs`

## Communities (95 total, 23 thin omitted)

### Community 0 - "render_repertoire_view"
Cohesion: 0.05
Nodes (43): count_movetext_plies(), detect_opening(), entry_moves_history(), epd_from_opening_movetext(), lookup_opening_by_fen(), opening_catalog(), opening_families(), OpeningBook (+35 more)

### Community 1 - "uci.rs"
Cohesion: 0.06
Nodes (26): apply_no_window(), binary_filename(), common_candidates(), detect_stockfish(), expand_tilde(), fallback_asset_name(), find_in_path(), GITHUB_RELEASES_URL (+18 more)

### Community 2 - "cli.py"
Cohesion: 0.06
Nodes (28): build_parser(), cmd_batch_review(), cmd_doctor(), cmd_install_engine(), cmd_serve(), main(), AppPaths, default_review_workers() (+20 more)

### Community 3 - "Store"
Cohesion: 0.09
Nodes (17): _move_params(), _row_to_cycle(), _row_to_drill(), _row_to_game(), _row_to_move(), _should_replace_eval(), Store, _utc_now() (+9 more)

### Community 4 - "pgn.rs"
Cohesion: 0.07
Nodes (29): build_prompt(), call_llm(), clean_text(), format_score(), narrate_move(), resolve_api_key(), test_llm_connection(), fetch_chesscom_games() (+21 more)

### Community 5 - "reviewer.py"
Cohesion: 0.07
Nodes (34): is_piece_sacrifice(), MoveExplainer, _build_move_record(), _cache_satisfies(), _chunk_items(), _count_non_king_pieces(), deep_review_key_moments(), _estimate_perf_elo() (+26 more)

### Community 6 - "create_app"
Cohesion: 0.06
Nodes (33): create_app(), api_batch_start(), api_install_engine(), api_sparring_move(), api_test_llm(), _auto_extract_drills(), deep_dive_stream(), cached_stream() (+25 more)

### Community 7 - "Store"
Cohesion: 0.10
Nodes (7): EndgameProgress, LessonProgress, MasterGameProgress, TacticsPuzzleStat, TimedDrillRun, Store, utc_now_iso()

### Community 8 - "AcademyBoardSession"
Cohesion: 0.07
Nodes (23): evaluate_endgame_state(), EndgameGoal, HoldDraw, Win, AcademyBoardSession, endgame_outcome_feedback(), EndgameOutcome, DrawHeld (+15 more)

### Community 9 - "with"
Cohesion: 0.06
Nodes (46): runs-on, steps, strategy, runs-on, steps, strategy, GH_TOKEN, RUSTFLAGS (+38 more)

### Community 10 - "app.py"
Cohesion: 0.07
Nodes (28): add_repertoire_move(), compute_repertoire_srs(), export_repertoire_pgn(), build(), import_repertoire_pgn(), walk(), BatchReviewStartRequest, ChessComImportRequest (+20 more)

### Community 11 - "reviewer.rs"
Cohesion: 0.09
Nodes (24): BOOK_SANITY_NODES, build_move_record(), cache_satisfies(), deep_review_key_moments(), estimate_perf_elo(), export_annotated_pgn(), fmt_pgn_eval(), KEY_GRADES (+16 more)

### Community 12 - "ReviewPanel.tsx"
Cohesion: 0.09
Nodes (38): annotatedPgnUrl(), fetchTablebase(), ChessBoardPanel(), renderStrip(), ChessBoardPanelProps, PlayerStrip, EvalBar(), EvalBarProps (+30 more)

### Community 13 - "config.rs"
Cohesion: 0.07
Nodes (20): AppPaths, BoardTheme, .ALL, Emerald, Graphite, Slate, cpu_count(), default_review_workers() (+12 more)

### Community 14 - "api.ts"
Cohesion: 0.10
Nodes (37): cancelBatchReview(), deleteGame(), fetchBatchStatus(), fetchDiagnostics(), fetchHealth(), fetchSettings(), getGameDetail(), listGames() (+29 more)

### Community 15 - "drills_view.rs"
Cohesion: 0.13
Nodes (15): SparringMoveResult, auto_next_fires_cancels_and_handles_end_of_queue(), DrillsActions, DrillsSubTab, Sparring, Srs, Woodpecker, DrillsViewState (+7 more)

### Community 16 - "normalize_fen_key"
Cohesion: 0.09
Nodes (23): _clock_bucket(), compute_diagnostics(), _mover_cp(), _outcome_for_color(), summarize_woodpecker_groups(), _think_bucket(), _cache_get(), _cache_set() (+15 more)

### Community 17 - "src/models.rs"
Cohesion: 0.08
Nodes (36): ActivityDay, ActivitySummary, BatchReviewStatus, BlownWin, ClockBucketRow, DeepDiveSnapshot, DiagnosticsData, DiagnosticsOverview (+28 more)

### Community 18 - "theme.rs"
Cohesion: 0.08
Nodes (20): DiagnosticsActions, DiagnosticsViewState, kpi_card(), render_diagnostics_view(), render_import_modal(), ACCENT_RED_HOVER, BG_CHART, board_colors() (+12 more)

### Community 19 - "home_view.rs"
Cohesion: 0.13
Nodes (22): BlunderStatsPreview, extract_pgn_country(), HomeViewActions, HomeViewProps, HomeViewState, INDEX_GOLD, LastGamePreview, paint_blunder_monte_carlo_preview() (+14 more)

### Community 20 - "tactics_tab.rs"
Cohesion: 0.23
Nodes (24): color_from_str(), FeedbackTone, Bad, Good, Neutral, Warn, SessionFeedback, AcademyUiActions (+16 more)

### Community 21 - "review_panel.rs"
Cohesion: 0.16
Nodes (21): format_clock(), format_nodes(), friendly_eval_label(), render_deep_tab(), render_grade_stat_pill(), render_move_card(), render_move_cell(), render_move_table_base() (+13 more)

### Community 23 - "academy/openings.rs"
Cohesion: 0.16
Nodes (20): OpeningCourse, OpeningLineNode, OpeningSrsState, build_courses(), builtin_opening_courses(), course_from_custom_rep(), course_mastery_pct(), due_nodes_for_course() (+12 more)

### Community 24 - "repertoire.rs"
Cohesion: 0.12
Nodes (11): add_repertoire_move(), compute_repertoire_srs(), export_repertoire_pgn(), import_repertoire_pgn(), ParsedRepMove, RepertoireVisitor, RepFrame, RepMovetextState (+3 more)

### Community 25 - "StockfishService"
Cohesion: 0.13
Nodes (9): DeepDiveSnapshot, EngineLine, _info_to_line(), _popen_kwargs(), _score_to_white_cp_mate(), StockfishService, _run_worker(), _warm() (+1 more)

### Community 26 - "chess"
Cohesion: 0.13
Nodes (20): compute_sm2(), extract_drills_from_review(), _detect_back_rank(), _detect_fork(), _detect_hanging_piece(), _detect_pin_created(), _format_cp(), _material_balance() (+12 more)

### Community 27 - "OpeningBook"
Cohesion: 0.11
Nodes (11): BatchReviewManager, _epd_key(), OpeningBook, OpeningMatch, test_opening_book_detects_ruy_lopez_and_book_ply(), test_opening_book_matches_transpositions(), _uci_from_san(), _line() (+3 more)

### Community 28 - "DrillsView.tsx"
Cohesion: 0.11
Nodes (31): createWoodpeckerCycle(), deleteWoodpeckerCycle(), generateDrills(), getWoodpeckerCycle(), jsonRequest(), listDrills(), listWoodpeckerCycles(), requestSparringMove() (+23 more)

### Community 29 - "store.rs"
Cohesion: 0.10
Nodes (11): backfill_move_fen_keys(), migrate_columns(), row_to_cycle(), row_to_game(), row_to_game_joined(), row_to_move_review(), row_to_repertoire(), row_to_review() (+3 more)

### Community 30 - "parse_fen"
Cohesion: 0.16
Nodes (19): score_candidate_move(), build_line_nodes(), parse_entry_moves(), find_legal_move(), is_promotion_move(), legal_dests(), move_to_san(), parse_fen() (+11 more)

### Community 31 - "RepertoireView.tsx"
Cohesion: 0.14
Nodes (30): addRepertoireMove(), createRepertoire(), deleteRepertoire(), deleteRepertoireMove(), exportRepertoirePgnUrl(), getRepertoire(), importRepertoirePgn(), listDueRepertoireNodes() (+22 more)

### Community 32 - "AudioPlayer"
Cohesion: 0.10
Nodes (13): AudioPlayer, play_wav_bytes(), render_curriculum_tab(), render_endgame_tab(), arrow_color_for(), highlights_from_specs(), render_academy_view(), render_tactics_tab() (+5 more)

### Community 33 - "pieces.rs"
Cohesion: 0.09
Nodes (15): piece_index(), PIECE_PX, rasterize_svg(), SVG_BB, SVG_BK, SVG_BN, SVG_BP, SVG_BQ (+7 more)

### Community 35 - "board.rs"
Cohesion: 0.16
Nodes (16): material_diff(), BoardActions, BoardInteraction, BoardProps, consume_wheel_delta(), paint_arrow(), PendingMove, PlayerStrip (+8 more)

### Community 36 - "pgn.py"
Cohesion: 0.13
Nodes (14): get_game(), fetch_chesscom_games(), fetch_lichess_games(), _build_played_at(), compute_pgn_hash(), infer_time_class(), parse_clock_comment(), _parse_int() (+6 more)

### Community 37 - "package.json"
Cohesion: 0.10
Nodes (24): devDependencies, oxlint@^1.98.0, @types/node@^26.6.12, @types/react@^19.3.4, @types/react-dom@^19.3.0, typescript@~7.1.2, vite@^8.4.5, @vitejs/plugin-react@^6.3.1 (+16 more)

### Community 38 - "EngineSettings"
Cohesion: 0.18
Nodes (13): _build_prompt(), _call_llm(), check_llm_connection(), _clean_text(), _format_score(), LlmMoveNarrator, _pv_san(), _resolve_api_key() (+5 more)

### Community 39 - "diagnostics.rs"
Cohesion: 0.12
Nodes (16): avg(), avg_opt(), BucketAcc, clock_bucket(), CLOCK_BUCKETS, compute_diagnostics(), mover_cp(), NEGATIVE_GRADES (+8 more)

### Community 40 - "types.ts"
Cohesion: 0.10
Nodes (22): fetchExplorer(), ExplorerPanel(), ExplorerPanelProps, ActivitySummary, ClockBucketRow, ExplorerGameRef, ExplorerMove, ExplorerResponse (+14 more)

### Community 41 - "academy_tests.rs"
Cohesion: 0.13
Nodes (10): TacticsPuzzle, build_puzzle_queue(), build_puzzles(), s(), tactics_puzzles(), update_tactics_rating(), academy_sqlite_roundtrip_and_session_transitions(), find_stockfish_bin() (+2 more)

### Community 42 - "react"
Cohesion: 0.11
Nodes (18): dependencies, chess.js@^1.4.0, chessground@^9.2.1, react@^19.3.1, react-dom@^19.3.1, importChessCom(), importLichess(), importPgn() (+10 more)

### Community 43 - "app.rs"
Cohesion: 0.10
Nodes (5): LOGO_HERO_DARK_PNG, LOGO_HERO_LIGHT_PNG, LOGO_TOPBAR_DARK_PNG, LOGO_TOPBAR_LIGHT_PNG, VariationState

### Community 44 - "explorer.rs"
Cohesion: 0.15
Nodes (9): BoundedCache, BoundedCache<V>, explorer_cache(), MAX_CACHE_ENTRIES, query_explorer(), query_tablebase(), tablebase_cache(), USER_AGENT (+1 more)

### Community 45 - "CurriculumTier"
Cohesion: 0.13
Nodes (16): ann(), build_lessons(), s(), sv(), BoardAnnotation, CurriculumTier, .ALL, Foundations (+8 more)

### Community 46 - "TacticsTabState"
Cohesion: 0.13
Nodes (9): TimedDrillSession, TacticsSubMode, Standard, Timed, TacticsTabState, TimedPreset, Min3, Min5 (+1 more)

### Community 47 - "AppEvent"
Cohesion: 0.10
Nodes (16): AppEvent, AcademyEndgameReply, AcademyGuessScored, AcademyHintReady, DeepDiveFinished, DeepDiveUpdate, DeepReviewFinished, EngineStatus (+8 more)

### Community 48 - "compilerOptions"
Cohesion: 0.10
Nodes (19): compilerOptions, allowArbitraryExtensions, allowImportingTsExtensions, erasableSyntaxOnly, jsx, lib, module, moduleDetection (+11 more)

### Community 49 - "explainer.rs"
Cohesion: 0.30
Nodes (13): detect_back_rank(), detect_fork(), detect_hanging_piece(), detect_pin_created(), explain_move(), format_cp(), is_piece_sacrifice(), is_pinned_to_king() (+5 more)

### Community 50 - "explorer_panel.rs"
Cohesion: 0.16
Nodes (6): render_wdl_bar(), ExplorerAction, None, OpenGame, SelectMove, ExplorerWidgetState

### Community 51 - "charts.rs"
Cohesion: 0.19
Nodes (6): format_eval(), render_blunder_bars(), render_eval_chart(), render_eval_timeline(), render_woodpecker_chart(), grade_meta()

### Community 52 - "render_settings_modal"
Cohesion: 0.16
Nodes (12): non_empty(), render_settings_modal(), SettingsAction, InstallStockfish, None, Save, TestLlm, SettingsModalState (+4 more)

### Community 53 - "endgame_lab.rs"
Cohesion: 0.15
Nodes (12): build_drills(), drill_color(), s(), EndgameCategory, .ALL, Fortresses, KingAndPawn, MinorPieces (+4 more)

### Community 54 - "compilerOptions"
Cohesion: 0.12
Nodes (16): compilerOptions, allowImportingTsExtensions, erasableSyntaxOnly, lib, module, moduleDetection, noEmit, noFallthroughCasesInSwitch (+8 more)

### Community 55 - ".new"
Cohesion: 0.15
Nodes (6): load_png_texture(), APP_ICON_PNG, run_app(), apply_dark_theme(), apply_theme(), install_fonts()

### Community 56 - "AcademyViewState"
Cohesion: 0.28
Nodes (5): endgame_drills(), curated_master_games(), compute_academy_overview(), AcademyOverview, AcademyViewState

### Community 57 - "repertoire_view.rs"
Cohesion: 0.14
Nodes (6): SoundKind, Capture, Check, Correct, Move, Wrong

### Community 58 - "audio.rs"
Cohesion: 0.21
Nodes (9): bank(), SAMPLE_RATE, SoundBank, synth_wav(), ToneSpec, Wave, Saw, Sine (+1 more)

### Community 59 - "EngineSettingsModal.tsx"
Cohesion: 0.22
Nodes (11): installEngine(), testLlmConnection(), updateSettings(), EngineSettingsModal(), handleInstall(), handleSave(), handleTestLlm(), EngineSettingsModalProps (+3 more)

### Community 60 - "render_guess_move_tab"
Cohesion: 0.33
Nodes (3): CandidateScore, GuessMoveTabState, render_guess_move_tab()

### Community 61 - "drills.rs"
Cohesion: 0.26
Nodes (5): compute_sm2(), DRILL_GRADES, extract_drills_from_review(), summarize_woodpecker_groups(), DrillCandidate

### Community 62 - "normalize_fen_key"
Cohesion: 0.17
Nodes (4): normalize_fen_key(), should_replace_eval(), CachedEvalEntry, ReviewMeta

### Community 63 - "AcademyHotkey"
Cohesion: 0.17
Nodes (8): AcademyHotkey, End, Flip, Hint, Home, Left, Rate, Right

### Community 65 - "AppView"
Cohesion: 0.17
Nodes (11): AppView, Academy, Analyze, Diagnostics, Drills, Home, Repertoire, PersistedUiState (+3 more)

### Community 66 - "scoring.rs"
Cohesion: 0.29
Nodes (10): classify_move(), compute_acpl(), CP_CLAMP_ACPL, CP_CLAMP_WIN_PCT, eval_to_win_pct(), game_accuracy(), move_accuracy(), mover_win_pct() (+2 more)

### Community 68 - "TacticMotif"
Cohesion: 0.20
Nodes (8): TacticMotif, .ALL, DiscoveredAttack, ForcingSequence, Fork, MatingPattern, Pin, Skewer

### Community 69 - "guess_move.rs"
Cohesion: 0.43
Nodes (5): build_games(), make_checkpoint(), s(), CandidateCheckpoint, MasterGameStudy

### Community 70 - "MoveResolution"
Cohesion: 0.29
Nodes (7): MoveResolution, CandidateSubmitted, EndgameMoved, Ignored, StepProgress, StepSolved, WrongMove

### Community 72 - "ImportAction"
Cohesion: 0.29
Nodes (7): ImportAction, ImportPgn, None, OpenFenDeep, OpenFenSpar, SyncChessCom, SyncLichess

### Community 73 - "ImportModalState"
Cohesion: 0.29
Nodes (6): ImportModalState, ImportTab, ChessCom, Fen, Lichess, Pgn

### Community 75 - "AcademySubTab"
Cohesion: 0.33
Nodes (6): AcademySubTab, Curriculum, EndgameLab, GuessMove, Openings, Tactics

### Community 76 - ".oxlintrc.json"
Cohesion: 0.33
Nodes (5): plugins, rules, react/only-export-components, react/rules-of-hooks, $schema

### Community 77 - "AnalysisTab"
Cohesion: 0.40
Nodes (5): AnalysisTab, Deep, Explorer, Review, Summary

## Knowledge Gaps
- **128 isolated node(s):** `Drill`, `Guided`, `All`, `Favorites`, `Popular` (+123 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 516 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **23 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `parse_fen()` connect `parse_fen` to `render_repertoire_view`, `uci.rs`, `pgn.rs`, `AcademyBoardSession`, `reviewer.rs`, `drills_view.rs`, `theme.rs`, `home_view.rs`, `tactics_tab.rs`, `TotoFishApp`, `academy/openings.rs`, `repertoire.rs`, `core_tests.rs`, `board.rs`, `academy_tests.rs`, `app.rs`, `TacticsTabState`, `repertoire_view.rs`, `drills.rs`, `guess_move.rs`?**
  _High betweenness centrality (0.069) - this node is a cross-community bridge._
- **Are the 10 inferred relationships involving `create_app()` (e.g. with `BatchReviewManager` and `LlmMoveNarrator`) actually correct?**
  _`create_app()` has 10 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Drill`, `Guided`, `All` to the rest of the system?**
  _128 weakly-connected nodes found - possible missing edges._
- **Should `render_repertoire_view` be split into smaller, more focused modules?**
  _Cohesion score 0.05372405372405373 - nodes in this community are weakly interconnected._
- **Why does `render_repertoire_view()` connect `render_repertoire_view` to `drills_view.rs`, `theme.rs`, `review_panel.rs`, `TotoFishApp`, `academy/openings.rs`, `repertoire.rs`, `parse_fen`, `AudioPlayer`, `board.rs`, `app.rs`, `repertoire_view.rs`, `normalize_fen_key`?**
  _High betweenness centrality (0.036) - this node is a cross-community bridge._
- **Are the 20 inferred relationships involving `Store` (e.g. with `BatchReviewManager` and `query_personal_explorer()`) actually correct?**
  _`Store` has 20 INFERRED edges - model-reasoned connections that need verification._
- **Should `uci.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.05570611261668172 - nodes in this community are weakly interconnected._