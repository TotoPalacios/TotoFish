import { useState } from 'react'
import { installEngine, updateSettings } from '../api'
import type { AppSettings, EngineStatus } from '../types'

interface EngineSettingsModalProps {
  settings: AppSettings
  engine: EngineStatus | null
  onClose: () => void
  onSaved: (settings: AppSettings, engine?: EngineStatus) => void
}

export function EngineSettingsModal({
  settings,
  engine,
  onClose,
  onSaved,
}: EngineSettingsModalProps) {
  const [form, setForm] = useState<AppSettings>({ ...settings })
  const [saving, setSaving] = useState(false)
  const [installing, setInstalling] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [message, setMessage] = useState<string | null>(null)

  const handleInstall = async () => {
    setInstalling(true)
    setError(null)
    setMessage('Downloading the latest native Stockfish release...')
    try {
      const status = await installEngine()
      const updated = { ...form, stockfish_path: status.path }
      setForm(updated)
      setMessage(`Installed ${status.name || 'Stockfish'}.`)
      onSaved(updated, status)
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Stockfish install failed.')
      setMessage(null)
    } finally {
      setInstalling(false)
    }
  }

  const handleSave = async () => {
    setSaving(true)
    setError(null)
    setMessage(null)
    try {
      const saved = await updateSettings({
        stockfish_path: form.stockfish_path?.trim() || '',
        threads: Number(form.threads),
        hash_mb: Number(form.hash_mb),
        review_depth: Number(form.review_depth),
        deep_depth: Number(form.deep_depth),
        deep_multipv: Number(form.deep_multipv),
        syzygy_path: form.syzygy_path?.trim() || '',
      })
      onSaved(saved)
      onClose()
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to save settings.')
    } finally {
      setSaving(false)
    }
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true" aria-labelledby="settings-modal-title">
        <div className="modal-header">
          <h2 id="settings-modal-title">Engine Settings</h2>
          <button type="button" className="btn btn-subtle btn-icon" onClick={onClose} aria-label="Close">
            x
          </button>
        </div>

        <div className="modal-body">
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10 }}>
            <div>
              <div style={{ fontSize: 12.5, fontWeight: 600 }}>
                {engine?.available ? engine.name : 'Stockfish not detected'}
              </div>
              <div className="hint-text">
                {engine?.available ? engine.path : engine?.error || 'Download the official binary or enter a custom path.'}
              </div>
            </div>
            <button type="button" className="btn btn-ghost" disabled={installing} onClick={handleInstall}>
              {installing ? 'Downloading...' : engine?.available ? 'Update' : 'Download'}
            </button>
          </div>

          <div className="field">
            <label htmlFor="sf-path">Stockfish binary path (leave blank for auto-detect)</label>
            <input
              id="sf-path"
              value={form.stockfish_path || ''}
              onChange={(e) => setForm({ ...form, stockfish_path: e.target.value })}
              placeholder="C:\tools\stockfish\stockfish.exe or /usr/local/bin/stockfish"
            />
          </div>

          <div className="field-grid">
            <div className="field">
              <label htmlFor="sf-threads">Threads</label>
              <input
                id="sf-threads"
                type="number"
                min={1}
                max={128}
                value={form.threads}
                onChange={(e) => setForm({ ...form, threads: Number(e.target.value) })}
              />
            </div>
            <div className="field">
              <label htmlFor="sf-hash">Hash (MB)</label>
              <input
                id="sf-hash"
                type="number"
                min={16}
                max={65536}
                step={32}
                value={form.hash_mb}
                onChange={(e) => setForm({ ...form, hash_mb: Number(e.target.value) })}
              />
            </div>
          </div>

          <div className="field-grid">
            <div className="field">
              <label htmlFor="sf-rdepth">Default review depth</label>
              <input
                id="sf-rdepth"
                type="number"
                min={6}
                max={36}
                value={form.review_depth}
                onChange={(e) => setForm({ ...form, review_depth: Number(e.target.value) })}
              />
            </div>
            <div className="field">
              <label htmlFor="sf-ddepth">Deep dive depth</label>
              <input
                id="sf-ddepth"
                type="number"
                min={10}
                max={50}
                value={form.deep_depth}
                onChange={(e) => setForm({ ...form, deep_depth: Number(e.target.value) })}
              />
            </div>
          </div>

          <div className="field-grid">
            <div className="field">
              <label htmlFor="sf-mpv">Deep dive MultiPV lines</label>
              <select
                id="sf-mpv"
                value={form.deep_multipv}
                onChange={(e) => setForm({ ...form, deep_multipv: Number(e.target.value) })}
              >
                {[1, 2, 3, 4, 5].map((n) => (
                  <option key={n} value={n}>
                    {n}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor="sf-syzygy">Syzygy tablebase path (optional)</label>
              <input
                id="sf-syzygy"
                value={form.syzygy_path || ''}
                onChange={(e) => setForm({ ...form, syzygy_path: e.target.value })}
                placeholder="Optional folder path"
              />
            </div>
          </div>

          {error && <div className="alert-banner">{error}</div>}
          {message && <div className="alert-banner ok">{message}</div>}
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn-ghost" onClick={onClose}>
            Cancel
          </button>
          <button type="button" className="btn btn-primary" disabled={saving || installing} onClick={handleSave}>
            {saving ? 'Saving...' : 'Save Settings'}
          </button>
        </div>
      </div>
    </div>
  )
}
