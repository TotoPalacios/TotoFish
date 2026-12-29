import { useEffect, useMemo, useRef } from 'react'
import type {
  BaseMove,
  DeepDiveSnapshot,
  EngineLine,
  GameReview,
  MoveReview,
  ReviewProgress,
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

export type AnalysisTab = 'review' | 'summary' | 'deep'

interface ReviewPanelProps {
  activeTab: AnalysisTab
  onTabChange: (tab: AnalysisTab) => void
  hasGame: boolean
  baseMoves: BaseMove[]
  review: GameReview | null
  currentPly: number
  activeFen: string
  engineAvailable: boolean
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
  // live deep dive controls
  deepTargetDepth: number
  deepMultipv: number
  deepRunning: boolean
  deepSnapshot: DeepDiveSnapshot | null
  deepError: string | null
  onDeepTargetDepthChange: (d: number) => void
  onDeepMultipvChange: (m: number) => void
  onToggleDeepDive: (force?: boolean) => void
  onHoverPvArrow: (uci: string | null) => void
  llmEnabled: boolean
  narratingPly: number | null
  onNarrateMove: (ply: number) => void
  onSparHere: (fen: string, label: string, color: 'white' | 'black') => void
}

export function ReviewPanel({
  activeTab,
  onTabChange,
  hasGame,
  baseMoves,
  review,
  currentPly,
  activeFen,
  engineAvailable,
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
  deepTargetDepth,
  deepMultipv,
  deepRunning,
  deepSnapshot,
  deepError,
  onDeepTargetDepthChange,
  onDeepMultipvChange,
  onToggleDeepDive,
  onHoverPvArrow,
  llmEnabled,
  narratingPly,
  onNarrateMove,
  onSparHere,
}: ReviewPanelProps) {
  const moveListRef = useRef<HTMLDivElement | null>(null)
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
                ? `Run Review (Depth ${reviewDepth})`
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
    return (
      <>
        <div className="summary-section">
          <h4>Accuracy &amp; precision</h4>
          <div className="accuracy-grid">
            <div className="accuracy-tile">
              <span className="side">White</span>
              <span className="value">{review.white_accuracy.toFixed(1)}%</span>
              <span className="sub">{review.white_acpl.toFixed(1)} ACPL</span>
            </div>
            <div className="accuracy-tile">
              <span className="side">Black</span>
              <span className="value">{review.black_accuracy.toFixed(1)}%</span>
              <span className="sub">{review.black_acpl.toFixed(1)} ACPL</span>
            </div>
          </div>
          <div className="telemetry-strip" style={{ gap: 10 }}>
            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              {review.opening_name || 'Unknown opening'}
            </span>
            <span style={{ whiteSpace: 'nowrap', flexShrink: 0 }}>
              {review.eco || '-'} | book ply {review.book_ply}
            </span>
          </div>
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
              Re-review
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
          <span>
            {deepSnapshot
              ? `Depth ${deepSnapshot.depth}${deepSnapshot.cached ? ' (cached)' : ''}`
              : deepRunning
                ? 'Starting Stockfish...'
                : 'Ready'}
          </span>
          <span>
            {deepSnapshot && deepSnapshot.nps > 0
              ? `${formatNodes(deepSnapshot.nodes)} nodes | ${formatNodes(deepSnapshot.nps)}/s`
              : deepSnapshot?.engine_name || ''}
          </span>
        </div>

        {deepError && <div className="alert-banner">{deepError}</div>}
      </div>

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
          className={`panel-tab ${activeTab === 'deep' ? 'active' : ''}`}
          onClick={() => onTabChange('deep')}
        >
          Deep Dive
        </button>
      </div>

      <div className="panel-body">
        {!hasGame && activeTab !== 'deep' ? (
          <div className="empty-state" style={{ marginTop: 28 }}>
            <h3>No game selected</h3>
            <p>Import from Chess.com, Lichess, or paste a PGN to start analyzing with Stockfish.</p>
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
