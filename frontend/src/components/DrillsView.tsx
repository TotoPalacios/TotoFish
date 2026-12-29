import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Chess } from 'chess.js'
import type { DrawShape } from 'chessground/draw'
import {
  createWoodpeckerCycle,
  deleteWoodpeckerCycle,
  generateDrills,
  getWoodpeckerCycle,
  listDrills,
  listWoodpeckerCycles,
  requestSparringMove,
  startNextWoodpeckerCycle,
  submitDrillAttempt,
} from '../api'
import { ChessBoardPanel } from './ChessBoardPanel'
import type {
  AppSettings,
  BlownWin,
  DrillItem,
  WoodpeckerCycle,
} from '../types'
import {
  GRADE_META,
  STARTING_FEN,
  formatEval,
  isValidPromotion,
  splitUci,
  turnFromFen,
} from '../utils/chess'

export type DrillsSubTab = 'srs' | 'woodpecker' | 'sparring'

export interface SparringSeed {
  fen: string
  label: string
  color: 'white' | 'black'
}

interface DrillsViewProps {
  settings: AppSettings
  engineAvailable: boolean
  initialSubTab: DrillsSubTab
  sparringSeed: SparringSeed | null
  blownWins: BlownWin[]
  onInspectMove: (gameId: number, ply: number) => void
  onOpenDeepDiveFen: (fen: string) => void
}

function formatMs(ms: number): string {
  const sec = Math.max(0, Math.round(ms / 1000))
  const m = Math.floor(sec / 60)
  const s = sec % 60
  return `${m}:${String(s).padStart(2, '0')}`
}

