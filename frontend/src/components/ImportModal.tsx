import { useState, type ChangeEvent } from 'react'
import { Chess } from 'chess.js'
import { importChessCom, importLichess, importPgn } from '../api'
import type { ImportResponse } from '../types'

interface ImportModalProps {
  defaultChessComUser: string
  defaultLichessUser: string
  onClose: () => void
  onImported: (result: ImportResponse) => void
  onOpenFen: (fen: string, target: 'deep' | 'spar') => void
}

type ImportTab = 'chesscom' | 'lichess' | 'pgn' | 'fen'

export function ImportModal({
  defaultChessComUser,
  defaultLichessUser,
  onClose,
  onImported,
  onOpenFen,
}: ImportModalProps) {
  const [tab, setTab] = useState<ImportTab>('chesscom')
  const [chessComUser, setChessComUser] = useState(defaultChessComUser || 'palaci0s')
  const [lichessUser, setLichessUser] = useState(defaultLichessUser || '')
  const [limit, setLimit] = useState(15)
  const [pgnText, setPgnText] = useState('')
  const [fenText, setFenText] = useState('')
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [status, setStatus] = useState<string | null>(null)

  const switchTab = (next: ImportTab) => {
    setTab(next)
    setError(null)
    setStatus(null)
  }

  const handleFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    if (!file) return
    const text = await file.text()
    setPgnText(text)
    setError(null)
  }

  const handleOpenFen = (target: 'deep' | 'spar') => {
    setError(null)
    try {
      const c = new Chess(fenText.trim())
      onOpenFen(c.fen(), target)
      onClose()
    } catch {
      setError('Invalid FEN string.')
    }
  }

  const handleSubmit = async () => {
    if (tab === 'fen') {
      handleOpenFen('deep')
      return
    }
    setLoading(true)
    setError(null)
    setStatus(null)
    try {
      let res: ImportResponse
      if (tab === 'chesscom') {
        res = await importChessCom(chessComUser.trim(), limit)
      } else if (tab === 'lichess') {
        res = await importLichess(lichessUser.trim(), limit)
      } else {
        res = await importPgn(pgnText)
      }
      setStatus(`Imported ${res.imported} new game${res.imported === 1 ? '' : 's'} (${res.skipped} already saved).`)
      onImported(res)
      if (res.games.length > 0) {
        setTimeout(onClose, 500)
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Import failed.')
    } finally {
      setLoading(false)
    }
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true" aria-labelledby="import-modal-title">
        <div className="modal-header">
          <h2 id="import-modal-title">Import or Open Position</h2>
          <button type="button" className="btn btn-subtle btn-icon" onClick={onClose} aria-label="Close">
            x
          </button>
        </div>

        <div className="modal-tabs">
          <button type="button" className={`panel-tab ${tab === 'chesscom' ? 'active' : ''}`} onClick={() => switchTab('chesscom')}>
            Chess.com
          </button>
          <button type="button" className={`panel-tab ${tab === 'lichess' ? 'active' : ''}`} onClick={() => switchTab('lichess')}>
            Lichess
          </button>
          <button type="button" className={`panel-tab ${tab === 'pgn' ? 'active' : ''}`} onClick={() => switchTab('pgn')}>
            PGN
          </button>
          <button type="button" className={`panel-tab ${tab === 'fen' ? 'active' : ''}`} onClick={() => switchTab('fen')}>
            FEN
          </button>
        </div>

        <div className="modal-body">
          {tab === 'chesscom' && (
            <>
              <div className="field">
                <label htmlFor="cc-user">Chess.com username</label>
                <input
                  id="cc-user"
                  value={chessComUser}
                  onChange={(e) => setChessComUser(e.target.value)}
                  placeholder="palaci0s"
                  autoFocus
                />
              </div>
              <div className="field">
                <label htmlFor="cc-limit">Recent games to sync</label>
                <select id="cc-limit" value={limit} onChange={(e) => setLimit(Number(e.target.value))}>
                  <option value={10}>10 games</option>
                  <option value={15}>15 games</option>
                  <option value={30}>30 games</option>
                  <option value={50}>50 games</option>
                </select>
              </div>
              <p className="hint-text">Pulls standard chess games with clocks via Chess.com PubAPI.</p>
            </>
          )}

          {tab === 'lichess' && (
            <>
              <div className="field">
                <label htmlFor="li-user">Lichess username</label>
                <input
                  id="li-user"
                  value={lichessUser}
                  onChange={(e) => setLichessUser(e.target.value)}
                  placeholder="username"
                  autoFocus
                />
              </div>
              <div className="field">
                <label htmlFor="li-limit">Recent games to sync</label>
                <select id="li-limit" value={limit} onChange={(e) => setLimit(Number(e.target.value))}>
                  <option value={10}>10 games</option>
                  <option value={15}>15 games</option>
                  <option value={30}>30 games</option>
                  <option value={50}>50 games</option>
                </select>
              </div>
              <p className="hint-text">Pulls standard games with clocks and opening tags from Lichess.</p>
            </>
          )}

          {tab === 'pgn' && (
            <>
              <div className="field">
                <label htmlFor="pgn-file">Load .pgn file</label>
                <input id="pgn-file" type="file" accept=".pgn,text/plain" onChange={handleFile} />
              </div>
              <div className="field">
                <label htmlFor="pgn-text">Or paste one or more PGNs</label>
                <textarea
                  id="pgn-text"
                  value={pgnText}
                  onChange={(e) => setPgnText(e.target.value)}
                  placeholder={'[Event "Casual"]\n\n1. e4 e5 2. Nf3 Nc6 *'}
                />
              </div>
            </>
          )}

          {tab === 'fen' && (
            <>
              <div className="field">
                <label htmlFor="fen-input">Paste FEN position</label>
                <input
                  id="fen-input"
                  className="mono"
                  value={fenText}
                  onChange={(e) => setFenText(e.target.value)}
                  placeholder="rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
                  autoFocus
                />
              </div>
              <p className="hint-text">Jump directly into MultiPV Deep Dive or play it out against Stockfish.</p>
            </>
          )}

          {error && <div className="alert-banner">{error}</div>}
          {status && <div className="alert-banner ok">{status}</div>}
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn-ghost" onClick={onClose}>
            Cancel
          </button>
          {tab === 'fen' ? (
            <>
              <button type="button" className="btn btn-ghost" disabled={!fenText.trim()} onClick={() => handleOpenFen('spar')}>
                Spar Position
              </button>
              <button type="button" className="btn btn-primary" disabled={!fenText.trim()} onClick={() => handleOpenFen('deep')}>
                Open in Deep Dive
              </button>
            </>
          ) : (
            <button
              type="button"
              className="btn btn-primary"
              disabled={loading || (tab === 'pgn' ? !pgnText.trim() : tab === 'chesscom' ? !chessComUser.trim() : !lichessUser.trim())}
              onClick={handleSubmit}
            >
              {loading ? 'Importing...' : tab === 'pgn' ? 'Import PGN' : 'Sync Games'}
            </button>
          )}
        </div>
      </div>
    </div>
  )
}
