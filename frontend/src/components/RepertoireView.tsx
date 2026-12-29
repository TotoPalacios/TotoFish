import { useCallback, useEffect, useMemo, useState } from 'react'
import { Chess } from 'chess.js'
import type { Key } from 'chessground/types'
import {
  addRepertoireMove,
  createRepertoire,
  deleteRepertoire,
  deleteRepertoireMove,
  exportRepertoirePgnUrl,
  getRepertoire,
  importRepertoirePgn,
  listDueRepertoireNodes,
  listRepertoires,
  reviewRepertoireNode,
} from '../api'
import { ChessBoardPanel } from './ChessBoardPanel'
import { ExplorerPanel } from './ExplorerPanel'
import type { RepertoireNode, RepertoireSummary } from '../types'
import { STARTING_FEN, isValidPromotion, splitUci, turnFromFen } from '../utils/chess'
import { playCorrect, playMoveBySan, playWrong } from '../utils/sound'

function fenKey(fen: string): string {
  return fen.split(' ').slice(0, 4).join(' ')
}

export function RepertoireView() {
  const [reps, setReps] = useState<RepertoireSummary[]>([])
  const [selectedId, setSelectedId] = useState<number | null>(null)
  const [activeRep, setActiveRep] = useState<RepertoireSummary | null>(null)
  const [nodes, setNodes] = useState<RepertoireNode[]>([])
  const [mode, setMode] = useState<'build' | 'train'>('build')

  // new repertoire inline form
  const [showNew, setShowNew] = useState(false)
  const [newName, setNewName] = useState('')
  const [newColor, setNewColor] = useState<'white' | 'black'>('white')
  const [newRootFen, setNewRootFen] = useState('')

  // PGN import box
  const [showImport, setShowImport] = useState(false)
  const [importText, setImportText] = useState('')
  const [banner, setBanner] = useState<{ kind: 'neutral' | 'ok' | 'bad'; text: string } | null>(null)

  // build navigation history
  const [history, setHistory] = useState<Array<{ fen: string; lastMove: [Key, Key] | null }>>([
    { fen: STARTING_FEN, lastMove: null },
  ])
  const [histIdx, setHistIdx] = useState(0)
  const [commentDraft, setCommentDraft] = useState('')

  // train SRS state
  const [dueQueue, setDueQueue] = useState<RepertoireNode[]>([])
  const [trainIdx, setTrainIdx] = useState(0)
  const [trainAnswered, setTrainAnswered] = useState<'idle' | 'correct' | 'wrong'>('idle')
  const [trainStats, setTrainStats] = useState({ practiced: 0, correct: 0, wrong: 0 })

  const refreshReps = useCallback(async (pickId?: number) => {
    try {
      const res = await listRepertoires()
      setReps(res.repertoires)
      const target = pickId ?? (res.repertoires[0]?.id ?? null)
      if (target && !selectedId) setSelectedId(target)
      else if (pickId) setSelectedId(pickId)
    } catch (err) {
      setBanner({ kind: 'bad', text: err instanceof Error ? err.message : 'Failed to load repertoires.' })
    }
  }, [selectedId])

  const loadRep = useCallback(async (repId: number) => {
    try {
      const res = await getRepertoire(repId)
      setActiveRep(res.repertoire)
      setNodes(res.nodes)
      setHistory([{ fen: res.repertoire.root_fen, lastMove: null }])
      setHistIdx(0)
      const due = await listDueRepertoireNodes(repId)
      setDueQueue(due.nodes)
      setTrainIdx(0)
      setTrainAnswered('idle')
      setTrainStats({ practiced: 0, correct: 0, wrong: 0 })
    } catch (err) {
      setBanner({ kind: 'bad', text: err instanceof Error ? err.message : 'Could not load repertoire.' })
    }
  }, [])

  useEffect(() => {
    void refreshReps()
    // load list once on mount
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  useEffect(() => {
    if (selectedId) void loadRep(selectedId)
  }, [selectedId, loadRep])

  const buildFen = history[histIdx]?.fen || activeRep?.root_fen || STARTING_FEN
  const buildLastMove = history[histIdx]?.lastMove || null
  const currentKey = fenKey(buildFen)

  const childrenHere = useMemo(
    () => nodes.filter((n) => n.fen_key === currentKey),
    [nodes, currentKey],
  )

  const activeTrainNode = mode === 'train' ? dueQueue[trainIdx] ?? null : null

  const handleRate = useCallback(
    async (rating: 1 | 2 | 3 | 4) => {
      if (!activeRep || !activeTrainNode) return
      try {
        const res = await reviewRepertoireNode(activeRep.id, activeTrainNode.id, rating)
        setActiveRep(res.repertoire)
        setReps((prev) => prev.map((r) => (r.id === res.repertoire.id ? res.repertoire : r)))
        setNodes((prev) => prev.map((n) => (n.id === res.node.id ? res.node : n)))
        setTrainAnswered('idle')
        if (trainIdx + 1 < dueQueue.length) {
          setTrainIdx((i) => i + 1)
          setBanner(null)
        } else {
          setDueQueue([])
          setTrainIdx(0)
          setBanner({ kind: 'ok', text: 'All due repertoire lines reviewed for now.' })
        }
      } catch (err) {
        setBanner({ kind: 'bad', text: err instanceof Error ? err.message : 'Could not save review.' })
      }
    },
    [activeRep, activeTrainNode, trainIdx, dueQueue.length],
  )

  useEffect(() => {
    if (mode !== 'train' || trainAnswered === 'idle') return
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null
      if (target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName)) return
      if (['1', '2', '3', '4'].includes(e.key)) {
        e.preventDefault()
        void handleRate(Number(e.key) as 1 | 2 | 3 | 4)
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [mode, trainAnswered, handleRate])

  const handleCreate = async () => {
    if (!newName.trim()) return
    try {
      const res = await createRepertoire({
        name: newName.trim(),
        color: newColor,
        root_fen: newRootFen.trim() || undefined,
      })
      setNewName('')
      setNewRootFen('')
      setShowNew(false)
      setBanner({ kind: 'ok', text: `Created ${res.repertoire.name}.` })
      await refreshReps(res.repertoire.id)
    } catch (err) {
      setBanner({ kind: 'bad', text: err instanceof Error ? err.message : 'Could not create repertoire.' })
    }
  }

  const handleDeleteRep = async () => {
    if (!activeRep) return
    try {
      await deleteRepertoire(activeRep.id)
      const res = await listRepertoires()
      setReps(res.repertoires)
      const nextId = res.repertoires[0]?.id ?? null
      setSelectedId(nextId)
      if (!nextId) {
        setActiveRep(null)
        setNodes([])
      }
    } catch (err) {
      setBanner({ kind: 'bad', text: err instanceof Error ? err.message : 'Delete failed.' })
    }
  }

  const handleImportPgn = async () => {
    if (!activeRep || !importText.trim()) return
    try {
      const res = await importRepertoirePgn(activeRep.id, importText)
      setImportText('')
      setShowImport(false)
      setBanner({
        kind: 'ok',
        text: `Imported ${res.added} new position move(s) from ${res.games} game(s).`,
      })
      await loadRep(activeRep.id)
    } catch (err) {
      setBanner({ kind: 'bad', text: err instanceof Error ? err.message : 'PGN import failed.' })
    }
  }

  const pushAndAddMove = async (from: string, to: string, promo?: string) => {
    if (!activeRep) return
    const chess = new Chess(buildFen)
    const promotion = promo ?? (isValidPromotion(buildFen, from, to) ? 'q' : undefined)
    let move
    try {
      move = chess.move({ from, to, promotion })
    } catch {
      return
    }
    if (!move) return
    const uci = `${from}${to}${promotion || ''}`
    const nextFen = chess.fen()
    playMoveBySan(move.san)
    try {
      const res = await addRepertoireMove(activeRep.id, {
        fen: buildFen,
        move_uci: uci,
        comment: commentDraft.trim(),
      })
      setCommentDraft('')
      setActiveRep(res.repertoire)
      setReps((prev) => prev.map((r) => (r.id === res.repertoire.id ? res.repertoire : r)))
      setNodes((prev) => {
        const exists = prev.some((n) => n.id === res.node.id)
        return exists ? prev.map((n) => (n.id === res.node.id ? res.node : n)) : [...prev, res.node]
      })
      const nextHist = [...history.slice(0, histIdx + 1), { fen: nextFen, lastMove: splitUci(uci) }]
      setHistory(nextHist)
      setHistIdx(nextHist.length - 1)
    } catch (err) {
      setBanner({ kind: 'bad', text: err instanceof Error ? err.message : 'Could not save move.' })
    }
  }

  const handleBoardMove = (from: string, to: string) => {
    if (mode === 'build') {
      void pushAndAddMove(from, to)
      return
    }
    if (!activeTrainNode || trainAnswered !== 'idle') return
    const promo = isValidPromotion(activeTrainNode.fen, from, to) ? 'q' : undefined
    const playedUci = `${from}${to}${promo || ''}`
    if (playedUci === activeTrainNode.move_uci || `${from}${to}` === activeTrainNode.move_uci.slice(0, 4)) {
      playCorrect()
      setTrainAnswered('correct')
      setTrainStats((s) => ({ practiced: s.practiced + 1, correct: s.correct + 1, wrong: s.wrong }))
      setBanner({ kind: 'ok', text: `Correct: ${activeTrainNode.move_san}. Rate recall (1-4).` })
    } else {
      playWrong()
      setTrainAnswered('wrong')
      setTrainStats((s) => ({ practiced: s.practiced + 1, correct: s.correct, wrong: s.wrong + 1 }))
      setBanner({
        kind: 'bad',
        text: `Expected ${activeTrainNode.move_san}. Rate recall (1-4) to schedule it.`,
      })
    }
  }

  const handleDeleteNode = async (nodeId: number) => {
    if (!activeRep) return
    try {
      const res = await deleteRepertoireMove(activeRep.id, nodeId)
      setNodes((prev) => prev.filter((n) => n.id !== nodeId))
      setActiveRep(res.repertoire)
    } catch {
      // ignore
    }
  }

  const displayFen = mode === 'train' && activeTrainNode ? activeTrainNode.fen : buildFen
  const displayLastMove = mode === 'train' ? null : buildLastMove
  const trainAcc =
    trainStats.practiced > 0 ? Math.round((trainStats.correct / trainStats.practiced) * 100) : 0

  return (
    <div className="drills-shell">
      <div className="subtab-bar" style={{ justifyContent: 'space-between' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <select
            className="select-compact"
            value={selectedId ?? ''}
            onChange={(e) => setSelectedId(e.target.value ? Number(e.target.value) : null)}
            aria-label="Active repertoire"
          >
            <option value="">Select repertoire...</option>
            {reps.map((r) => (
              <option key={r.id} value={r.id}>
                {r.name} ({r.color}, {r.due_count} due)
              </option>
            ))}
          </select>
          <button type="button" className="btn btn-ghost" style={{ height: 26 }} onClick={() => setShowNew((v) => !v)}>
            + New
          </button>
          {activeRep && (
            <>
              <button
                type="button"
                className={`panel-tab ${mode === 'build' ? 'active' : ''}`}
                onClick={() => setMode('build')}
              >
                Build
              </button>
              <button
                type="button"
                className={`panel-tab ${mode === 'train' ? 'active' : ''}`}
                onClick={() => {
                  setMode('train')
                  void listDueRepertoireNodes(activeRep.id).then((d) => {
                    setDueQueue(d.nodes)
                    setTrainIdx(0)
                    setTrainAnswered('idle')
                  })
                }}
              >
                Train ({activeRep.due_count} due)
              </button>
            </>
          )}
        </div>

        {activeRep && (
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <button type="button" className="btn btn-ghost" style={{ height: 26, fontSize: 11.5 }} onClick={() => setShowImport((v) => !v)}>
              Import PGN
            </button>
            <a
              className="btn btn-ghost"
              style={{ height: 26, fontSize: 11.5, textDecoration: 'none' }}
              href={exportRepertoirePgnUrl(activeRep.id)}
            >
              Export PGN
            </a>
            <button type="button" className="btn btn-subtle" style={{ height: 26, fontSize: 11.5 }} onClick={() => void handleDeleteRep()}>
              Delete
            </button>
          </div>
        )}
      </div>

      {showNew && (
        <div className="diag-toolbar" style={{ margin: '10px 18px 0' }}>
          <div className="diag-filters">
            <input
              className="search-input"
              style={{ width: 190 }}
              placeholder="Repertoire name (e.g. Caro-Kann)"
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
            />
            <select
              className="select-compact"
              value={newColor}
              onChange={(e) => setNewColor(e.target.value as 'white' | 'black')}
            >
              <option value="white">White</option>
              <option value="black">Black</option>
            </select>
            <input
              className="search-input"
              style={{ width: 220 }}
              placeholder="Optional start FEN"
              value={newRootFen}
              onChange={(e) => setNewRootFen(e.target.value)}
            />
          </div>
          <div className="diag-filters">
            <button type="button" className="btn btn-ghost" onClick={() => setShowNew(false)}>
              Cancel
            </button>
            <button type="button" className="btn btn-primary" disabled={!newName.trim()} onClick={() => void handleCreate()}>
              Create
            </button>
          </div>
        </div>
      )}

      {showImport && activeRep && (
        <div className="diag-toolbar" style={{ margin: '10px 18px 0', flexDirection: 'column', alignItems: 'stretch' }}>
          <textarea
            className="search-input"
            style={{ minHeight: 78, padding: 8, fontFamily: 'var(--font-mono)' }}
            placeholder="Paste PGN with mainlines and variations..."
            value={importText}
            onChange={(e) => setImportText(e.target.value)}
          />
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 6 }}>
            <button type="button" className="btn btn-ghost" onClick={() => setShowImport(false)}>
              Cancel
            </button>
            <button type="button" className="btn btn-primary" disabled={!importText.trim()} onClick={() => void handleImportPgn()}>
              Import Lines
            </button>
          </div>
        </div>
      )}

      <div className="drills-grid">
        <ChessBoardPanel
          fen={displayFen}
          lastMove={displayLastMove}
          arrows={
            mode === 'train' && trainAnswered === 'wrong' && activeTrainNode
              ? (() => {
                  const p = splitUci(activeTrainNode.move_uci)
                  return p ? [{ orig: p[0], dest: p[1], brush: 'green' }] : []
                })()
              : []
          }
          orientation={activeRep?.color || 'white'}
          evalCp={null}
          evalMate={null}
          gradeBadge={null}
          whitePlayer={{
            name: !activeRep ? 'White' : activeRep.color === 'white' ? activeRep.name : 'Opponent',
            elo: null,
            clock: null,
            accuracy: null,
            color: 'white',
          }}
          blackPlayer={{
            name: !activeRep ? 'Black' : activeRep.color === 'black' ? activeRep.name : 'Opponent',
            elo: null,
            clock: null,
            accuracy: null,
            color: 'black',
          }}
          isExploring={false}
          canPrev={mode === 'build' && histIdx > 0}
          canNext={mode === 'build' && histIdx < history.length - 1}
          onUserMove={handleBoardMove}
          onFirst={() => setHistIdx(0)}
          onPrev={() => setHistIdx((i) => Math.max(0, i - 1))}
          onNext={() => setHistIdx((i) => Math.min(history.length - 1, i + 1))}
          onLast={() => setHistIdx(history.length - 1)}
          onFlip={() => {}}
          onExitVariation={() => {}}
        />

        <aside className="analysis-panel">
          <div className="panel-body">
            {!activeRep ? (
              <div className="empty-state" style={{ marginTop: 24 }}>
                <h3>Opening Repertoires</h3>
                <p>
                  Create a White or Black repertoire, import PGN variations or add moves from the explorer, and drill due lines with spaced repetition.
                </p>
                <button type="button" className="btn btn-primary" onClick={() => setShowNew(true)}>
                  Create Repertoire
                </button>
              </div>
            ) : mode === 'build' ? (
              <>
                <div className="summary-section">
                  <h4>Prepared moves here ({childrenHere.length})</h4>
                  {banner && (
                    <div className={`drill-status ${banner.kind === 'ok' ? 'ok' : banner.kind === 'bad' ? 'bad' : ''}`}>
                      {banner.text}
                    </div>
                  )}
                  <input
                    className="search-input"
                    placeholder="Optional note for next added move..."
                    value={commentDraft}
                    onChange={(e) => setCommentDraft(e.target.value)}
                  />
                  {childrenHere.length === 0 ? (
                    <p className="hint-text">Play a move on the board or click a candidate below to add it.</p>
                  ) : (
                    childrenHere.map((n) => (
                      <div key={n.id} className="diag-row-item">
                        <button
                          type="button"
                          style={{ flex: 1, textAlign: 'left', display: 'flex', flexDirection: 'column', gap: 2 }}
                          onClick={() => {
                            const nextHist = [
                              ...history.slice(0, histIdx + 1),
                              { fen: n.next_fen, lastMove: splitUci(n.move_uci) },
                            ]
                            setHistory(nextHist)
                            setHistIdx(nextHist.length - 1)
                          }}
                        >
                          <span className="mono" style={{ fontWeight: 600, fontSize: 12.5 }}>
                            {n.move_san}
                          </span>
                          {n.comment && <span className="hint-text">{n.comment}</span>}
                        </button>
                        <button
                          type="button"
                          className="btn-subtle"
                          style={{ fontSize: 11 }}
                          onClick={() => void handleDeleteNode(n.id)}
                          title="Remove move"
                        >
                          x
                        </button>
                      </div>
                    ))
                  )}
                </div>

                <div className="summary-section" style={{ borderBottom: 'none' }}>
                  <h4>Explorer (click move to add)</h4>
                  <ExplorerPanel
                    fen={buildFen}
                    actionHint="Click to add to repertoire"
                    onSelectMove={(m) => {
                      const u = m.uci
                      void pushAndAddMove(u.slice(0, 2), u.slice(2, 4), u.length > 4 ? u[4] : undefined)
                    }}
                  />
                </div>
              </>
            ) : (
              <div className="summary-section" style={{ borderBottom: 'none' }}>
                <h4>Spaced repetition session</h4>
                <div className="telemetry-strip">
                  <span>Practiced: {trainStats.practiced}</span>
                  <span>
                    {trainStats.correct} ok / {trainStats.wrong} miss ({trainAcc}%)
                  </span>
                </div>
                {dueQueue.length > 0 && (
                  <div className="progress-track">
                    <div
                      className="progress-fill"
                      style={{ width: `${(trainIdx / Math.max(1, dueQueue.length)) * 100}%` }}
                    />
                  </div>
                )}

                {banner && (
                  <div className={`drill-status ${banner.kind === 'ok' ? 'ok' : banner.kind === 'bad' ? 'bad' : ''}`}>
                    {banner.text}
                  </div>
                )}

                {activeTrainNode ? (
                  <>
                    <div className="drill-status">
                      {trainAnswered === 'idle'
                        ? `Play the prepared move for ${turnFromFen(activeTrainNode.fen)}.`
                        : activeTrainNode.comment || `Prepared move: ${activeTrainNode.move_san}`}
                    </div>
                    {trainAnswered !== 'idle' && (
                      <div className="srs-rating-grid">
                        <button type="button" className="srs-btn again" onClick={() => void handleRate(1)}>
                          <span>1</span>
                          <span>Again</span>
                        </button>
                        <button type="button" className="srs-btn hard" onClick={() => void handleRate(2)}>
                          <span>2</span>
                          <span>Hard</span>
                        </button>
                        <button type="button" className="srs-btn good" onClick={() => void handleRate(3)}>
                          <span>3</span>
                          <span>Good</span>
                        </button>
                        <button type="button" className="srs-btn easy" onClick={() => void handleRate(4)}>
                          <span>4</span>
                          <span>Easy</span>
                        </button>
                      </div>
                    )}
                  </>
                ) : (
                  <div className="empty-state">
                    <h3>Queue clear</h3>
                    <p>All moves in this repertoire are scheduled ahead. Add more lines in Build mode.</p>
                  </div>
                )}
              </div>
            )}
          </div>
        </aside>
      </div>
    </div>
  )
}
