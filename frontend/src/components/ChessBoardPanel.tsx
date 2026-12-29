import 'chessground/assets/chessground.base.css'
import 'chessground/assets/chessground.cburnett.css'

import { useEffect, useRef } from 'react'
import { Chessground } from 'chessground'
import type { Api } from 'chessground/api'
import type { DrawShape } from 'chessground/draw'
import type { Key } from 'chessground/types'
import { EvalBar } from './EvalBar'
import type { Classification } from '../types'
import {
  GRADE_META,
  formatClock,
  getLegalDests,
  materialDiff,
  squareToPercent,
  turnFromFen,
} from '../utils/chess'

interface PlayerStrip {
  name: string
  elo: number | null
  clock: number | null
  accuracy: number | null
  color: 'white' | 'black'
}

interface ChessBoardPanelProps {
  fen: string
  lastMove: [Key, Key] | null
  arrows: DrawShape[]
  orientation: 'white' | 'black'
  evalCp: number | null
  evalMate: number | null
  gradeBadge: { square: string; classification: Classification } | null
  whitePlayer: PlayerStrip
  blackPlayer: PlayerStrip
  isExploring: boolean
  canPrev: boolean
  canNext: boolean
  onUserMove: (from: string, to: string) => void
  onFirst: () => void
  onPrev: () => void
  onNext: () => void
  onLast: () => void
  onFlip: () => void
  onExitVariation: () => void
}

export function ChessBoardPanel({
  fen,
  lastMove,
  arrows,
  orientation,
  evalCp,
  evalMate,
  gradeBadge,
  whitePlayer,
  blackPlayer,
  isExploring,
  canPrev,
  canNext,
  onUserMove,
  onFirst,
  onPrev,
  onNext,
  onLast,
  onFlip,
  onExitVariation,
}: ChessBoardPanelProps) {
  const boardRef = useRef<HTMLDivElement | null>(null)
  const cgRef = useRef<Api | null>(null)
  const onUserMoveRef = useRef(onUserMove)
  onUserMoveRef.current = onUserMove

  useEffect(() => {
    if (!boardRef.current) return
    const api = Chessground(boardRef.current, {
      fen,
      orientation,
      coordinates: true,
      animation: { enabled: true, duration: 150 },
      movable: {
        free: false,
        color: 'both',
        showDests: true,
        events: {
          after: (orig, dest) => {
            onUserMoveRef.current(orig, dest)
          },
        },
      },
      drawable: {
        enabled: true,
        visible: true,
        autoShapes: arrows,
      },
    })
    cgRef.current = api

    const observer = new ResizeObserver(() => {
      api.redrawAll()
    })
    observer.observe(boardRef.current)

    return () => {
      observer.disconnect()
      api.destroy()
      cgRef.current = null
    }
    // initialize chessground once; subsequent prop changes update via set()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  useEffect(() => {
    const api = cgRef.current
    if (!api) return
    const turn = turnFromFen(fen)
    const dests = getLegalDests(fen)
    api.set({
      fen,
      orientation,
      turnColor: turn,
      lastMove: lastMove ?? undefined,
      movable: {
        free: false,
        color: turn,
        dests,
      },
      drawable: {
        autoShapes: arrows,
      },
    })
  }, [fen, orientation, lastMove, arrows])

  const mat = materialDiff(fen)
  const topPlayer = orientation === 'white' ? blackPlayer : whitePlayer
  const bottomPlayer = orientation === 'white' ? whitePlayer : blackPlayer
  const badgePos =
    gradeBadge && !isExploring ? squareToPercent(gradeBadge.square, orientation) : null
  const badgeMeta = gradeBadge ? GRADE_META[gradeBadge.classification] : null

  const renderStrip = (p: PlayerStrip) => {
    const lead = p.color === 'white' ? mat.white : mat.black
    const clk = formatClock(p.clock)
    const isLow = p.clock !== null && p.clock < 30
    return (
      <div className="player-bar">
        <div className="player-info">
          <span className={`color-swatch ${p.color}`} />
          <span className="player-name">{p.name}</span>
          {p.elo && <span className="player-elo">{p.elo}</span>}
          {lead > 0 && <span className="player-mat">+{lead}</span>}
        </div>
        <div className="player-right">
          {p.accuracy !== null && <span className="acc-pill">{p.accuracy.toFixed(1)}%</span>}
          {clk && <span className={`clock-box ${isLow ? 'low' : ''}`}>{clk}</span>}
        </div>
      </div>
    )
  }

  return (
    <section className="board-stage" aria-label="Chess board workstation">
      <div className="board-column">
        {renderStrip(topPlayer)}
        <div className="board-row">
          <EvalBar cp={evalCp} mate={evalMate} flipped={orientation === 'black'} />
          <div className="board-wrap">
            <div ref={boardRef} className="cg-wrap" />
            {badgePos && badgeMeta && (
              <div
                className="board-grade-badge"
                style={{
                  left: `${badgePos.left}%`,
                  top: `${badgePos.top}%`,
                  background: badgeMeta.color,
                }}
                title={badgeMeta.label}
              >
                {badgeMeta.glyph}
              </div>
            )}
          </div>
        </div>
        {renderStrip(bottomPlayer)}

        <div className="transport-row">
          <div className="transport-btns">
            <button type="button" className="transport-btn" onClick={onFirst} disabled={!canPrev} title="Start (Home)">
              |&lt;
            </button>
            <button type="button" className="transport-btn" onClick={onPrev} disabled={!canPrev} title="Previous move (Left)">
              &lt;
            </button>
            <button type="button" className="transport-btn" onClick={onNext} disabled={!canNext} title="Next move (Right)">
              &gt;
            </button>
            <button type="button" className="transport-btn" onClick={onLast} disabled={!canNext} title="End (End)">
              &gt;|
            </button>
            <button type="button" className="transport-btn" onClick={onFlip} title="Flip board (F)">
              Flip
            </button>
          </div>

          {isExploring && (
            <div className="variation-pill">
              <span>Exploring variation</span>
              <button type="button" onClick={onExitVariation}>
                Back to game
              </button>
            </div>
          )}
        </div>
      </div>
    </section>
  )
}
