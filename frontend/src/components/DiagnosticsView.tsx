import { useCallback, useEffect, useState } from 'react'
import {
  cancelBatchReview,
  fetchBatchStatus,
  fetchDiagnostics,
  startBatchReview,
} from '../api'
import type { BatchReviewStatus, DiagnosticsResponse, ReviewMode } from '../types'
import { GRADE_META, formatClock, formatEval } from '../utils/chess'

interface DiagnosticsViewProps {
  engineAvailable: boolean
  defaultDepth: number
  defaultMode: ReviewMode
  defaultPlayer: string
  onInspectMove: (gameId: number, ply: number) => void
  onSparPosition: (fen: string, label: string, color: 'white' | 'black') => void
  onOpenDrills: () => void
  onOpenRepertoire: () => void
}

export function DiagnosticsView({
  engineAvailable,
  defaultDepth,
  defaultMode,
  defaultPlayer,
  onInspectMove,
  onSparPosition,
  onOpenDrills,
  onOpenRepertoire,
}: DiagnosticsViewProps) {
  const [player, setPlayer] = useState(defaultPlayer || '')
  const [color, setColor] = useState<'all' | 'white' | 'black'>('all')
  const [timeClass, setTimeClass] = useState('all')
  const [batchMode, setBatchMode] = useState<ReviewMode>(defaultMode || 'fast')
  const [data, setData] = useState<DiagnosticsResponse | null>(null)
  const [batch, setBatch] = useState<BatchReviewStatus | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)

  const load = useCallback(async () => {
    setError(null)
    try {
      const res = await fetchDiagnostics({
        player: player || undefined,
        time_class: timeClass,
        color,
      })
      setData(res)
      setBatch(res.batch)
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to load diagnostics.')
    } finally {
      setLoading(false)
    }
  }, [player, timeClass, color])

  useEffect(() => {
    void load()
  }, [load])

  useEffect(() => {
    if (!batch?.running) return
    const id = window.setInterval(async () => {
      try {
        const status = await fetchBatchStatus()
        setBatch(status)
        if (!status.running) {
          void load()
        }
      } catch {
        // ignore transient poll failure
      }
    }, 900)
    return () => window.clearInterval(id)
  }, [batch?.running, load])

  const handleStartBatch = async () => {
    setError(null)
    try {
      const res = await startBatchReview({
        mode: batchMode,
        depth: batchMode === 'exact' ? defaultDepth || 18 : undefined,
        limit: 50,
        player: player || undefined,
      })
      setBatch(res)
      if (!res.running) {
        void load()
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Batch review failed to start.')
    }
  }

  const handleCancelBatch = async () => {
    try {
      const res = await cancelBatchReview()
      setBatch(res)
    } catch {
      // ignore cancel error
    }
  }

  const ov = data?.overview
  const maxClockRate = Math.max(
    1,
    ...(data?.time_trouble.clock_buckets.map((b) => b.blunder_rate_pct) ?? [1]),
  )
  const maxThinkRate = Math.max(
    1,
    ...(data?.time_trouble.think_buckets.map((b) => b.blunder_rate_pct) ?? [1]),
  )

  return (
    <div className="page-scroll">
      <div className="page-container">
        <div className="diag-toolbar">
          <div className="diag-filters">
            <select
              className="select-compact"
              value={player}
              onChange={(e) => setPlayer(e.target.value)}
              aria-label="Filter player"
            >
              <option value="">All players</option>
              {data?.players.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name} ({p.games})
                </option>
              ))}
            </select>
            <select
              className="select-compact"
              value={color}
              onChange={(e) => setColor(e.target.value as 'all' | 'white' | 'black')}
              aria-label="Filter color"
            >
              <option value="all">Both colors</option>
              <option value="white">White</option>
              <option value="black">Black</option>
            </select>
            <select
              className="select-compact"
              value={timeClass}
              onChange={(e) => setTimeClass(e.target.value)}
              aria-label="Filter time class"
            >
              <option value="all">All speeds</option>
              <option value="bullet">Bullet</option>
              <option value="blitz">Blitz</option>
              <option value="rapid">Rapid</option>
              <option value="classical">Classical</option>
            </select>
          </div>

          <div className="diag-filters">
            {batch?.running ? (
              <>
                <span className="mono" style={{ fontSize: 11.5, color: 'var(--text-secondary)' }}>
                  {batch.done}/{batch.total} ({batch.current_ply_pct.toFixed(0)}%) - {batch.current_label || 'working'}
                </span>
                <button type="button" className="btn btn-ghost" onClick={handleCancelBatch}>
                  Stop Batch
                </button>
              </>
            ) : (
              <>
                <select
                  className="select-compact"
                  value={batchMode}
                  onChange={(e) => setBatchMode(e.target.value as ReviewMode)}
                  aria-label="Batch review speed"
                >
                  <option value="ultra">Ultra (~1s/game)</option>
                  <option value="fast">Fast (recommended)</option>
                  <option value="strong">Strong (d22 bounded)</option>
                  <option value="exact">Exact d{defaultDepth || 18}</option>
                </select>
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={!engineAvailable || !ov || ov.unreviewed_games === 0}
                  onClick={handleStartBatch}
                >
                  {ov && ov.unreviewed_games > 0
                    ? `Batch Review (${ov.unreviewed_games} unreviewed)`
                    : 'All games reviewed'}
                </button>
              </>
            )}
          </div>
        </div>

        {batch?.running && (
          <div className="progress-track">
            <div
              className="progress-fill"
              style={{
                width: `${((batch.done + batch.current_ply_pct / 100) / Math.max(1, batch.total)) * 100}%`,
              }}
            />
          </div>
        )}

        {data?.activity && (
          <div className="plan-strip">
            <div>
              <span className="kpi-label">
                {data.activity.streak} day streak
              </span>
              <div className="streak-dots" aria-label="Last 7 days activity">
                {data.activity.days.map((d) => (
                  <div
                    key={d.date}
                    className={`streak-day ${d.active ? 'active' : ''}`}
                    title={`${d.date}: ${d.active ? 'Active' : 'No session'}`}
                  >
                    {d.label}
                  </div>
                ))}
              </div>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <span className="kpi-label">Today&apos;s plan</span>
              <div className="plan-actions">
                <button type="button" className="plan-pill" onClick={onOpenDrills}>
                  <span className="mono" style={{ color: 'var(--accent)', fontWeight: 700 }}>
                    {data.activity.due_drills}
                  </span>
                  <span>Due blunder drills</span>
                </button>
                <button type="button" className="plan-pill" onClick={onOpenRepertoire}>
                  <span className="mono" style={{ color: '#38bdf8', fontWeight: 700 }}>
                    {data.activity.due_repertoire_nodes}
                  </span>
                  <span>Due repertoire lines</span>
                </button>
                {ov && ov.unreviewed_games > 0 && (
                  <button
                    type="button"
                    className="plan-pill"
                    disabled={!engineAvailable || Boolean(batch?.running)}
                    onClick={handleStartBatch}
                  >
                    <span className="mono" style={{ color: '#4ade80', fontWeight: 700 }}>
                      {ov.unreviewed_games}
                    </span>
                    <span>Review pending games</span>
                  </button>
                )}
                {data.blown_wins[0] && (
                  <button
                    type="button"
                    className="plan-pill"
                    onClick={() =>
                      onSparPosition(
                        data.blown_wins[0].fen_at_peak,
                        `vs ${data.blown_wins[0].opponent}`,
                        data.blown_wins[0].color,
                      )
                    }
                  >
                    <span>Rematch blown win</span>
                  </button>
                )}
              </div>
            </div>
          </div>
        )}

        {error && <div className="alert-banner">{error}</div>}

        {loading && !data ? (
          <div className="empty-state">
            <p>Loading diagnostics...</p>
          </div>
        ) : ov && ov.reviewed_games === 0 ? (
          <div className="section-card">
            <div className="empty-state">
              <h3>No reviewed games yet</h3>
              <p>
                Run a batch review above or review individual games in the Analyze view to populate opening bleed, time trouble, blown wins, and tactical motif metrics.
              </p>
            </div>
          </div>
        ) : (
          ov &&
          data && (
            <>
              <div className="kpi-grid">
                <div className="kpi-card">
                  <span className="kpi-label">Reviewed games</span>
                  <span className="kpi-val">{ov.reviewed_games}</span>
                  <span className="kpi-sub">
                    {ov.unreviewed_games} pending / {ov.total_games} total
                  </span>
                </div>
                <div className="kpi-card">
                  <span className="kpi-label">Avg accuracy (W / B)</span>
                  <span className="kpi-val">
                    {ov.white_accuracy.toFixed(0)} / {ov.black_accuracy.toFixed(0)}%
                  </span>
                  <span className="kpi-sub">
                    ACPL {ov.white_acpl.toFixed(1)} / {ov.black_acpl.toFixed(1)}
                  </span>
                </div>
                <div className="kpi-card">
                  <span className="kpi-label">Blunders per game</span>
                  <span className="kpi-val">{ov.avg_blunders_per_game.toFixed(2)}</span>
                  <span className="kpi-sub">
                    {ov.grade_counts.blunder ?? 0} blunders, {ov.grade_counts.mistake ?? 0} mistakes
                  </span>
                </div>
                <div className="kpi-card">
                  <span className="kpi-label">Record</span>
                  <span className="kpi-val">
                    {player ? `${ov.wins}-${ov.draws}-${ov.losses}` : `${data.blown_wins.length} blown`}
                  </span>
                  <span className="kpi-sub">
                    {player ? 'W-D-L for selected player' : 'Positions >= 80% not won'}
                  </span>
                </div>
              </div>

              {data.phase_accuracy && (
                <div className="phase-grid">
                  {(['opening', 'middlegame', 'endgame'] as const).map((phase) => {
                    const wv = data.phase_accuracy?.white?.[phase]
                    const bv = data.phase_accuracy?.black?.[phase]
                    return (
                      <div key={phase} className="phase-tile">
                        <span>{phase} accuracy (W / B)</span>
                        <strong>
                          {wv !== null && wv !== undefined ? `${wv.toFixed(1)}%` : '-'}
                          {' / '}
                          {bv !== null && bv !== undefined ? `${bv.toFixed(1)}%` : '-'}
                        </strong>
                      </div>
                    )
                  })}
                </div>
              )}

              <div className="diag-grid">
                <section className="section-card">
                  <div className="section-header">
                    <h3>Opening eval bleed (worst first)</h3>
                    <span className="hint-text">Sampled at book exit or ply 10</span>
                  </div>
                  <div className="section-body" style={{ overflowX: 'auto' }}>
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>Opening</th>
                          <th>Color</th>
                          <th>Games</th>
                          <th>Exit eval</th>
                          <th>Acc</th>
                          <th>Blunder%</th>
                        </tr>
                      </thead>
                      <tbody>
                        {data.opening_bleed.slice(0, 10).map((row) => (
                          <tr key={`${row.eco}-${row.opening_name}-${row.color}`}>
                            <td style={{ maxWidth: 230, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                              <span className="mono" style={{ color: 'var(--text-muted)', marginRight: 6 }}>
                                {row.eco}
                              </span>
                              {row.opening_name}
                            </td>
                            <td style={{ textTransform: 'capitalize', color: 'var(--text-secondary)' }}>
                              {row.color}
                            </td>
                            <td className="mono">{row.games}</td>
                            <td
                              className="mono"
                              style={{ color: row.avg_eval_cp_at_exit < -50 ? '#ff9c99' : 'var(--text-primary)' }}
                            >
                              {row.avg_eval_cp_at_exit >= 0 ? '+' : ''}
                              {(row.avg_eval_cp_at_exit / 100).toFixed(2)}
                            </td>
                            <td className="mono">{row.avg_accuracy.toFixed(0)}%</td>
                            <td className="mono">{row.blunder_rate_pct.toFixed(1)}%</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </section>

                <section className="section-card">
                  <div className="section-header">
                    <h3>Time trouble &amp; clock discipline</h3>
                    <span className="hint-text">Blunder rate by %clk and think time</span>
                  </div>
                  <div className="section-body">
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 7 }}>
                      <span className="kpi-label">Remaining clock (%clk)</span>
                      {data.time_trouble.clock_buckets.map((b) => (
                        <div key={b.key} className="bar-row">
                          <span className="mono" style={{ color: 'var(--text-secondary)' }}>
                            {b.label}
                          </span>
                          <div className="bar-track">
                            <div
                              className="bar-fill"
                              style={{ width: `${(b.blunder_rate_pct / maxClockRate) * 100}%` }}
                            />
                          </div>
                          <span className="mono" style={{ textAlign: 'right', fontSize: 11.5 }}>
                            {b.blunder_rate_pct.toFixed(1)}% ({b.blunders}/{b.moves})
                          </span>
                        </div>
                      ))}
                    </div>

                    <div style={{ display: 'flex', flexDirection: 'column', gap: 7, marginTop: 6 }}>
                      <span className="kpi-label">Time spent per move</span>
                      {data.time_trouble.think_buckets.map((b) => (
                        <div key={b.key} className="bar-row">
                          <span className="mono" style={{ color: 'var(--text-secondary)' }}>
                            {b.label}
                          </span>
                          <div className="bar-track">
                            <div
                              className="bar-fill muted"
                              style={{ width: `${(b.blunder_rate_pct / maxThinkRate) * 100}%` }}
                            />
                          </div>
                          <span className="mono" style={{ textAlign: 'right', fontSize: 11.5 }}>
                            {b.blunder_rate_pct.toFixed(1)}% ({b.blunders}/{b.moves})
                          </span>
                        </div>
                      ))}
                    </div>

                    {data.time_trouble.worst_moves.length > 0 && (
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 5, marginTop: 8 }}>
                        <span className="kpi-label">Worst moves under 60s</span>
                        {data.time_trouble.worst_moves.slice(0, 4).map((m) => (
                          <div key={`${m.game_id}-${m.ply}`} className="diag-row-item">
                            <div className="diag-row-meta">
                              <span className="mono" style={{ fontSize: 12 }}>
                                {m.move_number}
                                {m.color === 'white' ? '.' : '...'} {m.san} vs {m.opponent}
                              </span>
                              <span className="hint-text">
                                {formatClock(m.clock_seconds)} left | -{m.win_loss.toFixed(0)} win% | {m.headline}
                              </span>
                            </div>
                            <button
                              type="button"
                              className="btn btn-ghost"
                              style={{ height: 26, fontSize: 11 }}
                              onClick={() => onInspectMove(m.game_id, m.ply)}
                            >
                              Inspect
                            </button>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                </section>

                <section className="section-card">
                  <div className="section-header">
                    <h3>Blown winning positions</h3>
                    <span className="hint-text">Hit &gt;= 80% win chance then drew/lost</span>
                  </div>
                  <div className="section-body">
                    {data.blown_wins.length === 0 ? (
                      <p className="hint-text">No blown winning positions found in the current filter.</p>
                    ) : (
                      data.blown_wins.slice(0, 8).map((bw) => (
                        <div key={`${bw.game_id}-${bw.color}`} className="diag-row-item">
                          <div className="diag-row-meta">
                            <span style={{ fontSize: 12.5, fontWeight: 500 }}>
                              vs {bw.opponent} ({bw.result}, {bw.color})
                            </span>
                            <span className="hint-text">
                              Peak {formatEval(bw.peak_eval_cp, bw.peak_mate)} ({bw.peak_win_pct.toFixed(0)}%) | slipped with {bw.slip_san} (-{bw.slip_win_loss.toFixed(0)}%)
                            </span>
                          </div>
                          <div className="diag-row-actions">
                            <button
                              type="button"
                              className="btn btn-ghost"
                              style={{ height: 26, fontSize: 11 }}
                              onClick={() => onInspectMove(bw.game_id, bw.slip_ply)}
                            >
                              Inspect
                            </button>
                            <button
                              type="button"
                              className="btn btn-primary"
                              style={{ height: 26, fontSize: 11 }}
                              onClick={() =>
                                onSparPosition(
                                  bw.fen_at_peak,
                                  `vs ${bw.opponent} (peak ${formatEval(bw.peak_eval_cp, bw.peak_mate)})`,
                                  bw.color,
                                )
                              }
                            >
                              Rematch
                            </button>
                          </div>
                        </div>
                      ))
                    )}
                  </div>
                </section>

                <section className="section-card">
                  <div className="section-header">
                    <h3>Recurring tactical &amp; positional themes</h3>
                    <span className="hint-text">Across inaccuracies, mistakes, blunders</span>
                  </div>
                  <div className="section-body">
                    {data.tactical_themes.length === 0 ? (
                      <p className="hint-text">No recurring themes tagged yet.</p>
                    ) : (
                      data.tactical_themes.map((t) => (
                        <div key={t.tag} className="diag-row-item" style={{ alignItems: 'flex-start' }}>
                          <div className="diag-row-meta" style={{ gap: 5 }}>
                            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                              <span className="motif-tag" style={{ fontSize: 11.5, color: 'var(--text-primary)' }}>
                                {t.tag.replace('_', ' ')}
                              </span>
                              <span className="mono" style={{ fontSize: 11.5, color: 'var(--text-secondary)' }}>
                                {t.count}x ({t.blunder_count} blunders, avg -{t.avg_win_loss.toFixed(1)}%)
                              </span>
                            </div>
                            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                              {t.examples.map((ex) => {
                                const meta = GRADE_META[ex.classification]
                                return (
                                  <button
                                    key={`${ex.game_id}-${ex.ply}`}
                                    type="button"
                                    className="btn btn-subtle"
                                    style={{ height: 22, fontSize: 11, padding: '0 6px' }}
                                    onClick={() => onInspectMove(ex.game_id, ex.ply)}
                                  >
                                    <span style={{ color: meta.color }}>{meta.glyph}</span>
                                    <span>
                                      {ex.move_number}
                                      {ex.color === 'white' ? '.' : '...'} {ex.san}
                                    </span>
                                  </button>
                                )
                              })}
                            </div>
                          </div>
                        </div>
                      ))
                    )}
                  </div>
                </section>
              </div>
            </>
          )
        )}
      </div>
    </div>
  )
}
