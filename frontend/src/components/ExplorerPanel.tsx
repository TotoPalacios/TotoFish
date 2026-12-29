import { useEffect, useState } from 'react'
import { fetchExplorer } from '../api'
import type { ExplorerMove, ExplorerResponse } from '../types'

interface ExplorerPanelProps {
  fen: string
  actionHint?: string
  onSelectMove: (move: ExplorerMove) => void
  onOpenGame?: (gameId: number, ply: number) => void
}

export function ExplorerPanel({
  fen,
  actionHint,
  onSelectMove,
  onOpenGame,
}: ExplorerPanelProps) {
  const [source, setSource] = useState<'personal' | 'masters' | 'lichess'>('personal')
  const [data, setData] = useState<ExplorerResponse | null>(null)
  const [loading, setLoading] = useState(false)

  useEffect(() => {
    let alive = true
    setLoading(true)
    fetchExplorer(fen, source)
      .then((res) => {
        if (alive) setData(res)
      })
      .catch((err) => {
        if (alive) {
          setData({
            available: false,
            source,
            white: 0,
            draws: 0,
            black: 0,
            opening: null,
            moves: [],
            recent_games: [],
            error: err instanceof Error ? err.message : 'Explorer unavailable.',
          })
        }
      })
      .finally(() => {
        if (alive) setLoading(false)
      })
    return () => {
      alive = false
    }
  }, [fen, source])

  const totalGames = data ? data.white + data.draws + data.black : 0

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
      <div className="filter-row">
        {(['personal', 'masters', 'lichess'] as const).map((src) => (
          <button
            key={src}
            type="button"
            className={`filter-chip ${source === src ? 'active' : ''}`}
            onClick={() => setSource(src)}
          >
            {src === 'personal' ? 'Personal' : src === 'masters' ? 'Masters' : 'Club'}
          </button>
        ))}
      </div>

      <div className="telemetry-strip">
        <span>
          {loading
            ? 'Loading positions...'
            : data?.opening
              ? `${data.opening.eco} ${data.opening.name}`
              : source === 'personal'
                ? 'Local SQLite database'
                : 'Reference games'}
        </span>
        <span>{totalGames.toLocaleString()} games</span>
      </div>

      {data && !data.available && data.error && (
        <div className="alert-banner">{data.error}</div>
      )}

      {data && data.moves.length > 0 ? (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
          {data.moves.map((m) => {
            const sum = Math.max(1, m.total)
            const wp = (m.white / sum) * 100
            const dp = (m.draws / sum) * 100
            const bp = (m.black / sum) * 100
            return (
              <button
                key={m.uci}
                type="button"
                className="explorer-row"
                onClick={() => onSelectMove(m)}
                title={actionHint || `Play ${m.san}`}
              >
                <span className="mono" style={{ fontWeight: 600, fontSize: 12 }}>
                  {m.san}
                </span>
                <span className="mono" style={{ fontSize: 11, color: 'var(--text-secondary)', textAlign: 'right' }}>
                  {m.total.toLocaleString()}
                </span>
                <div className="wdl-bar">
                  {wp > 0 && (
                    <div className="wdl-w" style={{ width: `${wp}%` }}>
                      {wp >= 18 ? `${Math.round(wp)}%` : ''}
                    </div>
                  )}
                  {dp > 0 && (
                    <div className="wdl-d" style={{ width: `${dp}%` }}>
                      {dp >= 18 ? `${Math.round(dp)}%` : ''}
                    </div>
                  )}
                  {bp > 0 && (
                    <div className="wdl-b" style={{ width: `${bp}%` }}>
                      {bp >= 18 ? `${Math.round(bp)}%` : ''}
                    </div>
                  )}
                </div>
              </button>
            )
          })}
        </div>
      ) : (
        !loading && (
          <p className="hint-text">
            {source === 'personal'
              ? 'No matching reviewed positions in your local library yet.'
              : 'No reference games found for this position.'}
          </p>
        )
      )}

      {source === 'personal' && data && data.recent_games.length > 0 && onOpenGame && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 5, marginTop: 4 }}>
          <span className="kpi-label">Matching games</span>
          {data.recent_games.map((g) => (
            <button
              key={`${g.game_id}-${g.ply}`}
              type="button"
              className="moment-item"
              onClick={() => onOpenGame(g.game_id, g.ply)}
            >
              <span style={{ fontSize: 11.5, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                {g.white_player} vs {g.black_player}
              </span>
              <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', flexShrink: 0 }}>
                {g.san} | {g.result}
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  )
}
