import { useMemo } from 'react'
import type { MoveReview } from '../types'
import { GRADE_META, evalToWhiteWinPct, formatEval } from '../utils/chess'

interface EvalChartProps {
  moves: MoveReview[]
  currentPly: number
  onSelectPly: (ply: number) => void
}

export function EvalChart({ moves, currentPly, onSelectPly }: EvalChartProps) {
  const width = 340
  const height = 74
  const padY = 4

  const points = useMemo(() => {
    const startPct = moves.length > 0 ? evalToWhiteWinPct(moves[0].eval_before_cp, moves[0].mate_before) : 50
    const pts = [
      {
        ply: 0,
        pct: startPct,
        label: 'Start',
        color: null as string | null,
      },
    ]
    for (const m of moves) {
      const pct = evalToWhiteWinPct(m.eval_after_cp, m.mate_after)
      const isKey = m.classification === 'blunder' || m.classification === 'brilliant' || m.classification === 'missed_win'
      pts.push({
        ply: m.ply,
        pct,
        label: `${m.move_number}${m.color === 'white' ? '.' : '...'} ${m.san} (${formatEval(m.eval_after_cp, m.mate_after)})`,
        color: isKey ? GRADE_META[m.classification].color : null,
      })
    }
    return pts
  }, [moves])

  if (points.length < 2) return null

  const maxPly = points.length - 1
  const xFor = (ply: number) => (ply / maxPly) * width
  const yFor = (pct: number) => padY + ((100 - pct) / 100) * (height - padY * 2)

  const linePath = points
    .map((p, i) => `${i === 0 ? 'M' : 'L'} ${xFor(p.ply).toFixed(1)} ${yFor(p.pct).toFixed(1)}`)
    .join(' ')
  const areaPath = `${linePath} L ${width} ${height - padY} L 0 ${height - padY} Z`
  const clampedPly = Math.max(0, Math.min(maxPly, currentPly))
  const activePt = points[clampedPly]

  return (
    <div className="eval-chart-wrap">
      <svg
        className="eval-chart-svg"
        viewBox={`0 0 ${width} ${height}`}
        preserveAspectRatio="none"
        role="img"
        aria-label="Advantage chart"
        onClick={(e) => {
          const rect = e.currentTarget.getBoundingClientRect()
          const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width))
          onSelectPly(Math.round(ratio * maxPly))
        }}
      >
        <rect x="0" y="0" width={width} height={height} rx="4" fill="#0f141b" />
        <line
          x1="0"
          y1={yFor(50)}
          x2={width}
          y2={yFor(50)}
          stroke="rgba(255,255,255,0.12)"
          strokeWidth="1"
          strokeDasharray="3 3"
        />
        <path d={areaPath} fill="rgba(220, 227, 234, 0.22)" />
        <path d={linePath} fill="none" stroke="#dce3ea" strokeWidth="1.5" />
        {points.map(
          (p) =>
            p.color && (
              <circle
                key={p.ply}
                cx={xFor(p.ply)}
                cy={yFor(p.pct)}
                r="2.8"
                fill={p.color}
                stroke="#0d1117"
                strokeWidth="0.9"
              >
                <title>{p.label}</title>
              </circle>
            ),
        )}
        <line
          x1={xFor(activePt.ply)}
          y1="0"
          x2={xFor(activePt.ply)}
          y2={height}
          stroke="#e2211c"
          strokeWidth="1.5"
        />
      </svg>
    </div>
  )
}