export function DrillsView({
  settings,
  engineAvailable,
  initialSubTab,
  sparringSeed,
  blownWins,
  onInspectMove,
  onOpenDeepDiveFen,
}: DrillsViewProps) {
  const [subTab, setSubTab] = useState<DrillsSubTab>(initialSubTab)

  // srs & shared drill state
  const [drills, setDrills] = useState<DrillItem[]>([])
  const [tags, setTags] = useState<string[]>([])
  const [dueOnly, setDueOnly] = useState(false)
  const [tagFilter, setTagFilter] = useState('')
  const [srsIndex, setSrsIndex] = useState(0)
  const [generating, setGenerating] = useState(false)
  const [drillBanner, setDrillBanner] = useState<{ kind: 'neutral' | 'ok' | 'bad'; text: string } | null>(null)
  const [drillFen, setDrillFen] = useState(STARTING_FEN)
  const [drillLastMove, setDrillLastMove] = useState<[import('chessground/types').Key, import('chessground/types').Key] | null>(null)
  const [drillPvStep, setDrillPvStep] = useState(0)
  const [drillSolved, setDrillSolved] = useState(false)
  const [drillFailedOnce, setDrillFailedOnce] = useState(false)
  const [showHint, setShowHint] = useState(false)
  const drillStartRef = useRef<number>(Date.now())

  // woodpecker state
  const [cycles, setCycles] = useState<WoodpeckerCycle[]>([])
  const [activeCycle, setActiveCycle] = useState<WoodpeckerCycle | null>(null)
  const [cycleDrills, setCycleDrills] = useState<DrillItem[]>([])
  const [newSetName, setNewSetName] = useState('Blunder Cycle')
  const [newSetSize, setNewSetSize] = useState(10)

  // sparring state
  const [sparStartFen, setSparStartFen] = useState(sparringSeed?.fen || STARTING_FEN)
  const [sparFen, setSparFen] = useState(sparringSeed?.fen || STARTING_FEN)
  const [sparHistory, setSparHistory] = useState<Array<{ fen: string; san: string; uci: string }>>([])
  const [sparColor, setSparColor] = useState<'white' | 'black'>(sparringSeed?.color || 'white')
  const [sparElo, setSparElo] = useState(settings.sparring_elo || 1600)
  const [sparFull, setSparFull] = useState(false)
  const [sparUseCustom, setSparUseCustom] = useState(false)
  const [sparThinking, setSparThinking] = useState(false)
  const [sparEval, setSparEval] = useState<{ cp: number | null; mate: number | null }>({ cp: null, mate: null })
  const [sparStatus, setSparStatus] = useState<string>(sparringSeed?.label || 'Play against Stockfish from any position.')
  const [sparGameOver, setSparGameOver] = useState(false)
  const [customFenInput, setCustomFenInput] = useState(sparringSeed?.fen || '')

  useEffect(() => {
    setSubTab(initialSubTab)
  }, [initialSubTab])

  useEffect(() => {
    if (sparringSeed) {
      setSparStartFen(sparringSeed.fen)
      setSparFen(sparringSeed.fen)
      setSparColor(sparringSeed.color)
      setSparHistory([])
      setSparGameOver(false)
      setSparEval({ cp: null, mate: null })
      setSparStatus(`Conversion rematch: ${sparringSeed.label}`)
      setCustomFenInput(sparringSeed.fen)
      setSubTab('sparring')
    }
  }, [sparringSeed])

  const loadDrills = useCallback(async () => {
    try {
      const res = await listDrills({ due_only: dueOnly, tag: tagFilter || undefined })
      setDrills(res.drills)
      setTags(res.tags)
      setSrsIndex(0)
    } catch {
      // keep previous state
    }
  }, [dueOnly, tagFilter])

  const loadCycles = useCallback(async () => {
    try {
      const res = await listWoodpeckerCycles()
      setCycles(res.cycles)
    } catch {
      // ignore
    }
  }, [])

  useEffect(() => {
    void loadDrills()
    void loadCycles()
  }, [loadDrills, loadCycles])

  const activeDrill: DrillItem | null =
    subTab === 'woodpecker'
      ? activeCycle && activeCycle.status === 'active'
        ? cycleDrills[activeCycle.current_index] ?? null
        : null
      : drills[srsIndex] ?? null

  useEffect(() => {
    if (!activeDrill) {
      setDrillFen(STARTING_FEN)
      setDrillLastMove(null)
      setDrillBanner(null)
      return
    }
    setDrillFen(activeDrill.fen)
    setDrillLastMove(null)
    setDrillPvStep(0)
    setDrillSolved(false)
    setDrillFailedOnce(false)
    setShowHint(false)
    setDrillBanner({
      kind: 'neutral',
      text: `Find the best move for ${activeDrill.player_color || turnFromFen(activeDrill.fen)}. You played ${activeDrill.played_san || '?'} in the game.`,
    })
    drillStartRef.current = Date.now()
  }, [activeDrill?.id, subTab])

  const handleGenerate = async () => {
    setGenerating(true)
    try {
      const res = await generateDrills()
      setDrillBanner({
        kind: 'ok',
        text: `Scanned ${res.scanned_games} reviewed game(s). Added ${res.created} new drill(s) (${res.total_drills} total).`,
      })
      await loadDrills()
    } catch (err) {
      setDrillBanner({
        kind: 'bad',
        text: err instanceof Error ? err.message : 'Drill extraction failed.',
      })
    } finally {
      setGenerating(false)
    }
  }

  const recordDrillResult = async (solved: boolean) => {
    if (!activeDrill) return
    const elapsed = Date.now() - drillStartRef.current
    try {
      const res = await submitDrillAttempt(activeDrill.id, {
        solved,
        elapsed_ms: elapsed,
        mode: subTab === 'woodpecker' ? 'woodpecker' : 'srs',
        cycle_id: subTab === 'woodpecker' ? activeCycle?.id ?? null : null,
      })
      if (subTab === 'woodpecker' && res.cycle) {
        setActiveCycle(res.cycle)
        void loadCycles()
      } else {
        setDrills((prev) => prev.map((d) => (d.id === res.drill.id ? res.drill : d)))
      }
    } catch {
      // ignore network glitches on attempt recording
    }
  }

  const handleDrillMove = (from: string, to: string) => {
    if (!activeDrill || drillSolved) return
    const chess = new Chess(drillFen)
    const promotion = isValidPromotion(drillFen, from, to) ? 'q' : undefined
    let move
    try {
      move = chess.move({ from, to, promotion })
    } catch {
      return
    }
    if (!move) return
    const playedUci = `${from}${to}${promotion || ''}`
    const expectedUci = activeDrill.solution_pv[drillPvStep] || activeDrill.solution_uci

    if (playedUci === expectedUci || `${from}${to}` === expectedUci.slice(0, 4)) {
      let nextFen = chess.fen()
      let nextLast = splitUci(playedUci)
      let nextStep = drillPvStep + 1

      // auto-play opponent's reply in multi-ply PV lines when present
      if (nextStep < activeDrill.solution_pv.length && nextStep === 1) {
        const replyUci = activeDrill.solution_pv[nextStep]
        try {
          const rm = chess.move({
            from: replyUci.slice(0, 2),
            to: replyUci.slice(2, 4),
            promotion: replyUci.length > 4 ? replyUci[4] : undefined,
          })
          if (rm) {
            nextFen = chess.fen()
            nextLast = splitUci(replyUci)
            nextStep += 1
          }
        } catch {
          // stop sequence cleanly if reply is not applicable
        }
      }

      setDrillFen(nextFen)
      setDrillLastMove(nextLast)
      setDrillPvStep(nextStep)
      setShowHint(false)

      const finished = nextStep >= Math.min(activeDrill.solution_pv.length, 3) || nextStep === 1
      if (finished) {
        setDrillSolved(true)
        setDrillBanner({
          kind: 'ok',
          text: `Correct. Best move was ${activeDrill.best_san || expectedUci}.`,
        })
        void recordDrillResult(!drillFailedOnce)
      } else {
        setDrillBanner({
          kind: 'neutral',
          text: 'Good move. Find the follow-up.',
        })
      }
    } else {
      setDrillFailedOnce(true)
      setDrillBanner({
        kind: 'bad',
        text: `Not ${move.san}. Try again or click Hint.`,
      })
    }
  }

  const handleRevealSolution = () => {
    if (!activeDrill) return
    setDrillFailedOnce(true)
    setShowHint(true)
    setDrillSolved(true)
    setDrillBanner({
      kind: 'bad',
      text: `Solution: ${activeDrill.best_san || activeDrill.solution_uci} (pv gap +${activeDrill.pv_gap_win?.toFixed(0) ?? '?'} win%).`,
    })
    void recordDrillResult(false)
  }

  const handleOpenCycle = async (cycleId: number) => {
    try {
      const res = await getWoodpeckerCycle(cycleId)
      setActiveCycle(res.cycle)
      setCycleDrills(res.drills)
      setSubTab('woodpecker')
    } catch {
      // ignore
    }
  }

  const handleCreateCycle = async () => {
    try {
      const res = await createWoodpeckerCycle({ name: newSetName.trim() || 'Blunder Cycle', size: newSetSize })
      await loadCycles()
      await handleOpenCycle(res.cycle.id)
    } catch (err) {
      setDrillBanner({
        kind: 'bad',
        text: err instanceof Error ? err.message : 'Could not create Woodpecker cycle.',
      })
    }
  }

  const handleNextCycle = async (cycleId: number) => {
    try {
      const res = await startNextWoodpeckerCycle(cycleId)
      await loadCycles()
      await handleOpenCycle(res.cycle.id)
    } catch {
      // ignore
    }
  }

  const handleDeleteCycle = async (cycleId: number) => {
    try {
      await deleteWoodpeckerCycle(cycleId)
      if (activeCycle?.id === cycleId) {
        setActiveCycle(null)
        setCycleDrills([])
      }
      await loadCycles()
    } catch {
      // ignore
    }
  }

  // sparring helpers
  const triggerEngineReply = useCallback(
    async (fen: string) => {
      if (!engineAvailable) return
      setSparThinking(true)
      setSparStatus('Thinking...')
      try {
        const res = await requestSparringMove({
          fen,
          elo: sparElo,
          full_strength: sparFull,
          use_custom_engine: sparUseCustom,
        })
        if (res.uci && res.san) {
          setSparHistory((prev) => [...prev, { fen: res.fen_after, san: res.san!, uci: res.uci! }])
          setSparFen(res.fen_after)
        }
        setSparEval({ cp: res.eval_cp, mate: res.eval_mate })
        if (res.game_over) {
          setSparGameOver(true)
          setSparStatus(`Game over (${res.outcome || res.winner || 'finished'}).`)
        } else {
          setSparStatus(
            `${res.engine_name}${sparFull || sparUseCustom ? '' : ` (~${sparElo})`} played ${res.san}.`,
          )
        }
      } catch (err) {
        setSparStatus(err instanceof Error ? err.message : 'Sparring engine failed.')
      } finally {
        setSparThinking(false)
      }
    },
    [engineAvailable, sparElo, sparFull, sparUseCustom],
  )

  const handleSparMove = (from: string, to: string) => {
    if (sparThinking || sparGameOver) return
    if (turnFromFen(sparFen) !== sparColor) return
    const chess = new Chess(sparFen)
    const promotion = isValidPromotion(sparFen, from, to) ? 'q' : undefined
    let move
    try {
      move = chess.move({ from, to, promotion })
    } catch {
      return
    }
    if (!move) return
    const nextFen = chess.fen()
    setSparHistory((prev) => [...prev, { fen: nextFen, san: move.san, uci: `${from}${to}${promotion || ''}` }])
    setSparFen(nextFen)
    if (chess.isGameOver()) {
      setSparGameOver(true)
      setSparStatus(chess.isCheckmate() ? 'Checkmate.' : 'Draw / game over.')
      return
    }
    void triggerEngineReply(nextFen)
  }

  const handleResetSparring = (fen: string, color: 'white' | 'black', label: string) => {
    setSparStartFen(fen)
    setSparFen(fen)
    setSparColor(color)
    setSparHistory([])
    setSparGameOver(false)
    setSparEval({ cp: null, mate: null })
    setSparStatus(label)
    if (turnFromFen(fen) !== color) {
      void triggerEngineReply(fen)
    }
  }

  const handleUndoSparring = () => {
    if (sparHistory.length === 0 || sparThinking) return
    const drop = sparHistory.length >= 2 && turnFromFen(sparFen) === sparColor ? 2 : 1
    const nextHist = sparHistory.slice(0, sparHistory.length - drop)
    setSparHistory(nextHist)
    setSparFen(nextHist.length ? nextHist[nextHist.length - 1].fen : sparStartFen)
    setSparGameOver(false)
    setSparStatus('Undid last turn.')
  }

  const drillArrows = useMemo<DrawShape[]>(() => {
    if (!showHint || !activeDrill) return []
    const uci = activeDrill.solution_pv[drillPvStep] || activeDrill.solution_uci
    const pair = splitUci(uci)
    return pair ? [{ orig: pair[0], dest: pair[1], brush: 'green' }] : []
  }, [showHint, activeDrill, drillPvStep])

  const sparLastMove = sparHistory.length ? splitUci(sparHistory[sparHistory.length - 1].uci) : null

  return (
    <div className="drills-shell">
      <div className="subtab-bar">
        <button
          type="button"
          className={`panel-tab ${subTab === 'srs' ? 'active' : ''}`}
          onClick={() => setSubTab('srs')}
        >
          Blunder Drills (SRS)
        </button>
        <button
          type="button"
          className={`panel-tab ${subTab === 'woodpecker' ? 'active' : ''}`}
          onClick={() => setSubTab('woodpecker')}
        >
          Woodpecker Cycles
        </button>
        <button
          type="button"
          className={`panel-tab ${subTab === 'sparring' ? 'active' : ''}`}
          onClick={() => setSubTab('sparring')}
        >
          Conversion Sparring
        </button>
      </div>

      {subTab === 'sparring' ? (
        <div className="drills-grid">
          <ChessBoardPanel
            fen={sparFen}
            lastMove={sparLastMove}
            arrows={[]}
            orientation={sparColor}
            evalCp={sparEval.cp}
            evalMate={sparEval.mate}
            gradeBadge={null}
            whitePlayer={{
              name: sparColor === 'white' ? 'You' : sparUseCustom ? 'Custom UCI' : 'Stockfish',
              elo: sparColor === 'white' || sparFull || sparUseCustom ? null : sparElo,
              clock: null,
              accuracy: null,
              color: 'white',
            }}
            blackPlayer={{
              name: sparColor === 'black' ? 'You' : sparUseCustom ? 'Custom UCI' : 'Stockfish',
              elo: sparColor === 'black' || sparFull || sparUseCustom ? null : sparElo,
              clock: null,
              accuracy: null,
              color: 'black',
            }}
            isExploring={false}
            canPrev={sparHistory.length > 0}
            canNext={false}
            onUserMove={handleSparMove}
            onFirst={() => handleResetSparring(sparStartFen, sparColor, 'Reset to start position.')}
            onPrev={handleUndoSparring}
            onNext={() => {}}
            onLast={() => {}}
            onFlip={() => setSparColor((c) => (c === 'white' ? 'black' : 'white'))}
            onExitVariation={() => {}}
          />

          <aside className="analysis-panel">
            <div className="panel-body">
              <div className="summary-section">
                <h4>Opponent strength</h4>
                <div className="toggle-row">
                  <label htmlFor="spar-full">Full-strength Stockfish</label>
                  <input
                    id="spar-full"
                    type="checkbox"
                    checked={sparFull}
                    onChange={(e) => setSparFull(e.target.checked)}
                    disabled={sparUseCustom}
                  />
                </div>
                {!sparFull && !sparUseCustom && (
                  <div className="field">
                    <label htmlFor="spar-elo">Stockfish UCI_Elo: {sparElo}</label>
                    <input
                      id="spar-elo"
                      type="range"
                      min={1320}
                      max={2800}
                      step={10}
                      value={sparElo}
                      onChange={(e) => setSparElo(Number(e.target.value))}
                    />
                  </div>
                )}
                {settings.sparring_engine_cmd && (
                  <div className="toggle-row">
                    <label htmlFor="spar-custom">Use custom UCI engine (Maia/lc0)</label>
                    <input
                      id="spar-custom"
                      type="checkbox"
                      checked={sparUseCustom}
                      onChange={(e) => setSparUseCustom(e.target.checked)}
                    />
                  </div>
                )}
                <div className="drill-status">{sparStatus}</div>
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    disabled={sparHistory.length === 0 || sparThinking}
                    onClick={handleUndoSparring}
                  >
                    Undo
                  </button>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    onClick={() => handleResetSparring(sparStartFen, sparColor, 'Position reset.')}
                  >
                    Reset
                  </button>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    onClick={() => onOpenDeepDiveFen(sparFen)}
                  >
                    Open in Deep Dive
                  </button>
                </div>
                {turnFromFen(sparFen) !== sparColor && !sparGameOver && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={sparThinking || !engineAvailable}
                    onClick={() => void triggerEngineReply(sparFen)}
                  >
                    Engine move now
                  </button>
                )}
              </div>

              {blownWins.length > 0 && (
                <div className="summary-section">
                  <h4>Load from your blown wins</h4>
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                    {blownWins.slice(0, 5).map((bw) => (
                      <button
                        key={`${bw.game_id}-${bw.color}`}
                        type="button"
                        className="moment-item"
                        onClick={() =>
                          handleResetSparring(
                            bw.fen_at_peak,
                            bw.color,
                            `Conversion rematch vs ${bw.opponent} (peak ${formatEval(bw.peak_eval_cp, bw.peak_mate)})`,
                          )
                        }
                      >
                        <span>vs {bw.opponent} ({bw.color})</span>
                        <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
                          {formatEval(bw.peak_eval_cp, bw.peak_mate)}
                        </span>
                      </button>
                    ))}
                  </div>
                </div>
              )}

              <div className="summary-section">
                <h4>Custom FEN</h4>
                <div style={{ display: 'flex', gap: 6 }}>
                  <input
                    className="search-input"
                    value={customFenInput}
                    onChange={(e) => setCustomFenInput(e.target.value)}
                    placeholder="Paste FEN..."
                  />
                  <button
                    type="button"
                    className="btn btn-ghost"
                    onClick={() => {
                      try {
                        const c = new Chess(customFenInput.trim())
                        handleResetSparring(c.fen(), c.turn() === 'w' ? 'white' : 'black', 'Loaded custom FEN.')
                      } catch {
                        setSparStatus('Invalid FEN string.')
                      }
                    }}
                  >
                    Load
                  </button>
                </div>
              </div>

              <div className="summary-section" style={{ borderBottom: 'none' }}>
                <h4>Sparring moves</h4>
                <div className="mono" style={{ fontSize: 12, color: 'var(--text-secondary)', lineHeight: 1.7 }}>
                  {sparHistory.length === 0
                    ? 'Make a move on the board to begin.'
                    : sparHistory.map((m, i) => `${i + 1}. ${m.san}`).join('  ')}
                </div>
              </div>
            </div>
          </aside>
        </div>
      ) : (
        <div className="drills-grid">
          <ChessBoardPanel
            fen={drillFen}
            lastMove={drillLastMove}
            arrows={drillArrows}
            orientation={activeDrill?.player_color || turnFromFen(drillFen)}
            evalCp={null}
            evalMate={null}
            gradeBadge={null}
            whitePlayer={{
              name: activeDrill?.white_player || 'White',
              elo: null,
              clock: null,
              accuracy: null,
              color: 'white',
            }}
            blackPlayer={{
              name: activeDrill?.black_player || 'Black',
              elo: null,
              clock: null,
              accuracy: null,
              color: 'black',
            }}
            isExploring={false}
            canPrev={subTab === 'srs' && srsIndex > 0}
            canNext={subTab === 'srs' && srsIndex < drills.length - 1}
            onUserMove={handleDrillMove}
            onFirst={() => setSrsIndex(0)}
            onPrev={() => setSrsIndex((i) => Math.max(0, i - 1))}
            onNext={() => setSrsIndex((i) => Math.min(drills.length - 1, i + 1))}
            onLast={() => setSrsIndex(Math.max(0, drills.length - 1))}
            onFlip={() => {}}
            onExitVariation={() => {}}
          />

          <aside className="analysis-panel">
            <div className="panel-body">
              {subTab === 'srs' ? (
                <>
                  <div className="summary-section">
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                      <h4>Blunder puzzle queue</h4>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        style={{ height: 26, fontSize: 11.5 }}
                        disabled={generating}
                        onClick={() => void handleGenerate()}
                      >
                        {generating ? 'Scanning...' : 'Extract Drills'}
                      </button>
                    </div>
                    <div className="diag-filters">
                      <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12 }}>
                        <input
                          type="checkbox"
                          checked={dueOnly}
                          onChange={(e) => setDueOnly(e.target.checked)}
                        />
                        Due only
                      </label>
                      <select
                        className="select-compact"
                        value={tagFilter}
                        onChange={(e) => setTagFilter(e.target.value)}
                      >
                        <option value="">All motifs</option>
                        {tags.map((t) => (
                          <option key={t} value={t}>
                            {t.replace('_', ' ')}
                          </option>
                        ))}
                      </select>
                    </div>
                  </div>

                  {activeDrill ? (
                    <div className="summary-section" style={{ borderBottom: 'none' }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                        <span className="mono" style={{ fontSize: 11.5, color: 'var(--text-secondary)' }}>
                          Drill {srsIndex + 1} / {drills.length}
                        </span>
                        {activeDrill.classification && (
                          <span
                            className="grade-tag"
                            style={{
                              color: GRADE_META[activeDrill.classification].color,
                              background: GRADE_META[activeDrill.classification].bg,
                            }}
                          >
                            {GRADE_META[activeDrill.classification].glyph}{' '}
                            {activeDrill.headline || GRADE_META[activeDrill.classification].label}
                          </span>
                        )}
                      </div>

                      {drillBanner && (
                        <div className={`drill-status ${drillBanner.kind === 'ok' ? 'ok' : drillBanner.kind === 'bad' ? 'bad' : ''}`}>
                          {drillBanner.text}
                        </div>
                      )}

                      <div className="telemetry-strip">
                        <span>Reps: {activeDrill.reps} | Ease: {activeDrill.ease_factor.toFixed(2)}</span>
                        <span>PV gap: +{activeDrill.pv_gap_win?.toFixed(0) ?? '?'}%</span>
                      </div>

                      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                        <button type="button" className="btn btn-ghost" onClick={() => setShowHint(true)}>
                          Hint
                        </button>
                        <button
                          type="button"
                          className="btn btn-ghost"
                          disabled={drillSolved}
                          onClick={handleRevealSolution}
                        >
                          Show Solution
                        </button>
                        <button
                          type="button"
                          className="btn btn-primary"
                          disabled={srsIndex >= drills.length - 1}
                          onClick={() => setSrsIndex((i) => Math.min(drills.length - 1, i + 1))}
                        >
                          Next Drill
                        </button>
                      </div>

                      <div style={{ display: 'flex', gap: 6, marginTop: 4 }}>
                        <button
                          type="button"
                          className="btn btn-subtle"
                          onClick={() => onInspectMove(activeDrill.game_id, activeDrill.ply)}
                        >
                          Open Game
                        </button>
                        <button
                          type="button"
                          className="btn btn-subtle"
                          onClick={() => {
                            handleResetSparring(
                              activeDrill.fen,
                              activeDrill.player_color || turnFromFen(activeDrill.fen),
                              `Sparring drill from ${activeDrill.white_player} vs ${activeDrill.black_player}`,
                            )
                            setSubTab('sparring')
                          }}
                        >
                          Spar Position
                        </button>
                      </div>
                    </div>
                  ) : (
                    <div className="empty-state">
                      <h3>No drills in queue</h3>
                      <p>Review games (or click Extract Drills) to generate MultiPV-2 verified puzzles from your mistakes.</p>
                    </div>
                  )}
                </>
              ) : (
                <>
                  <div className="summary-section">
                    <h4>New Woodpecker set</h4>
                    <div className="field-grid">
                      <input
                        className="search-input"
                        value={newSetName}
                        onChange={(e) => setNewSetName(e.target.value)}
                        placeholder="Set name"
                      />
                      <select
                        className="select-compact"
                        value={newSetSize}
                        onChange={(e) => setNewSetSize(Number(e.target.value))}
                      >
                        <option value={5}>5 puzzles</option>
                        <option value={10}>10 puzzles</option>
                        <option value={20}>20 puzzles</option>
                        <option value={50}>50 puzzles</option>
                      </select>
                    </div>
                    <button
                      type="button"
                      className="btn btn-primary"
                      onClick={() => void handleCreateCycle()}
                    >
                      Create Woodpecker Set
                    </button>
                  </div>

                  {activeCycle && activeCycle.status === 'active' && activeDrill && (
                    <div className="summary-section">
                      <h4>
                        {activeCycle.name} - Cycle {activeCycle.cycle_number}
                      </h4>
                      <div className="telemetry-strip">
                        <span>
                          Puzzle {activeCycle.current_index + 1} / {activeCycle.drill_ids.length}
                        </span>
                        <span>
                          {activeCycle.solved_count} ok / {activeCycle.failed_count} miss
                        </span>
                      </div>
                      {drillBanner && (
                        <div className={`drill-status ${drillBanner.kind === 'ok' ? 'ok' : drillBanner.kind === 'bad' ? 'bad' : ''}`}>
                          {drillBanner.text}
                        </div>
                      )}
                      <div style={{ display: 'flex', gap: 6 }}>
                        <button type="button" className="btn btn-ghost" onClick={() => setShowHint(true)}>
                          Hint
                        </button>
                        <button type="button" className="btn btn-ghost" onClick={handleRevealSolution}>
                          Skip / Reveal
                        </button>
                      </div>
                    </div>
                  )}

                  <div className="summary-section" style={{ borderBottom: 'none' }}>
                    <h4>Cycles history</h4>
                    {cycles.length === 0 ? (
                      <p className="hint-text">Create a set to train repeat-cycle pattern speed.</p>
                    ) : (
                      cycles.map((c) => {
                        const acc =
                          c.solved_count + c.failed_count > 0
                            ? Math.round((c.solved_count / (c.solved_count + c.failed_count)) * 100)
                            : 0
                        return (
                          <div key={c.id} className="diag-row-item">
                            <div className="diag-row-meta">
                              <span style={{ fontSize: 12, fontWeight: 500 }}>
                                {c.name} (Cycle {c.cycle_number})
                              </span>
                              <span className="hint-text mono">
                                {c.status} | {c.solved_count}/{c.drill_ids.length} ({acc}%) | {formatMs(c.total_elapsed_ms)}
                              </span>
                            </div>
                            <div className="diag-row-actions">
                              {c.status === 'active' ? (
                                <button
                                  type="button"
                                  className="btn btn-ghost"
                                  style={{ height: 24, fontSize: 11 }}
                                  onClick={() => void handleOpenCycle(c.id)}
                                >
                                  Resume
                                </button>
                              ) : (
                                <button
                                  type="button"
                                  className="btn btn-primary"
                                  style={{ height: 24, fontSize: 11 }}
                                  onClick={() => void handleNextCycle(c.id)}
                                >
                                  Next Cycle
                                </button>
                              )}
                              <button
                                type="button"
                                className="btn-subtle"
                                style={{ fontSize: 11 }}
                                onClick={() => void handleDeleteCycle(c.id)}
                              >
                                x
                              </button>
                            </div>
                          </div>
                        )
                      })
                    )}
                  </div>
                </>
              )}
            </div>
          </aside>
        </div>
      )}
    </div>
  )
}
