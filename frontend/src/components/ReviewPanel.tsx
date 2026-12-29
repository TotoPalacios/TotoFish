import { useEffect, useMemo, useRef, useState } from 'react'
import { annotatedPgnUrl, fetchTablebase } from '../api'
import { ExplorerPanel } from './ExplorerPanel'
import type {
  BaseMove,
  DeepDiveSnapshot,
  EngineLine,
  GameReview,
  MoveReview,
  ReviewMode,
  ReviewProgress,
  TablebaseResponse,
} from '../types'
import {
  GRADE_META,
  GRADE_ORDER,
  formatClock,
  formatEval,
  formatNodes,
  pvToSan,
} from '../utils/chess'
import { EvalChart } from './EvalChart'

export type AnalysisTab = 'review' | 'summary' | 'explorer' | 'deep'

const SPEED_MODES: Array<{ id: ReviewMode; label: string; hint: string }> = [
  { id: 'ultra', label: 'Ultra', hint: 'd16, 25k nodes (~1s)' },
  { id: 'fast', label: 'Fast', hint: 'd18, 50k nodes (recommended)' },
  { id: 'strong', label: 'Strong', hint: 'd22, 180k nodes' },
  { id: 'exact', label: 'Exact', hint: 'Uncapped exact depth' },
]

interface ReviewPanelProps {
  activeTab: AnalysisTab
  onTabChange: (tab: AnalysisTab) => void
  gameId: number | null
  hasGame: boolean
  baseMoves: BaseMove[]
  review: GameReview | null
  currentPly: number
  activeFen: string
  engineAvailable: boolean
  reviewMode: ReviewMode
  onReviewModeChange: (mode: ReviewMode) => void
  reviewDepth: number
  onReviewDepthChange: (depth: number) => void
  isReviewing: boolean
  reviewProgress: ReviewProgress | null
  reviewError: string | null
  onRunReview: () => void
  isDeepReviewing: boolean
  deepReviewProgress: ReviewProgress | null
  onRunDeepReview: () => void
  onSelectPly: (ply: number) => void
  onExploreLine: (baseFen: string, pvUci: string[]) => void
  onOpenGameMove: (gameId: number, ply: number) => void
  onPlayExplorerMove: (uci: string) => void
  // live deep dive controls
  deepTargetDepth: number
  deepMultipv: number
  deepRunning: boolean
  deepAutoFollow: boolean
  deepSnapshot: DeepDiveSnapshot | null
  deepError: string | null
  onDeepTargetDepthChange: (d: number) => void
  onDeepMultipvChange: (m: number) => void
  onDeepAutoFollowChange: (v: boolean) => void
  onToggleDeepDive: (force?: boolean) => void
  onHoverPvArrow: (uci: string | null) => void
  llmEnabled: boolean
  narratingPly: number | null
  onNarrateMove: (ply: number) => void
  onSparHere: (fen: string, label: string, color: 'white' | 'black') => void
}

