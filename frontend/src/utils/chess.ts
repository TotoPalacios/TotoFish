import { Chess, type Square } from 'chess.js'
import type { Key } from 'chessground/types'
import type { Classification } from '../types'

export const STARTING_FEN = 'rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1'

export interface GradeMeta {
  label: string
  glyph: string
  color: string
  bg: string
}

export const GRADE_ORDER: Classification[] = [
  'brilliant',
  'great',
  'best',
  'excellent',
  'good',
  'book',
  'inaccuracy',
  'mistake',
  'missed_win',
  'blunder',
]

export const GRADE_META: Record<Classification, GradeMeta> = {
  brilliant: { label: 'Brilliant', glyph: '!!', color: '#2DD4BF', bg: 'rgba(45, 212, 191, 0.16)' },
  great: { label: 'Great', glyph: '!', color: '#38BDF8', bg: 'rgba(56, 189, 248, 0.16)' },
  best: { label: 'Best', glyph: '★', color: '#4ADE80', bg: 'rgba(74, 222, 128, 0.15)' },
  excellent: { label: 'Excellent', glyph: '✓', color: '#86EFAC', bg: 'rgba(134, 239, 172, 0.12)' },
  good: { label: 'Good', glyph: '·', color: '#94A3B8', bg: 'rgba(148, 163, 184, 0.12)' },
  book: { label: 'Book', glyph: 'B', color: '#C0A47A', bg: 'rgba(192, 164, 122, 0.15)' },
  inaccuracy: { label: 'Inaccuracy', glyph: '?!', color: '#FACC15', bg: 'rgba(250, 204, 21, 0.16)' },
  mistake: { label: 'Mistake', glyph: '?', color: '#FB923C', bg: 'rgba(251, 146, 60, 0.16)' },
  missed_win: { label: 'Missed Win', glyph: '−', color: '#F97316', bg: 'rgba(249, 115, 22, 0.16)' },
  blunder: { label: 'Blunder', glyph: '??', color: '#E2211C', bg: 'rgba(226, 33, 28, 0.22)' },
}

export function evalToWhiteWinPct(cp: number | null, mate: number | null): number {
  if (mate !== null && mate !== undefined) {
    if (mate > 0) return 100
    if (mate < 0) return 0
    return 50
  }
  if (cp === null || cp === undefined) return 50
  const clamped = Math.max(-4000, Math.min(4000, cp))
  return 50 + 50 * (2 / (1 + Math.exp(-0.00368208 * clamped)) - 1)
}

export function formatEval(cp: number | null, mate: number | null): string {
  if (mate !== null && mate !== undefined) {
    return mate > 0 ? `M${mate}` : `-M${Math.abs(mate)}`
  }
  if (cp === null || cp === undefined) return '0.0'
  const val = cp / 100
  return val > 0 ? `+${val.toFixed(1)}` : val.toFixed(1)
}

export function formatClock(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || Number.isNaN(seconds)) return ''
  const total = Math.max(0, Math.floor(seconds))
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
  }
  return `${m}:${String(s).padStart(2, '0')}`
}

export function splitUci(uci: string | null | undefined): [Key, Key] | null {
  if (!uci || uci.length < 4) return null
  return [uci.slice(0, 2) as Key, uci.slice(2, 4) as Key]
}

export function pvToSan(fen: string, pvUci: string[], maxPlies = 8): string[] {
  const chess = new Chess(fen)
  const out: string[] = []
  for (const uci of pvUci.slice(0, maxPlies)) {
    const from = uci.slice(0, 2)
    const to = uci.slice(2, 4)
    const promotion = uci.length > 4 ? uci[4] : undefined
    try {
      const move = chess.move({ from, to, promotion })
      if (!move) break
      out.push(move.san)
    } catch {
      break
    }
  }
  return out
}

export function getLegalDests(fen: string): Map<Key, Key[]> {
  const chess = new Chess(fen)
  const dests = new Map<Key, Key[]>()
  const moves = chess.moves({ verbose: true })
  for (const m of moves) {
    const from = m.from as Key
    const list = dests.get(from) ?? []
    list.push(m.to as Key)
    dests.set(from, list)
  }
  return dests
}

const PIECE_VALUES: Record<string, number> = { p: 1, n: 3, b: 3, r: 5, q: 9, k: 0 }

export function materialDiff(fen: string): { white: number; black: number } {
  const boardPart = fen.split(' ')[0] ?? ''
  let w = 0
  let b = 0
  for (const ch of boardPart) {
    const lower = ch.toLowerCase()
    const val = PIECE_VALUES[lower]
    if (!val) continue
    if (ch === lower) b += val
    else w += val
  }
  return { white: Math.max(0, w - b), black: Math.max(0, b - w) }
}

export function turnFromFen(fen: string): 'white' | 'black' {
  return fen.split(' ')[1] === 'b' ? 'black' : 'white'
}

export function squareToPercent(square: string, orientation: 'white' | 'black'): { left: number; top: number } {
  const file = square.charCodeAt(0) - 'a'.charCodeAt(0)
  const rank = parseInt(square[1] ?? '1', 10) - 1
  if (orientation === 'white') {
    return { left: (file + 0.88) * 12.5, top: (7 - rank + 0.12) * 12.5 }
  }
  return { left: (7 - file + 0.88) * 12.5, top: (rank + 0.12) * 12.5 }
}

export function formatNodes(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`
  if (n >= 1_000) return `${(n / 1_000).toFixed(0)}k`
  return String(n)
}

export function formatShortDate(iso: string | null): string {
  if (!iso) return ''
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10)
  return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: 'numeric' })
}

export function isValidPromotion(fen: string, from: string, to: string): boolean {
  const chess = new Chess(fen)
  const piece = chess.get(from as Square)
  if (!piece || piece.type !== 'p') return false
  return (piece.color === 'w' && to[1] === '8') || (piece.color === 'b' && to[1] === '1')
}
