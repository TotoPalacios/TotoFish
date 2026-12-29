import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Chess } from 'chess.js'
import type { DrawShape } from 'chessground/draw'
import type { Key } from 'chessground/types'
import {
  deleteGame,
  fetchDiagnostics,
  fetchHealth,
  fetchSettings,
  getGameDetail,
  listGames,
  narrateMove,
  streamDeepDive,
  streamDeepReview,
  streamReview,
} from './api'
import { ChessBoardPanel } from './components/ChessBoardPanel'
import { DiagnosticsView } from './components/DiagnosticsView'
import { DrillsView, type DrillsSubTab, type SparringSeed } from './components/DrillsView'
import { EngineSettingsModal } from './components/EngineSettingsModal'
import { ImportModal } from './components/ImportModal'
import { RepertoireView } from './components/RepertoireView'
import { ReviewPanel, type AnalysisTab } from './components/ReviewPanel'
import type {
  AppSettings,
  BlownWin,
  DeepDiveSnapshot,
  EngineStatus,
  GameDetailResponse,
  GameSummary,
  ImportResponse,
  MoveReview,
  ReviewProgress,
} from './types'
import {
  STARTING_FEN,
  formatShortDate,
  isValidPromotion,
  splitUci,
} from './utils/chess'
import { isSoundMuted, playMoveBySan, setSoundMuted } from './utils/sound'

interface ExplorationState {
  fens: string[]
  lastMoves: Array<[Key, Key] | null>
  index: number
}

type AppView = 'analyze' | 'repertoire' | 'diagnostics' | 'drills'
type BoardTheme = 'slate' | 'graphite' | 'emerald'

const BOARD_THEME_KEY = 'totofish_board_theme'