function countFenPieces(fen: string): number {
  const board = fen.split(' ')[0] || ''
  let n = 0
  for (const ch of board) {
    if ((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z')) n += 1
  }
  return n
}

export function ReviewPanel({
  activeTab,
  onTabChange,
  gameId,
  hasGame,
  baseMoves,
  review,
  currentPly,
  activeFen,
  engineAvailable,
  reviewMode,
  onReviewModeChange,
  reviewDepth,
  onReviewDepthChange,
  isReviewing,
  reviewProgress,
  reviewError,
  onRunReview,
  isDeepReviewing,
  deepReviewProgress,
  onRunDeepReview,
  onSelectPly,
  onExploreLine,
  onOpenGameMove,
  onPlayExplorerMove,
  deepTargetDepth,
  deepMultipv,
  deepRunning,
  deepAutoFollow,
  deepSnapshot,
  deepError,
  onDeepTargetDepthChange,
  onDeepMultipvChange,
  onDeepAutoFollowChange,
  onToggleDeepDive,
  onHoverPvArrow,
  llmEnabled,
  narratingPly,
  onNarrateMove,
  onSparHere,
}: ReviewPanelProps) {
  const moveListRef = useRef<HTMLDivElement | null>(null)
  const [tablebase, setTablebase] = useState<TablebaseResponse | null>(null)
  const moves = review ? review.moves : baseMoves
  const activeMove =
    review && currentPly > 0 && currentPly <= review.moves.length
      ? (review.moves[currentPly - 1] as MoveReview)
      : null

  useEffect(() => {
    const activeEl = moveListRef.current?.querySelector('.move-cell.active')
    if (activeEl instanceof HTMLElement) {
      activeEl.scrollIntoView({ block: 'nearest' })
    }
  }, [currentPly, activeTab])

  // query 7-piece tablebase automatically in endgames when deep dive is open
  useEffect(() => {
    if (activeTab !== 'deep' || countFenPieces(activeFen) > 7) {
      setTablebase(null)
      return
    }
    let alive = true
    fetchTablebase(activeFen)
      .then((res) => {
        if (alive) setTablebase(res.eligible ? res : null)
      })
      .catch(() => {
        if (alive) setTablebase(null)
      })
    return () => {
      alive = false
    }
  }, [activeTab, activeFen])

  const pairs = useMemo(() => {
    const out: Array<{ num: number; white?: BaseMove | MoveReview; black?: BaseMove | MoveReview }> = []
    for (let i = 0; i < moves.length; i += 2) {
      out.push({
        num: Math.floor(i / 2) + 1,
        white: moves[i],
        black: moves[i + 1],
      })
    }
    return out
  }, [moves])

  const renderMoveCell = (m?: BaseMove | MoveReview) => {
    if (!m) return <div />
    const rev = review ? (m as MoveReview) : null
    const meta = rev ? GRADE_META[rev.classification] : null
    const active = currentPly === m.ply
    const showGlyph = rev && rev.classification !== 'good' && rev.classification !== 'excellent'
    return (
      <button
        type="button"
        className={`move-cell ${active ? 'active' : ''}`}
        onClick={() => onSelectPly(m.ply)}
        title={m.clock_seconds !== null ? `Clock ${formatClock(m.clock_seconds)}` : undefined}
      >
        <span className="move-cell-left">
          {showGlyph && meta && (
            <span className="move-glyph" style={{ color: meta.color }}>
              {meta.glyph}
            </span>
          )}
          <span>{m.san}</span>
        </span>
        {rev && (
          <span className="move-eval">{formatEval(rev.eval_after_cp, rev.mate_after)}</span>
        )}
      </button>
    )
  }

  const renderInsightCard = () => {
    if (!review) {
      return (
        <div className="cta-card">
          <h3>Native Stockfish review</h3>
          <p>
            Run a local review to grade every move, compute accuracy, and flag tactical turning points.
          </p>
          <div className="depth-row">
            {SPEED_MODES.map((m) => (
              <button
                key={m.id}
                type="button"
                className={`depth-chip ${reviewMode === m.id ? 'active' : ''}`}
                onClick={() => onReviewModeChange(m.id)}
                disabled={isReviewing}
                title={m.hint}
              >
                {m.id === 'exact' ? `Exact d${reviewDepth}` : m.label}
              </button>
            ))}
          </div>
          {reviewMode === 'exact' && (
            <div className="depth-row">
              {[16, 18, 20, 22].map((d) => (
                <button
                  key={d}
                  type="button"
                  className={`depth-chip ${reviewDepth === d ? 'active' : ''}`}
                  onClick={() => onReviewDepthChange(d)}
                  disabled={isReviewing}
                >
                  d{d}
                </button>
              ))}
            </div>
          )}
          {isReviewing && reviewProgress && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <div className="progress-track">
                <div className="progress-fill" style={{ width: `${reviewProgress.percent}%` }} />
              </div>
              <div className="telemetry-strip">
                <span>Analyzing positions...</span>
                <span>
                  {reviewProgress.done}/{reviewProgress.total} ({reviewProgress.percent.toFixed(0)}%)
                </span>
              </div>
            </div>
          )}
          {reviewError && <div className="alert-banner">{reviewError}</div>}
          <button
            type="button"
            className="btn btn-primary"
            onClick={onRunReview}
            disabled={isReviewing || !engineAvailable}
          >
            {isReviewing
              ? 'Reviewing...'
              : engineAvailable
                ? reviewMode === 'exact'
                  ? `Run Review (Exact d${reviewDepth})`
                  : `Run Review (${SPEED_MODES.find((m) => m.id === reviewMode)?.label ?? reviewMode})`
                : 'Install Stockfish in Settings'}
          </button>
        </div>
      )
    }

    if (!activeMove) {
      return (
        <div className="insight-card">
          <div className="insight-top">
            <span className="insight-headline">
              {review.opening_name || 'Starting position'}
            </span>
            <span className="insight-eval">
              {review.eco ? `${review.eco} - ` : ''}d{review.depth}
              {review.deep_reviewed ? ' + deep' : ''}
            </span>
          </div>
          <p className="insight-detail">
            Use arrow keys or click any move below to inspect Stockfish evaluations and explanations.
          </p>
        </div>
      )
    }

    const meta = GRADE_META[activeMove.classification]
    const bestLineSan =
      activeMove.best_pv.length > 0 ? pvToSan(activeMove.fen_before, activeMove.best_pv, 5) : []
    const canExploreBest =
      activeMove.best_uci &&
      activeMove.best_uci !== activeMove.uci &&
      activeMove.best_pv.length > 0

    return (
      <div className="insight-card">
        <div className="insight-top">
          <div className="insight-move">
            <span className="grade-tag" style={{ color: meta.color, background: meta.bg }}>
              <span>{meta.glyph}</span>
              <span>{meta.label}</span>
            </span>
            <span className="insight-headline">
              {activeMove.move_number}
              {activeMove.color === 'white' ? '.' : '...'} {activeMove.san}
            </span>
          </div>
          <span className="insight-eval">
            {formatEval(activeMove.eval_before_cp, activeMove.mate_before)} -&gt;{' '}
            {formatEval(activeMove.eval_after_cp, activeMove.mate_after)}
          </span>
        </div>

        <p className="insight-detail">
          <strong style={{ color: 'var(--text-primary)', fontWeight: 500 }}>
            {activeMove.headline}.
          </strong>{' '}
          {activeMove.explanation}
        </p>

        <div className="insight-actions" style={{ flexWrap: 'wrap' }}>
          {canExploreBest && (
            <button
              type="button"
              className="btn btn-ghost"
              style={{ height: 26, fontSize: 11.5 }}
              onClick={() => onExploreLine(activeMove.fen_before, activeMove.best_pv)}
              onMouseEnter={() => onHoverPvArrow(activeMove.best_uci)}
              onMouseLeave={() => onHoverPvArrow(null)}
            >
              Try {activeMove.best_san || bestLineSan[0]}
            </button>
          )}
          <button
            type="button"
            className="btn btn-subtle"
            style={{ height: 26, fontSize: 11.5 }}
            onClick={() => {
              onTabChange('deep')
              if (!deepRunning) onToggleDeepDive(false)
            }}
          >
            Deep dive
          </button>
          <button
            type="button"
            className="btn btn-subtle"
            style={{ height: 26, fontSize: 11.5 }}
            onClick={() =>
              onSparHere(
                activeMove.fen_before,
                `Move ${activeMove.move_number}${activeMove.color === 'white' ? '.' : '...'} ${activeMove.san}`,
                activeMove.color,
              )
            }
          >
            Spar here
          </button>
          {llmEnabled && (
            <button
              type="button"
              className="btn btn-subtle"
              style={{ height: 26, fontSize: 11.5 }}
              disabled={narratingPly === activeMove.ply}
              onClick={() => onNarrateMove(activeMove.ply)}
            >
              {narratingPly === activeMove.ply ? 'Rephrasing...' : 'Coach rephrase'}
            </button>
          )}
          {activeMove.analyzed_depth > 0 && (
            <span className="mono" style={{ fontSize: 10.5, color: 'var(--text-muted)', marginLeft: 'auto' }}>
              d{activeMove.analyzed_depth}
            </span>
          )}
        </div>

        {activeMove.tactical_tags.length > 0 && (
          <div className="tag-list">
            {activeMove.tactical_tags.map((t) => (
              <span key={t} className="motif-tag">
                {t.replace('_', ' ')}
              </span>
            ))}
          </div>
        )}
      </div>
    )
  }

  const renderSummaryTab = () => {
    if (!review) {
      return (
        <div className="empty-state">
          <h3>No review yet</h3>
          <p>Run a game review to see accuracy, ACPL, opening depth, and turning points.</p>
        </div>
      )
    }
    const estElo = review.summary.estimated_elo
    const pa = review.summary.phase_accuracy

    return (
      <>
        <div className="summary-section">
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
            <h4>Accuracy &amp; performance</h4>
            {gameId && (
              <a
                className="btn btn-ghost"
                style={{ height: 24, fontSize: 11, textDecoration: 'none', padding: '0 8px' }}
                href={annotatedPgnUrl(gameId)}
              >
                Export PGN
              </a>
            )}
          </div>
          <div className="accuracy-grid">
            <div className="accuracy-tile">
              <span className="side">White</span>
              <span className="value">{review.white_accuracy.toFixed(1)}%</span>
              <span className="sub">
                {review.white_acpl.toFixed(1)} ACPL
                {estElo?.white ? ` | ~${estElo.white}` : ''}
              </span>
            </div>
            <div className="accuracy-tile">
              <span className="side">Black</span>
              <span className="value">{review.black_accuracy.toFixed(1)}%</span>
              <span className="sub">
                {review.black_acpl.toFixed(1)} ACPL
                {estElo?.black ? ` | ~${estElo.black}` : ''}
              </span>
            </div>
          </div>

          {pa && (
            <div className="phase-grid">
              {(['opening', 'middlegame', 'endgame'] as const).map((phase) => (
                <div key={phase} className="phase-tile">
                  <span>{phase}</span>
                  <strong>
                    {pa.white?.[phase] !== null && pa.white?.[phase] !== undefined
                      ? `${pa.white[phase]!.toFixed(0)}`
                      : '-'}
                    {' / '}
                    {pa.black?.[phase] !== null && pa.black?.[phase] !== undefined
                      ? `${pa.black[phase]!.toFixed(0)}`
                      : '-'}
                  </strong>
                </div>
              ))}
            </div>
          )}

          <div className="telemetry-strip" style={{ gap: 10 }}>
            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              {review.opening_name || 'Unknown opening'}
            </span>
            <span style={{ whiteSpace: 'nowrap', flexShrink: 0 }}>
              {review.eco || '-'} | book ply {review.book_ply}
            </span>
          </div>
          {review.summary.timing && (
            <div className="telemetry-strip" style={{ gap: 8, marginTop: 4 }}>
              <span className="mono">
                {(review.summary.timing.elapsed_ms / 1000).toFixed(2)}s | {review.summary.timing.mode} | avg d{review.summary.timing.avg_depth.toFixed(1)}
              </span>
              <span className="mono" style={{ whiteSpace: 'nowrap', flexShrink: 0 }}>
                {review.summary.timing.workers}w | {review.summary.timing.cache_hits} cached
              </span>
            </div>
          )}
        </div>

        <div className="summary-section">
          <h4>Move grades</h4>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
            {GRADE_ORDER.map((grade) => {
              const wc = review.summary.white?.[grade] ?? 0
              const bc = review.summary.black?.[grade] ?? 0
              if (wc === 0 && bc === 0) return null
              const meta = GRADE_META[grade]
              return (
                <div key={grade} className="breakdown-row">
                  <span className="cnt">{wc}</span>
                  <span className="lbl" style={{ color: meta.color }}>
                    {meta.glyph} {meta.label}
                  </span>
                  <span className="cnt">{bc}</span>
                </div>
              )
            })}
          </div>
        </div>

        <div className="summary-section">
          <h4>Deep verification</h4>
          <p className="hint-text">
            {review.deep_reviewed
              ? 'Key turning points have been re-checked with deeper MultiPV search.'
              : 'Re-analyze up to 10 key blunders, missed wins, and critical moves at higher depth.'}
          </p>
          <div className="depth-row">
            {SPEED_MODES.map((m) => (
              <button
                key={m.id}
                type="button"
                className={`depth-chip ${reviewMode === m.id ? 'active' : ''}`}
                onClick={() => onReviewModeChange(m.id)}
                disabled={isReviewing || isDeepReviewing}
                title={m.hint}
              >
                {m.id === 'exact' ? `Exact d${reviewDepth}` : m.label}
              </button>
            ))}
          </div>
          {isDeepReviewing && deepReviewProgress && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <div className="progress-track">
                <div className="progress-fill" style={{ width: `${deepReviewProgress.percent}%` }} />
              </div>
              <div className="telemetry-strip">
                <span>
                  {deepReviewProgress.san ? `Checking ${deepReviewProgress.san}...` : 'Running deep check...'}
                </span>
                <span>
                  {deepReviewProgress.done}/{deepReviewProgress.total}
                </span>
              </div>
            </div>
          )}
          {reviewError && <div className="alert-banner">{reviewError}</div>}
          <div style={{ display: 'flex', gap: 8 }}>
            <button
              type="button"
              className="btn btn-primary"
              style={{ flex: 1 }}
              disabled={isDeepReviewing || !engineAvailable}
              onClick={onRunDeepReview}
            >
              {isDeepReviewing
                ? 'Deep reviewing...'
                : review.deep_reviewed
                  ? 'Re-run Deep Review'
                  : 'Deep Review Key Moments'}
            </button>
            <button
              type="button"
              className="btn btn-ghost"
              disabled={isReviewing || isDeepReviewing || !engineAvailable}
              onClick={onRunReview}
            >
              {isReviewing ? 'Reviewing...' : 'Re-review'}
            </button>
          </div>
        </div>

        {review.summary.key_moments?.length > 0 && (
          <div className="summary-section" style={{ borderBottom: 'none' }}>
            <h4>Key moments</h4>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
              {review.summary.key_moments.map((km) => {
                const meta = GRADE_META[km.classification]
                return (
                  <button
                    key={km.ply}
                    type="button"
                    className="moment-item"
                    onClick={() => {
                      onSelectPly(km.ply)
                      onTabChange('review')
                    }}
                  >
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                      <span className="grade-tag" style={{ color: meta.color, background: meta.bg }}>
                        {meta.glyph}
                      </span>
                      <span className="mono" style={{ fontSize: 12, fontWeight: 600 }}>
                        {km.move_number}
                        {km.color === 'white' ? '.' : '...'} {km.san}
                      </span>
                    </div>
                    <span className="hint-text" style={{ textAlign: 'right' }}>
                      {km.headline}
                    </span>
                  </button>
                )
              })}
            </div>
          </div>
        )}
      </>
    )
  }

  const renderDeepLine = (line: EngineLine) => {
    const score = formatEval(line.cp, line.mate)
    const isPos = (line.mate !== null && line.mate > 0) || (line.cp !== null && line.cp >= 0)
    const sanMoves = line.san_pv?.length ? line.san_pv : pvToSan(activeFen, line.pv, 8)
    const first = sanMoves[0]
    const rest = sanMoves.slice(1).join(' ')
    return (
      <button
        key={line.multipv}
        type="button"
        className="pv-card"
        onMouseEnter={() => onHoverPvArrow(line.pv[0] ?? null)}
        onMouseLeave={() => onHoverPvArrow(null)}
        onClick={() => onExploreLine(activeFen, line.pv)}
        title="Click to step into this variation on the board"
      >
        <span className={`pv-score ${isPos ? 'pos' : 'neg'}`}>{score}</span>
        <span className="pv-moves">
          <strong>{first ?? '-'}</strong> {rest}
        </span>
      </button>
    )
  }

  const renderDeepDiveTab = () => (
    <>
      <div className="deep-controls">
        <div className="deep-toolbar">
          <button
            type="button"
            className={`btn ${deepRunning ? 'btn-ghost' : 'btn-primary'}`}
            style={{ flex: 1 }}
            disabled={!engineAvailable}
            onClick={() => onToggleDeepDive(false)}
          >
            {deepRunning ? 'Stop' : 'Analyze Position'}
          </button>
          <select
            className="select-compact"
            value={deepTargetDepth}
            onChange={(e) => onDeepTargetDepthChange(Number(e.target.value))}
            aria-label="Target depth"
          >
            <option value={22}>d22</option>
            <option value={26}>d26</option>
            <option value={30}>d30</option>
            <option value={0}>inf</option>
          </select>
          <select
            className="select-compact"
            value={deepMultipv}
            onChange={(e) => onDeepMultipvChange(Number(e.target.value))}
            aria-label="MultiPV lines"
          >
            {[1, 2, 3, 4, 5].map((n) => (
              <option key={n} value={n}>
                {n} {n === 1 ? 'line' : 'lines'}
              </option>
            ))}
          </select>
        </div>

        <div className="telemetry-strip">
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={deepAutoFollow}
              onChange={(e) => onDeepAutoFollowChange(e.target.checked)}
            />
            <span>Auto-follow</span>
          </label>
          <span>
            {deepSnapshot
              ? `d${deepSnapshot.depth}${deepSnapshot.cached ? ' cached' : ''}${deepSnapshot.nps > 0 ? ` | ${formatNodes(deepSnapshot.nps)}/s` : ''}`
              : deepRunning
                ? 'Searching...'
                : 'Ready'}
          </span>
        </div>

        {deepError && <div className="alert-banner">{deepError}</div>}
      </div>

      {tablebase && tablebase.available && (
        <div className="tablebase-card">
          <div className="telemetry-strip">
            <strong style={{ color: 'var(--text-primary)', fontSize: 11.5 }}>
              7-piece tablebase: {tablebase.category || 'unknown'}
            </strong>
            <span>
              {tablebase.dtm !== null ? `DTM ${tablebase.dtm}` : ''}
              {tablebase.dtz !== null ? ` DTZ ${tablebase.dtz}` : ''}
            </span>
          </div>
          <div className="tb-moves">
            {tablebase.moves.slice(0, 6).map((tm) => (
              <button
                key={tm.uci}
                type="button"
                className="btn btn-ghost"
                style={{ height: 24, fontSize: 11, padding: '0 7px' }}
                onClick={() => onPlayExplorerMove(tm.uci)}
                title={`${tm.category}${tm.dtz !== null ? ` (DTZ ${tm.dtz})` : ''}`}
              >
                {tm.san}
              </button>
            ))}
          </div>
        </div>
      )}

      <div className="pv-list">
        {deepSnapshot && deepSnapshot.lines.length > 0 ? (
          <>
            {deepSnapshot.lines.map(renderDeepLine)}
            {deepSnapshot.cached && !deepRunning && (
              <button
                type="button"
                className="btn btn-subtle"
                style={{ alignSelf: 'flex-start', fontSize: 11.5 }}
                onClick={() => onToggleDeepDive(true)}
              >
                Re-run fresh search
              </button>
            )}
          </>
        ) : (
          <div className="empty-state">
            <h3>Interactive MultiPV</h3>
            <p>
              Run native Stockfish on the current board position or any explored variation. Hover a line to preview its arrow, or click to explore it.
            </p>
          </div>
        )}
      </div>
    </>
  )

  return (
    <aside className="analysis-panel" aria-label="Analysis panel">
      <div className="panel-tabs">
        <button
          type="button"
          className={`panel-tab ${activeTab === 'review' ? 'active' : ''}`}
          onClick={() => onTabChange('review')}
        >
          Review
        </button>
        <button
          type="button"
          className={`panel-tab ${activeTab === 'summary' ? 'active' : ''}`}
          onClick={() => onTabChange('summary')}
        >
          Summary
        </button>
        <button
          type="button"
          className={`panel-tab ${activeTab === 'explorer' ? 'active' : ''}`}
          onClick={() => onTabChange('explorer')}
        >
          Explorer
        </button>
        <button
          type="button"
          className={`panel-tab ${activeTab === 'deep' ? 'active' : ''}`}
          onClick={() => onTabChange('deep')}
        >
          Deep Dive
        </button>
      </div>

      <div className="panel-body">
        {activeTab === 'explorer' ? (
          <div className="summary-section" style={{ borderBottom: 'none' }}>
            <ExplorerPanel
              fen={activeFen}
              onSelectMove={(m) => onPlayExplorerMove(m.uci)}
              onOpenGame={onOpenGameMove}
            />
          </div>
        ) : !hasGame && activeTab !== 'deep' ? (
          <div className="empty-state" style={{ marginTop: 28 }}>
            <h3>No game selected</h3>
            <p>Import from Chess.com, Lichess, paste a PGN, or open a FEN position to start analyzing.</p>
          </div>
        ) : activeTab === 'review' ? (
          <>
            {review && (
              <EvalChart
                moves={review.moves}
                currentPly={currentPly}
                onSelectPly={onSelectPly}
              />
            )}
            {renderInsightCard()}
            <div className="move-list" ref={moveListRef}>
              {pairs.map((pair) => (
                <div key={pair.num} className="move-row">
                  <span className="move-num">{pair.num}.</span>
                  {renderMoveCell(pair.white)}
                  {renderMoveCell(pair.black)}
                </div>
              ))}
            </div>
          </>
        ) : activeTab === 'summary' ? (
          renderSummaryTab()
        ) : (
          renderDeepDiveTab()
        )}
      </div>
    </aside>
  )
}
