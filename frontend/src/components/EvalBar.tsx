import { evalToWhiteWinPct, formatEval } from '../utils/chess'

interface EvalBarProps {
  cp: number | null
  mate: number | null
  flipped: boolean
}

export function EvalBar({ cp, mate, flipped }: EvalBarProps) {
  const whitePct = evalToWhiteWinPct(cp, mate)
  const blackPct = 100 - whitePct
  const label = formatEval(cp, mate)
  const whiteLeading = whitePct >= 50

  return (
    <div className="eval-bar" aria-label={`Evaluation ${label}`}>
      {flipped ? (
        <>
          <div className="eval-bar-white" style={{ height: `${whitePct}%` }} />
          <div className="eval-bar-black" style={{ height: `${blackPct}%` }} />
        </>
      ) : (
        <>
          <div className="eval-bar-black" style={{ height: `${blackPct}%` }} />
          <div className="eval-bar-white" style={{ height: `${whitePct}%` }} />
        </>
      )}
      <span
        className={`eval-bar-label ${whiteLeading ? (flipped ? 'top' : 'bottom') : flipped ? 'bottom' : 'top'}`}
        style={
          whiteLeading
            ? { color: '#0d1117' }
            : { color: '#dce3ea' }
        }
      >
        {label}
      </span>
    </div>
  )
}