export function App() {
  const [view, setView] = useState<AppView>('analyze')
  const [drillsSubTab, setDrillsSubTab] = useState<DrillsSubTab>('srs')
  const [sparringSeed, setSparringSeed] = useState<SparringSeed | null>(null)
  const [blownWins, setBlownWins] = useState<BlownWin[]>([])
  const [muted, setMuted] = useState<boolean>(() => isSoundMuted())
  const [boardTheme, setBoardTheme] = useState<BoardTheme>(() => {
    try {
      const saved = window.localStorage.getItem(BOARD_THEME_KEY)
      if (saved === 'graphite' || saved === 'emerald') return saved
    } catch {
      // ignore storage failures
    }
    return 'slate'
  })

  const [engine, setEngine] = useState<EngineStatus | null>(null)
  const [settings, setSettings] = useState<AppSettings>({
    stockfish_path: null,
    threads: 2,
    review_workers: 4,
    review_mode: 'fast',
    hash_mb: 256,
    review_depth: 18,
    deep_depth: 26,
    deep_multipv: 3,
    syzygy_path: null,
    default_chesscom_user: 'palaci0s',
    default_lichess_user: '',
    llm_enabled: false,
    llm_provider: 'ollama',
    llm_base_url: 'http://127.0.0.1:11434',
    llm_model: 'llama3.2:3b',
    llm_api_key_set: false,
    llm_auto_key_moments: false,
    sparring_elo: 1600,
    sparring_engine_cmd: null,
  })

  const [sidebarOpen, setSidebarOpen] = useState(true)
  const [games, setGames] = useState<GameSummary[]>([])
  const [sourceFilter, setSourceFilter] = useState('all')
  const [searchQuery, setSearchQuery] = useState('')
  const [selectedGameId, setSelectedGameId] = useState<number | null>(null)
  const [detail, setDetail] = useState<GameDetailResponse | null>(null)

  const [currentPly, setCurrentPly] = useState(0)
  const [orientation, setOrientation] = useState<'white' | 'black'>('white')
  const [activeTab, setActiveTab] = useState<AnalysisTab>('review')
  const [exploration, setExploration] = useState<ExplorationState | null>(null)
  const [hoverArrowUci, setHoverArrowUci] = useState<string | null>(null)

  const [showImport, setShowImport] = useState(false)
  const [showSettings, setShowSettings] = useState(false)

  const [reviewMode, setReviewMode] = useState<AppSettings['review_mode']>('fast')
  const [reviewDepth, setReviewDepth] = useState(18)
  const [isReviewing, setIsReviewing] = useState(false)
  const [reviewProgress, setReviewProgress] = useState<ReviewProgress | null>(null)
  const [reviewError, setReviewError] = useState<string | null>(null)
  const [isDeepReviewing, setIsDeepReviewing] = useState(false)
  const [deepReviewProgress, setDeepReviewProgress] = useState<ReviewProgress | null>(null)
  const [narratingPly, setNarratingPly] = useState<number | null>(null)

  const [deepTargetDepth, setDeepTargetDepth] = useState(26)
  const [deepMultipv, setDeepMultipv] = useState(3)
  const [deepAutoFollow, setDeepAutoFollow] = useState(true)
  const [deepRunning, setDeepRunning] = useState(false)
  const [deepSnapshot, setDeepSnapshot] = useState<DeepDiveSnapshot | null>(null)
  const [deepError, setDeepError] = useState<string | null>(null)
  const deepAbortRef = useRef<AbortController | null>(null)
  const deepFenRef = useRef<string | null>(null)
  const reviewAbortRef = useRef<AbortController | null>(null)

  useEffect(() => {
    document.documentElement.dataset.boardTheme = boardTheme
    try {
      window.localStorage.setItem(BOARD_THEME_KEY, boardTheme)
    } catch {
      // ignore storage failures
    }
  }, [boardTheme])

  const toggleMute = () => {
    const next = !muted
    setMuted(next)
    setSoundMuted(next)
  }

  const refreshHealth = useCallback(async () => {
    try {
      const h = await fetchHealth()
      setEngine(h.engine)
    } catch {
      setEngine({ available: false, path: null, name: null, author: null, error: 'Backend unreachable.' })
    }
  }, [])

  const refreshGames = useCallback(async (src = sourceFilter, q = searchQuery) => {
    try {
      const list = await listGames(src, q)
      setGames(list)
      return list
    } catch {
      return []
    }
  }, [sourceFilter, searchQuery])

  const refreshBlownWins = useCallback(async () => {
    try {
      const d = await fetchDiagnostics({})
      setBlownWins(d.blown_wins)
    } catch {
      // ignore if empty
    }
  }, [])

  const loadGame = useCallback(async (id: number, targetPly = 0) => {
    reviewAbortRef.current?.abort()
    setIsReviewing(false)
    setIsDeepReviewing(false)
    setReviewError(null)
    setReviewProgress(null)
    setDeepReviewProgress(null)
    setExploration(null)
    setHoverArrowUci(null)
    try {
      const data = await getGameDetail(id)
      setSelectedGameId(id)
      setDetail(data)
      setCurrentPly(targetPly)
      if (data.game.black_player.toLowerCase() === 'palaci0s') setOrientation('black')
      else setOrientation('white')
    } catch {
      // keep previous state on transient error
    }
  }, [])

  useEffect(() => {
    void refreshHealth()
    void fetchSettings()
      .then((s) => {
        setSettings(s)
        setReviewMode(s.review_mode || 'fast')
        setReviewDepth(s.review_depth)
        setDeepTargetDepth(s.deep_depth)
        setDeepMultipv(s.deep_multipv)
      })
      .catch(() => {})
    void refreshGames('all', '').then((list) => {
      if (list.length > 0) void loadGame(list[0].id)
    })
    void refreshBlownWins()
    // run once on mount
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void refreshGames(sourceFilter, searchQuery)
    }, 150)
    return () => window.clearTimeout(timer)
  }, [sourceFilter, searchQuery, refreshGames])

  const stopDeepDive = useCallback(() => {
    deepAbortRef.current?.abort()
    deepAbortRef.current = null
    deepFenRef.current = null
    setDeepRunning(false)
  }, [])

  const moves = detail?.review ? detail.review.moves : detail?.moves ?? []
  const maxPly = moves.length

  const activeFen = useMemo(() => {
    if (exploration) return exploration.fens[exploration.index] ?? STARTING_FEN
    if (currentPly <= 0) return moves[0]?.fen_before ?? STARTING_FEN
    return moves[Math.min(currentPly - 1, moves.length - 1)]?.fen_after ?? STARTING_FEN
  }, [exploration, currentPly, moves])

  const activeLastMove = useMemo<[Key, Key] | null>(() => {
    if (exploration) return exploration.lastMoves[exploration.index] ?? null
    if (currentPly <= 0) return null
    const m = moves[currentPly - 1]
    return m ? splitUci(m.uci) : null
  }, [exploration, currentPly, moves])

  const activeMoveReview: MoveReview | null = useMemo(() => {
    if (!detail?.review || currentPly <= 0 || currentPly > detail.review.moves.length) return null
    return detail.review.moves[currentPly - 1]
  }, [detail, currentPly])

  // clear stale deep dive snapshot and abort in-flight search whenever FEN changes
  useEffect(() => {
    if (deepSnapshot && deepSnapshot.fen !== activeFen) {
      setDeepSnapshot(null)
    }
    if (deepFenRef.current && deepFenRef.current !== activeFen) {
      stopDeepDive()
    }
  }, [activeFen, deepSnapshot, stopDeepDive])

  const startDeepDive = useCallback(
    async (fen: string, force = false) => {
      stopDeepDive()
      setDeepError(null)
      setDeepRunning(true)
      const controller = new AbortController()
      deepAbortRef.current = controller
      deepFenRef.current = fen
      try {
        await streamDeepDive(
          fen,
          deepTargetDepth,
          deepMultipv,
          force,
          {
            onUpdate: (snap) => setDeepSnapshot(snap),
            onDone: (snap) => {
              setDeepSnapshot(snap)
              setDeepRunning(false)
            },
            onError: (msg) => {
              setDeepError(msg)
              setDeepRunning(false)
            },
          },
          controller.signal,
        )
      } catch (err) {
        if (!controller.signal.aborted) {
          setDeepError(err instanceof Error ? err.message : 'Deep dive failed.')
        }
      } finally {
        if (deepAbortRef.current === controller) {
          deepAbortRef.current = null
          deepFenRef.current = null
          setDeepRunning(false)
        }
      }
    },
    [deepTargetDepth, deepMultipv, stopDeepDive],
  )

  // automatically follow position changes when Auto-follow is enabled in Deep Dive
  useEffect(() => {
    if (view !== 'analyze' || activeTab !== 'deep' || !deepAutoFollow || !engine?.available) return
    const timer = window.setTimeout(() => {
      void startDeepDive(activeFen, false)
    }, 60)
    return () => window.clearTimeout(timer)
  }, [view, activeTab, deepAutoFollow, activeFen, engine?.available, startDeepDive])

  const handleToggleDeepDive = useCallback(
    (force = false) => {
      if (deepRunning && !force) stopDeepDive()
      else void startDeepDive(activeFen, force)
    },
    [deepRunning, stopDeepDive, startDeepDive, activeFen],
  )

  const handleStepFirst = useCallback(() => {
    if (exploration) setExploration({ ...exploration, index: 0 })
    else setCurrentPly(0)
  }, [exploration])

  const handleStepPrev = useCallback(() => {
    if (exploration) {
      if (exploration.index > 0) setExploration({ ...exploration, index: exploration.index - 1 })
      else setExploration(null)
    } else {
      setCurrentPly((p) => Math.max(0, p - 1))
    }
  }, [exploration])

  const handleStepNext = useCallback(() => {
    if (exploration) {
      setExploration({ ...exploration, index: Math.min(exploration.fens.length - 1, exploration.index + 1) })
    } else {
      setCurrentPly((p) => {
        const next = Math.min(maxPly, p + 1)
        if (next !== p) playMoveBySan(moves[next - 1]?.san)
        return next
      })
    }
  }, [exploration, maxPly, moves])

  const handleStepLast = useCallback(() => {
    if (exploration) setExploration({ ...exploration, index: exploration.fens.length - 1 })
    else setCurrentPly(maxPly)
  }, [exploration, maxPly])

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (view !== 'analyze') return
      const target = e.target as HTMLElement | null
      if (target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName)) return
      if (showImport || showSettings) return
      if (e.key === 'ArrowLeft') {
        e.preventDefault()
        handleStepPrev()
      } else if (e.key === 'ArrowRight') {
        e.preventDefault()
        handleStepNext()
      } else if (e.key === 'Home') {
        e.preventDefault()
        handleStepFirst()
      } else if (e.key === 'End') {
        e.preventDefault()
        handleStepLast()
      } else if (e.key.toLowerCase() === 'f') {
        setOrientation((o) => (o === 'white' ? 'black' : 'white'))
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [view, showImport, showSettings, handleStepPrev, handleStepNext, handleStepFirst, handleStepLast])

  const handleUserMove = useCallback(
    (from: string, to: string, promo?: string) => {
      const chess = new Chess(activeFen)
      const promotion = promo ?? (isValidPromotion(activeFen, from, to) ? 'q' : undefined)
      let move
      try {
        move = chess.move({ from, to, promotion })
      } catch {
        return
      }
      if (!move) return
      playMoveBySan(move.san)
      const nextFen = chess.fen()
      const pair: [Key, Key] = [from as Key, to as Key]
      if (exploration) {
        const fens = [...exploration.fens.slice(0, exploration.index + 1), nextFen]
        const lastMoves = [...exploration.lastMoves.slice(0, exploration.index + 1), pair]
        setExploration({ fens, lastMoves, index: fens.length - 1 })
      } else {
        const nextGameMove = moves[currentPly]
        if (nextGameMove && nextGameMove.uci.startsWith(`${from}${to}`)) {
          setCurrentPly(currentPly + 1)
          return
        }
        setExploration({
          fens: [activeFen, nextFen],
          lastMoves: [activeLastMove, pair],
          index: 1,
        })
      }
    },
    [activeFen, activeLastMove, exploration, moves, currentPly],
  )

  const handlePlayExplorerMove = useCallback(
    (uci: string) => {
      if (!uci || uci.length < 4) return
      handleUserMove(uci.slice(0, 2), uci.slice(2, 4), uci.length > 4 ? uci[4] : undefined)
    },
    [handleUserMove],
  )

  const handleExploreLine = useCallback((baseFen: string, pvUci: string[]) => {
    const chess = new Chess(baseFen)
    const fens = [baseFen]
    const lastMoves: Array<[Key, Key] | null> = [null]
    for (const uci of pvUci.slice(0, 8)) {
      const from = uci.slice(0, 2)
      const to = uci.slice(2, 4)
      const promotion = uci.length > 4 ? uci[4] : undefined
      try {
        const m = chess.move({ from, to, promotion })
        if (!m) break
        fens.push(chess.fen())
        lastMoves.push([from as Key, to as Key])
      } catch {
        break
      }
    }
    if (fens.length > 1) {
      playMoveBySan(null)
      setExploration({ fens, lastMoves, index: 1 })
    }
  }, [])

  const handleRunReview = async () => {
    if (!selectedGameId) return
    reviewAbortRef.current?.abort()
    const controller = new AbortController()
    reviewAbortRef.current = controller
    setIsReviewing(true)
    setReviewError(null)
    setReviewProgress({ done: 0, total: Math.max(1, maxPly + 1), percent: 0 })
    try {
      await streamReview(
        selectedGameId,
        { mode: reviewMode, depth: reviewMode === 'exact' ? reviewDepth : undefined },
        {
          onProgress: (p) => setReviewProgress(p),
          onDone: (rev) => {
            setDetail((prev) => (prev ? { ...prev, review: rev } : prev))
            setIsReviewing(false)
            setReviewProgress(null)
            void refreshGames(sourceFilter, searchQuery)
            void refreshBlownWins()
          },
          onError: (msg) => {
            setReviewError(msg)
            setIsReviewing(false)
          },
        },
        controller.signal,
      )
    } catch (err) {
      if (!controller.signal.aborted) {
        setReviewError(err instanceof Error ? err.message : 'Review failed.')
      }
      setIsReviewing(false)
    }
  }

  const handleRunDeepReview = async () => {
    if (!selectedGameId) return
    reviewAbortRef.current?.abort()
    const controller = new AbortController()
    reviewAbortRef.current = controller
    setIsDeepReviewing(true)
    setReviewError(null)
    setDeepReviewProgress({ done: 0, total: 10, percent: 0 })
    try {
      await streamDeepReview(
        selectedGameId,
        deepTargetDepth || 26,
        deepMultipv,
        {
          onProgress: (p) => setDeepReviewProgress(p),
          onDone: (rev) => {
            setDetail((prev) => (prev ? { ...prev, review: rev } : prev))
            setIsDeepReviewing(false)
            setDeepReviewProgress(null)
            void refreshGames(sourceFilter, searchQuery)
          },
          onError: (msg) => {
            setReviewError(msg)
            setIsDeepReviewing(false)
          },
        },
        controller.signal,
      )
    } catch (err) {
      if (!controller.signal.aborted) {
        setReviewError(err instanceof Error ? err.message : 'Deep review failed.')
      }
      setIsDeepReviewing(false)
    }
  }

  const handleNarrateMove = async (ply: number) => {
    if (!selectedGameId) return
    setNarratingPly(ply)
    setReviewError(null)
    try {
      const res = await narrateMove(selectedGameId, ply)
      setDetail((prev) => {
        if (!prev?.review) return prev
        return {
          ...prev,
          review: {
            ...prev.review,
            moves: prev.review.moves.map((m) =>
              m.ply === ply ? { ...m, headline: res.headline, explanation: res.explanation } : m,
            ),
          },
        }
      })
    } catch (err) {
      setReviewError(err instanceof Error ? err.message : 'Coach rephrase failed.')
    } finally {
      setNarratingPly(null)
    }
  }

  const handleDeleteGame = async (id: number) => {
    try {
      await deleteGame(id)
      const list = await refreshGames(sourceFilter, searchQuery)
      if (selectedGameId === id) {
        if (list.length > 0) void loadGame(list[0].id)
        else {
          setSelectedGameId(null)
          setDetail(null)
          setCurrentPly(0)
        }
      }
    } catch {
      // ignore delete errors cleanly
    }
  }

  const handleImported = (res: ImportResponse) => {
    void refreshGames(sourceFilter, searchQuery)
    if (res.games.length > 0) {
      setView('analyze')
      void loadGame(res.games[0].id)
      setActiveTab('review')
    }
  }

  const handleInspectMove = useCallback(
    (gameId: number, ply: number) => {
      setView('analyze')
      setActiveTab('review')
      void loadGame(gameId, ply)
    },
    [loadGame],
  )

  const handleSparPosition = useCallback((fen: string, label: string, color: 'white' | 'black') => {
    setSparringSeed({ fen, label, color })
    setDrillsSubTab('sparring')
    setView('drills')
  }, [])

  const handleOpenDeepDiveFen = useCallback(
    (fen: string) => {
      setView('analyze')
      setActiveTab('deep')
      setExploration({ fens: [fen], lastMoves: [null], index: 0 })
      void startDeepDive(fen, false)
    },
    [startDeepDive],
  )

  const handleOpenFen = useCallback(
    (fen: string, target: 'deep' | 'spar') => {
      if (target === 'spar') {
        const side = fen.split(' ')[1] === 'b' ? 'black' : 'white'
        handleSparPosition(fen, 'Custom FEN position', side)
      } else {
        handleOpenDeepDiveFen(fen)
      }
    },
    [handleSparPosition, handleOpenDeepDiveFen],
  )

  const activeEval = useMemo(() => {
    if (deepSnapshot && deepSnapshot.fen === activeFen && deepSnapshot.lines[0]) {
      return { cp: deepSnapshot.lines[0].cp, mate: deepSnapshot.lines[0].mate }
    }
    if (exploration || !detail?.review) return { cp: null, mate: null }
    if (currentPly === 0 && detail.review.moves[0]) {
      return { cp: detail.review.moves[0].eval_before_cp, mate: detail.review.moves[0].mate_before }
    }
    if (activeMoveReview) {
      return { cp: activeMoveReview.eval_after_cp, mate: activeMoveReview.mate_after }
    }
    return { cp: null, mate: null }
  }, [deepSnapshot, activeFen, exploration, detail, currentPly, activeMoveReview])

  const arrows = useMemo<DrawShape[]>(() => {
    if (hoverArrowUci) {
      const pair = splitUci(hoverArrowUci)
      if (pair) return [{ orig: pair[0], dest: pair[1], brush: 'blue' }]
    }
    if (deepSnapshot && deepSnapshot.fen === activeFen && deepSnapshot.lines[0]?.pv[0]) {
      const pair = splitUci(deepSnapshot.lines[0].pv[0])
      if (pair) return [{ orig: pair[0], dest: pair[1], brush: 'green' }]
    }
    if (
      !exploration &&
      activeMoveReview &&
      activeMoveReview.best_uci &&
      activeMoveReview.best_uci !== activeMoveReview.uci &&
      ['inaccuracy', 'mistake', 'missed_win', 'blunder'].includes(activeMoveReview.classification)
    ) {
      const pair = splitUci(activeMoveReview.best_uci)
      if (pair) return [{ orig: pair[0], dest: pair[1], brush: 'green' }]
    }
    return []
  }, [hoverArrowUci, deepSnapshot, activeFen, exploration, activeMoveReview])

  const clocks = useMemo(() => {
    let white: number | null = null
    let black: number | null = null
    for (let i = 0; i < Math.min(currentPly, moves.length); i++) {
      const m = moves[i]
      if (m.clock_seconds !== null && m.clock_seconds !== undefined) {
        if (m.color === 'white') white = m.clock_seconds
        else black = m.clock_seconds
      }
    }
    return { white, black }
  }, [currentPly, moves])

  const gradeBadge = useMemo(() => {
    if (!activeMoveReview || exploration) return null
    if (activeMoveReview.classification === 'good' || activeMoveReview.classification === 'excellent') {
      return null
    }
    return {
      square: activeMoveReview.uci.slice(2, 4),
      classification: activeMoveReview.classification,
    }
  }, [activeMoveReview, exploration])

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="topbar-left">
          {view === 'analyze' && (
            <button
              type="button"
              className="btn btn-subtle btn-icon"
              onClick={() => setSidebarOpen((o) => !o)}
              title="Toggle games sidebar"
              aria-label="Toggle games sidebar"
            >
              &#9776;
            </button>
          )}
          <div className="brand">
            <span className="brand-mark">TF</span>
            <h1 className="brand-title">TotoFish</h1>
          </div>
          <nav className="view-nav" aria-label="Primary views">
            <button
              type="button"
              className={`view-nav-btn ${view === 'analyze' ? 'active' : ''}`}
              onClick={() => setView('analyze')}
            >
              Analyze
            </button>
            <button
              type="button"
              className={`view-nav-btn ${view === 'repertoire' ? 'active' : ''}`}
              onClick={() => setView('repertoire')}
            >
              Repertoire
            </button>
            <button
              type="button"
              className={`view-nav-btn ${view === 'diagnostics' ? 'active' : ''}`}
              onClick={() => {
                void refreshBlownWins()
                setView('diagnostics')
              }}
            >
              Diagnostics
            </button>
            <button
              type="button"
              className={`view-nav-btn ${view === 'drills' ? 'active' : ''}`}
              onClick={() => {
                void refreshBlownWins()
                setView('drills')
              }}
            >
              Drills &amp; Sparring
            </button>
          </nav>
        </div>

        <div className="topbar-right">
          <button
            type="button"
            className="btn btn-subtle"
            style={{ fontSize: 11.5 }}
            onClick={toggleMute}
            title={muted ? 'Unmute sounds' : 'Mute sounds'}
          >
            {muted ? 'Muted' : 'Sound'}
          </button>
          <button type="button" className="engine-pill" onClick={() => setShowSettings(true)}>
            <span
              className={`status-dot ${engine === null ? '' : engine.available ? 'online' : 'offline'}`}
            />
            <span>
              {engine === null
                ? 'Checking engine...'
                : engine.available
                  ? engine.name
                  : 'Engine missing'}
            </span>
          </button>
          <button type="button" className="btn btn-primary" onClick={() => setShowImport(true)}>
            + Import
          </button>
          <button type="button" className="btn btn-ghost" onClick={() => setShowSettings(true)}>
            Settings
          </button>
        </div>
      </header>

      {view === 'repertoire' ? (
        <RepertoireView />
      ) : view === 'diagnostics' ? (
        <DiagnosticsView
          engineAvailable={Boolean(engine?.available)}
          defaultDepth={settings.review_depth}
          defaultMode={settings.review_mode || 'fast'}
          defaultPlayer={settings.default_chesscom_user || ''}
          onInspectMove={handleInspectMove}
          onSparPosition={handleSparPosition}
          onOpenDrills={() => {
            setDrillsSubTab('srs')
            setView('drills')
          }}
          onOpenRepertoire={() => setView('repertoire')}
        />
      ) : view === 'drills' ? (
        <DrillsView
          settings={settings}
          engineAvailable={Boolean(engine?.available)}
          initialSubTab={drillsSubTab}
          sparringSeed={sparringSeed}
          blownWins={blownWins}
          onInspectMove={handleInspectMove}
          onOpenDeepDiveFen={handleOpenDeepDiveFen}
        />
      ) : (
        <main className={`workspace ${sidebarOpen ? '' : 'sidebar-collapsed'}`}>
          <aside className="sidebar" aria-label="Game library">
            <div className="sidebar-controls">
              <input
                className="search-input"
                placeholder="Search player or opening..."
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
              />
              <div className="filter-row">
                {['all', 'chesscom', 'lichess', 'pgn'].map((src) => (
                  <button
                    key={src}
                    type="button"
                    className={`filter-chip ${sourceFilter === src ? 'active' : ''}`}
                    onClick={() => setSourceFilter(src)}
                  >
                    {src === 'chesscom' ? 'C.com' : src.charAt(0).toUpperCase() + src.slice(1)}
                  </button>
                ))}
              </div>
            </div>

            <div className="game-list">
              {games.length === 0 ? (
                <div className="empty-state">
                  <h3>Library is empty</h3>
                  <p>Sync your Chess.com or Lichess games, or drop in a PGN file.</p>
                  <button type="button" className="btn btn-ghost" onClick={() => setShowImport(true)}>
                    Import games
                  </button>
                </div>
              ) : (
                games.map((g) => {
                  const active = g.id === selectedGameId
                  return (
                    <div
                      key={g.id}
                      className={`game-item ${active ? 'active' : ''}`}
                      role="button"
                      tabIndex={0}
                      onClick={() => void loadGame(g.id)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' || e.key === ' ') void loadGame(g.id)
                      }}
                    >
                      <div className="game-item-top">
                        <span className="game-players">
                          {g.white_player} vs {g.black_player}
                        </span>
                        <span className="game-result">{g.result}</span>
                      </div>
                      <div className="game-item-meta">
                        <span className="game-opening">
                          {g.opening_name || formatShortDate(g.played_at) || g.source}
                        </span>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
                          {g.white_accuracy !== null && g.white_accuracy !== undefined ? (
                            <span className="game-acc-badge">
                              {g.white_accuracy.toFixed(0)}/{g.black_accuracy?.toFixed(0)}
                            </span>
                          ) : (
                            <span className="game-acc-badge unreviewed">New</span>
                          )}
                          <button
                            type="button"
                            className="btn-subtle"
                            style={{ padding: '0 4px', fontSize: 11, borderRadius: 4 }}
                            title="Delete game"
                            onClick={(e) => {
                              e.stopPropagation()
                              void handleDeleteGame(g.id)
                            }}
                          >
                            x
                          </button>
                        </div>
                      </div>
                    </div>
                  )
                })
              )}
            </div>
          </aside>

          <ChessBoardPanel
            fen={activeFen}
            lastMove={activeLastMove}
            arrows={arrows}
            orientation={orientation}
            evalCp={activeEval.cp}
            evalMate={activeEval.mate}
            gradeBadge={gradeBadge}
            whitePlayer={{
              name: detail?.game.white_player ?? 'White',
              elo: detail?.game.white_elo ?? null,
              clock: clocks.white,
              accuracy: detail?.review ? detail.review.white_accuracy : null,
              color: 'white',
            }}
            blackPlayer={{
              name: detail?.game.black_player ?? 'Black',
              elo: detail?.game.black_elo ?? null,
              clock: clocks.black,
              accuracy: detail?.review ? detail.review.black_accuracy : null,
              color: 'black',
            }}
            isExploring={exploration !== null}
            canPrev={exploration ? exploration.index >= 0 : currentPly > 0}
            canNext={exploration ? exploration.index < exploration.fens.length - 1 : currentPly < maxPly}
            onUserMove={handleUserMove}
            onFirst={handleStepFirst}
            onPrev={handleStepPrev}
            onNext={handleStepNext}
            onLast={handleStepLast}
            onFlip={() => setOrientation((o) => (o === 'white' ? 'black' : 'white'))}
            onExitVariation={() => setExploration(null)}
          />

          <ReviewPanel
            activeTab={activeTab}
            onTabChange={setActiveTab}
            gameId={selectedGameId}
            hasGame={detail !== null}
            baseMoves={detail?.moves ?? []}
            review={detail?.review ?? null}
            currentPly={currentPly}
            activeFen={activeFen}
            engineAvailable={Boolean(engine?.available)}
            reviewMode={reviewMode}
            onReviewModeChange={setReviewMode}
            reviewDepth={reviewDepth}
            onReviewDepthChange={setReviewDepth}
            isReviewing={isReviewing}
            reviewProgress={reviewProgress}
            reviewError={reviewError}
            onRunReview={() => void handleRunReview()}
            isDeepReviewing={isDeepReviewing}
            deepReviewProgress={deepReviewProgress}
            onRunDeepReview={() => void handleRunDeepReview()}
            onSelectPly={(ply) => {
              setExploration(null)
              setCurrentPly(ply)
              if (ply > 0) playMoveBySan(moves[ply - 1]?.san)
            }}
            onExploreLine={handleExploreLine}
            onOpenGameMove={handleInspectMove}
            onPlayExplorerMove={handlePlayExplorerMove}
            deepTargetDepth={deepTargetDepth}
            deepMultipv={deepMultipv}
            deepRunning={deepRunning}
            deepAutoFollow={deepAutoFollow}
            deepSnapshot={deepSnapshot}
            deepError={deepError}
            onDeepTargetDepthChange={setDeepTargetDepth}
            onDeepMultipvChange={setDeepMultipv}
            onDeepAutoFollowChange={setDeepAutoFollow}
            onToggleDeepDive={handleToggleDeepDive}
            onHoverPvArrow={setHoverArrowUci}
            llmEnabled={settings.llm_enabled}
            narratingPly={narratingPly}
            onNarrateMove={(ply) => void handleNarrateMove(ply)}
            onSparHere={handleSparPosition}
          />
        </main>
      )}

      {showImport && (
        <ImportModal
          defaultChessComUser={settings.default_chesscom_user}
          defaultLichessUser={settings.default_lichess_user}
          onClose={() => setShowImport(false)}
          onImported={handleImported}
          onOpenFen={handleOpenFen}
        />
      )}

      {showSettings && (
        <EngineSettingsModal
          settings={settings}
          engine={engine}
          boardTheme={boardTheme}
          onBoardThemeChange={setBoardTheme}
          onClose={() => setShowSettings(false)}
          onSaved={(saved, newEngine) => {
            setSettings(saved)
            setReviewMode(saved.review_mode || 'fast')
            setReviewDepth(saved.review_depth)
            setDeepTargetDepth(saved.deep_depth)
            setDeepMultipv(saved.deep_multipv)
            if (newEngine) setEngine(newEngine)
            else void refreshHealth()
          }}
        />
      )}
    </div>
  )
}

export default App
