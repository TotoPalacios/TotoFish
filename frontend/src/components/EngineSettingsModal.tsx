import { useState } from 'react'
import { installEngine, testLlmConnection, updateSettings } from '../api'
import type { AppSettings, EngineStatus } from '../types'

interface EngineSettingsModalProps {
  settings: AppSettings
  engine: EngineStatus | null
  boardTheme: 'slate' | 'graphite' | 'emerald'
  onBoardThemeChange: (theme: 'slate' | 'graphite' | 'emerald') => void
  onClose: () => void
  onSaved: (settings: AppSettings, engine?: EngineStatus) => void
}

type SettingsTab = 'engine' | 'llm' | 'sparring'

export function EngineSettingsModal({
  settings,
  engine,
  boardTheme,
  onBoardThemeChange,
  onClose,
  onSaved,
}: EngineSettingsModalProps) {
  const [tab, setTab] = useState<SettingsTab>('engine')
  const [form, setForm] = useState<AppSettings>({ ...settings, llm_api_key: '' })
  const [saving, setSaving] = useState(false)
  const [installing, setInstalling] = useState(false)
  const [testingLlm, setTestingLlm] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [message, setMessage] = useState<string | null>(null)

  const switchTab = (next: SettingsTab) => {
    setTab(next)
    setError(null)
    setMessage(null)
  }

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

  const handleTestLlm = async () => {
    setTestingLlm(true)
    setError(null)
    setMessage(null)
    try {
      const res = await testLlmConnection({
        llm_provider: form.llm_provider,
        llm_base_url: form.llm_base_url,
        llm_model: form.llm_model,
        llm_api_key: form.llm_api_key?.trim() || undefined,
      })
      setMessage(`Connected to ${res.provider} (${res.model}): "${res.reply}"`)
    } catch (err) {
      setError(err instanceof Error ? err.message : 'LLM test failed.')
    } finally {
      setTestingLlm(false)
    }
  }

  const handleSave = async () => {
    setSaving(true)
    setError(null)
    setMessage(null)
    try {
      const payload: Partial<AppSettings> = {
        stockfish_path: form.stockfish_path?.trim() || '',
        threads: Number(form.threads),
        review_workers: Number(form.review_workers),
        review_mode: form.review_mode,
        hash_mb: Number(form.hash_mb),
        review_depth: Number(form.review_depth),
        deep_depth: Number(form.deep_depth),
        deep_multipv: Number(form.deep_multipv),
        syzygy_path: form.syzygy_path?.trim() || '',
        llm_enabled: form.llm_enabled,
        llm_provider: form.llm_provider,
        llm_base_url: form.llm_base_url.trim(),
        llm_model: form.llm_model.trim(),
        llm_auto_key_moments: form.llm_auto_key_moments,
        sparring_elo: Number(form.sparring_elo),
        sparring_engine_cmd: form.sparring_engine_cmd?.trim() || '',
      }
      if (form.llm_api_key && form.llm_api_key.trim()) {
        payload.llm_api_key = form.llm_api_key.trim()
      }
      const saved = await updateSettings(payload)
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
          <h2 id="settings-modal-title">Settings</h2>
          <button type="button" className="btn btn-subtle btn-icon" onClick={onClose} aria-label="Close">
            x
          </button>
        </div>

        <div className="modal-tabs">
          <button type="button" className={`panel-tab ${tab === 'engine' ? 'active' : ''}`} onClick={() => switchTab('engine')}>
            Stockfish
          </button>
          <button type="button" className={`panel-tab ${tab === 'llm' ? 'active' : ''}`} onClick={() => switchTab('llm')}>
            Coach LLM
          </button>
          <button type="button" className={`panel-tab ${tab === 'sparring' ? 'active' : ''}`} onClick={() => switchTab('sparring')}>
            Sparring
          </button>
        </div>

        <div className="modal-body">
          {tab === 'engine' && (
            <>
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
                <label htmlFor="sf-path">Stockfish binary path (blank = auto-detect)</label>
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
                  <label htmlFor="sf-mode">Default review speed</label>
                  <select
                    id="sf-mode"
                    value={form.review_mode}
                    onChange={(e) =>
                      setForm({ ...form, review_mode: e.target.value as AppSettings['review_mode'] })
                    }
                  >
                    <option value="ultra">Ultra (d16, 25k nodes)</option>
                    <option value="fast">Fast (d18, 50k nodes)</option>
                    <option value="strong">Strong (d22, 180k nodes)</option>
                    <option value="exact">Exact (uncapped depth)</option>
                  </select>
                </div>
                <div className="field">
                  <label htmlFor="sf-workers">Review workers (0 = auto)</label>
                  <input
                    id="sf-workers"
                    type="number"
                    min={0}
                    max={32}
                    value={form.review_workers}
                    onChange={(e) => setForm({ ...form, review_workers: Number(e.target.value) })}
                  />
                </div>
              </div>

              <div className="field-grid">
                <div className="field">
                  <label htmlFor="sf-rdepth">Exact review depth</label>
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
                  <label htmlFor="sf-syzygy">Syzygy path (optional)</label>
                  <input
                    id="sf-syzygy"
                    value={form.syzygy_path || ''}
                    onChange={(e) => setForm({ ...form, syzygy_path: e.target.value })}
                    placeholder="Optional folder path"
                  />
                </div>
              </div>

              <div className="field">
                <label htmlFor="board-theme">Board theme</label>
                <select
                  id="board-theme"
                  value={boardTheme}
                  onChange={(e) => onBoardThemeChange(e.target.value as 'slate' | 'graphite' | 'emerald')}
                >
                  <option value="slate">Slate (default)</option>
                  <option value="graphite">Graphite</option>
                  <option value="emerald">Emerald</option>
                </select>
              </div>
            </>
          )}

          {tab === 'llm' && (
            <>
              <p className="hint-text">
                Optional narrator layered over Stockfish PVs and deterministic explanations. Falls back cleanly if unreachable.
              </p>
              <div className="toggle-row">
                <label htmlFor="llm-enabled">Enable Coach LLM phrasing</label>
                <input
                  id="llm-enabled"
                  type="checkbox"
                  checked={form.llm_enabled}
                  onChange={(e) => setForm({ ...form, llm_enabled: e.target.checked })}
                />
              </div>
              <div className="field-grid">
                <div className="field">
                  <label htmlFor="llm-provider">Provider</label>
                  <select
                    id="llm-provider"
                    value={form.llm_provider}
                    onChange={(e) => {
                      const next = e.target.value as 'ollama' | 'openai'
                      setForm({
                        ...form,
                        llm_provider: next,
                        llm_base_url:
                          next === 'ollama' ? 'http://127.0.0.1:11434' : 'https://api.openai.com/v1',
                      })
                    }}
                  >
                    <option value="ollama">Ollama (local)</option>
                    <option value="openai">OpenAI-compatible API</option>
                  </select>
                </div>
                <div className="field">
                  <label htmlFor="llm-model">Model</label>
                  <input
                    id="llm-model"
                    value={form.llm_model}
                    onChange={(e) => setForm({ ...form, llm_model: e.target.value })}
                    placeholder="llama3.2:3b or gpt-4o-mini"
                  />
                </div>
              </div>
              <div className="field">
                <label htmlFor="llm-url">Base URL</label>
                <input
                  id="llm-url"
                  value={form.llm_base_url}
                  onChange={(e) => setForm({ ...form, llm_base_url: e.target.value })}
                  placeholder="http://127.0.0.1:11434"
                />
              </div>
              {form.llm_provider === 'openai' && (
                <div className="field">
                  <label htmlFor="llm-key">
                    API Key {settings.llm_api_key_set ? '(saved - enter to replace)' : '(or use TOTOFISH_LLM_API_KEY)'}
                  </label>
                  <input
                    id="llm-key"
                    type="password"
                    value={form.llm_api_key || ''}
                    onChange={(e) => setForm({ ...form, llm_api_key: e.target.value })}
                    placeholder={settings.llm_api_key_set ? 'Saved locally' : 'sk-...'}
                  />
                </div>
              )}
              <div className="toggle-row">
                <label htmlFor="llm-auto">Auto-rephrase top 5 key moments after review</label>
                <input
                  id="llm-auto"
                  type="checkbox"
                  checked={form.llm_auto_key_moments}
                  onChange={(e) => setForm({ ...form, llm_auto_key_moments: e.target.checked })}
                />
              </div>
              <div>
                <button
                  type="button"
                  className="btn btn-ghost"
                  disabled={testingLlm}
                  onClick={handleTestLlm}
                >
                  {testingLlm ? 'Testing...' : 'Test Connection'}
                </button>
              </div>
            </>
          )}

          {tab === 'sparring' && (
            <>
              <div className="field">
                <label htmlFor="sp-elo">Default sparring Elo (Stockfish UCI_Elo: {form.sparring_elo})</label>
                <input
                  id="sp-elo"
                  type="range"
                  min={1320}
                  max={2800}
                  step={10}
                  value={form.sparring_elo}
                  onChange={(e) => setForm({ ...form, sparring_elo: Number(e.target.value) })}
                />
              </div>
              <div className="field">
                <label htmlFor="sp-cmd">Optional custom UCI engine command (e.g. Maia via lc0)</label>
                <input
                  id="sp-cmd"
                  value={form.sparring_engine_cmd || ''}
                  onChange={(e) => setForm({ ...form, sparring_engine_cmd: e.target.value })}
                  placeholder='"C:\tools\lc0\lc0.exe" --weights="C:\models\maia-1500.pb.gz"'
                />
              </div>
              <p className="hint-text">
                Sparring runs on a separate engine process so UCI_LimitStrength never changes your game reviews or Deep Dive lines.
              </p>
            </>
          )}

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
