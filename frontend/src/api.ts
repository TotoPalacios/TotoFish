import type {
  AppSettings,
  BatchReviewStatus,
  DeepDiveSnapshot,
  DiagnosticsResponse,
  DrillItem,
  EngineStatus,
  GameDetailResponse,
  GameReview,
  HealthResponse,
  ImportResponse,
  ReviewProgress,
  SparringMoveResponse,
  WoodpeckerCycle,
} from './types'

async function jsonRequest<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, init)
  if (!resp.ok) {
    let message = `Request failed (${resp.status})`
    try {
      const err = await resp.json()
      if (err?.detail) message = String(err.detail)
    } catch {
      // keep status fallback
    }
    throw new Error(message)
  }
  return resp.json() as Promise<T>
}

export function fetchHealth(): Promise<HealthResponse> {
  return jsonRequest('/api/health')
}

export function fetchSettings(): Promise<AppSettings> {
  return jsonRequest('/api/settings')
}

export function updateSettings(updates: Partial<AppSettings>): Promise<AppSettings> {
  return jsonRequest('/api/settings', {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(updates),
  })
}

export function testLlmConnection(payload: {
  llm_provider?: string
  llm_base_url?: string
  llm_model?: string
  llm_api_key?: string
}): Promise<{ ok: boolean; provider: string; model: string; reply: string }> {
  return jsonRequest('/api/settings/test-llm', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  })
}

export function installEngine(): Promise<EngineStatus> {
  return jsonRequest('/api/engine/install', { method: 'POST' })
}

export async function listGames(source = 'all', q = '') {
  const params = new URLSearchParams()
  if (source && source !== 'all') params.set('source', source)
  if (q.trim()) params.set('q', q.trim())
  const data = await jsonRequest<{ games: import('./types').GameSummary[] }>(
    `/api/games?${params.toString()}`,
  )
  return data.games
}

export function getGameDetail(id: number): Promise<GameDetailResponse> {
  return jsonRequest(`/api/games/${id}`)
}

export function deleteGame(id: number): Promise<{ deleted: boolean }> {
  return jsonRequest(`/api/games/${id}`, { method: 'DELETE' })
}

export function importPgn(pgn: string): Promise<ImportResponse> {
  return jsonRequest('/api/import/pgn', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ pgn }),
  })
}

export function importChessCom(username: string, limit: number): Promise<ImportResponse> {
  return jsonRequest('/api/import/chesscom', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ username, limit }),
  })
}

export function importLichess(username: string, limit: number): Promise<ImportResponse> {
  return jsonRequest('/api/import/lichess', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ username, limit }),
  })
}

export function narrateMove(
  gameId: number,
  ply: number,
): Promise<{ ply: number; headline: string; explanation: string }> {
  return jsonRequest(`/api/games/${gameId}/moves/${ply}/narrate`, {
    method: 'POST',
  })
}

// pillar 3: diagnostics & batch review
export function fetchDiagnostics(params: {
  player?: string
  time_class?: string
  color?: string
}): Promise<DiagnosticsResponse> {
  const q = new URLSearchParams()
  if (params.player) q.set('player', params.player)
  if (params.time_class && params.time_class !== 'all') q.set('time_class', params.time_class)
  if (params.color && params.color !== 'all') q.set('color', params.color)
  return jsonRequest(`/api/diagnostics?${q.toString()}`)
}

export function startBatchReview(payload: {
  depth?: number
  mode?: import('./types').ReviewMode
  limit: number
  player?: string
  source?: string
}): Promise<BatchReviewStatus> {
  return jsonRequest('/api/batch-review/start', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ...payload, auto_drills: true }),
  })
}

export function fetchBatchStatus(): Promise<BatchReviewStatus> {
  return jsonRequest('/api/batch-review/status')
}

export function cancelBatchReview(): Promise<BatchReviewStatus> {
  return jsonRequest('/api/batch-review/cancel', { method: 'POST' })
}

// pillar 4: drills, woodpecker & sparring
export function generateDrills(player?: string): Promise<{
  scanned_games: number
  created: number
  total_drills: number
}> {
  return jsonRequest('/api/drills/generate', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ player: player || null, min_pv_gap_win: 8.0 }),
  })
}

export function listDrills(params: {
  player?: string
  due_only?: boolean
  tag?: string
}): Promise<{ drills: DrillItem[]; tags: string[] }> {
  const q = new URLSearchParams()
  if (params.player) q.set('player', params.player)
  if (params.due_only) q.set('due_only', 'true')
  if (params.tag) q.set('tag', params.tag)
  return jsonRequest(`/api/drills?${q.toString()}`)
}

export function submitDrillAttempt(
  drillId: number,
  payload: { solved: boolean; elapsed_ms: number; mode: 'srs' | 'woodpecker'; cycle_id?: number | null },
): Promise<{ drill: DrillItem; cycle: WoodpeckerCycle | null }> {
  return jsonRequest(`/api/drills/${drillId}/attempt`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  })
}

export function listWoodpeckerCycles(): Promise<{
  cycles: WoodpeckerCycle[]
  groups?: import('./types').WoodpeckerGroup[]
}> {
  return jsonRequest('/api/woodpecker')
}

export function createWoodpeckerCycle(payload: {
  name: string
  size: number
  player?: string
  tag?: string
  color?: string
  min_pv_gap_win?: number | null
}): Promise<{ cycle: WoodpeckerCycle }> {
  return jsonRequest('/api/woodpecker', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  })
}

export function getWoodpeckerCycle(cycleId: number): Promise<{ cycle: WoodpeckerCycle; drills: DrillItem[] }> {
  return jsonRequest(`/api/woodpecker/${cycleId}`)
}

export function startNextWoodpeckerCycle(cycleId: number): Promise<{ cycle: WoodpeckerCycle }> {
  return jsonRequest(`/api/woodpecker/${cycleId}/next-cycle`, { method: 'POST' })
}

export function deleteWoodpeckerCycle(cycleId: number): Promise<{ deleted: boolean }> {
  return jsonRequest(`/api/woodpecker/${cycleId}`, { method: 'DELETE' })
}

export function requestSparringMove(payload: {
  fen: string
  elo: number
  full_strength: boolean
  use_custom_engine: boolean
}): Promise<SparringMoveResponse> {
  return jsonRequest('/api/sparring/move', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  })
}

async function readSse(
  resp: Response,
  onEvent: (event: string, data: unknown) => void,
  signal?: AbortSignal,
): Promise<void> {
  if (!resp.ok || !resp.body) {
    let message = `Stream failed (${resp.status})`
    try {
      const err = await resp.json()
      if (err?.detail) message = String(err.detail)
    } catch {
      // keep fallback
    }
    throw new Error(message)
  }

  const reader = resp.body.getReader()
  const decoder = new TextDecoder()
  let buffer = ''

  try {
    while (true) {
      if (signal?.aborted) break
      const { value, done } = await reader.read()
      if (done) break
      buffer += decoder.decode(value, { stream: true })
      const chunks = buffer.split('\n\n')
      buffer = chunks.pop() ?? ''

      for (const chunk of chunks) {
        let event = 'message'
        const dataLines: string[] = []
        for (const rawLine of chunk.split('\n')) {
          const line = rawLine.trimEnd()
          if (line.startsWith('event:')) event = line.slice(6).trim()
          else if (line.startsWith('data:')) dataLines.push(line.slice(5).trim())
        }
        if (dataLines.length === 0) continue
        try {
          onEvent(event, JSON.parse(dataLines.join('\n')))
        } catch {
          // ignore malformed partial frame
        }
      }
    }
  } finally {
    try {
      await reader.cancel()
    } catch {
      // ignore cancel errors on closed streams
    }
  }
}

export async function streamReview(
  gameId: number,
  options: { depth?: number; mode?: import('./types').ReviewMode },
  callbacks: {
    onProgress: (p: ReviewProgress) => void
    onDone: (review: GameReview) => void
    onError: (msg: string) => void
  },
  signal?: AbortSignal,
): Promise<void> {
  const payload: Record<string, unknown> = {}
  if (options.mode) payload.mode = options.mode
  if (options.depth !== undefined) payload.depth = options.depth
  const resp = await fetch(`/api/games/${gameId}/review?stream=true`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  })
  await readSse(
    resp,
    (event, data) => {
      const payload = data as Record<string, unknown>
      if (event === 'progress') callbacks.onProgress(payload as unknown as ReviewProgress)
      else if (event === 'done' && payload.review) callbacks.onDone(payload.review as GameReview)
      else if (event === 'error') callbacks.onError(String(payload.message ?? 'Review failed'))
    },
    signal,
  )
}

export async function streamDeepReview(
  gameId: number,
  depth: number,
  multipv: number,
  callbacks: {
    onProgress: (p: ReviewProgress) => void
    onDone: (review: GameReview) => void
    onError: (msg: string) => void
  },
  signal?: AbortSignal,
): Promise<void> {
  const resp = await fetch(`/api/games/${gameId}/deep-review`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ depth, multipv, max_positions: 10 }),
    signal,
  })
  await readSse(
    resp,
    (event, data) => {
      const payload = data as Record<string, unknown>
      if (event === 'progress') callbacks.onProgress(payload as unknown as ReviewProgress)
      else if (event === 'done' && payload.review) callbacks.onDone(payload.review as GameReview)
      else if (event === 'error') callbacks.onError(String(payload.message ?? 'Deep review failed'))
    },
    signal,
  )
}

export async function streamDeepDive(
  fen: string,
  depth: number,
  multipv: number,
  force: boolean,
  callbacks: {
    onUpdate: (snap: DeepDiveSnapshot) => void
    onDone: (snap: DeepDiveSnapshot) => void
    onError: (msg: string) => void
  },
  signal?: AbortSignal,
): Promise<void> {
  const params = new URLSearchParams({
    fen,
    depth: String(depth),
    multipv: String(multipv),
    force: String(force),
  })
  const resp = await fetch(`/api/deep-dive/stream?${params.toString()}`, { signal })
  await readSse(
    resp,
    (event, data) => {
      if (event === 'update') callbacks.onUpdate(data as DeepDiveSnapshot)
      else if (event === 'done') callbacks.onDone(data as DeepDiveSnapshot)
      else if (event === 'error') {
        const payload = data as Record<string, unknown>
        callbacks.onError(String(payload.message ?? 'Deep dive failed'))
      }
    },
    signal,
  )
}

// v0.3 API helpers
export function fetchExplorer(
  fen: string,
  source: 'personal' | 'masters' | 'lichess',
  player?: string,
): Promise<import('./types').ExplorerResponse> {
  const q = new URLSearchParams({ fen, source })
  if (player) q.set('player', player)
  return jsonRequest(`/api/explorer?${q.toString()}`)
}

export function fetchTablebase(fen: string): Promise<import('./types').TablebaseResponse> {
  const q = new URLSearchParams({ fen })
  return jsonRequest(`/api/tablebase?${q.toString()}`)
}

export function annotatedPgnUrl(gameId: number): string {
  return `/api/games/${gameId}/annotated-pgn`
}

export function listRepertoires(): Promise<{ repertoires: import('./types').RepertoireSummary[] }> {
  return jsonRequest('/api/repertoires')
}

export function createRepertoire(payload: {
  name: string
  color: 'white' | 'black'
  root_fen?: string
}): Promise<{ repertoire: import('./types').RepertoireSummary }> {
  return jsonRequest('/api/repertoires', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  })
}

export function getRepertoire(repId: number): Promise<{
  repertoire: import('./types').RepertoireSummary
  nodes: import('./types').RepertoireNode[]
}> {
  return jsonRequest(`/api/repertoires/${repId}`)
}

export function deleteRepertoire(repId: number): Promise<{ deleted: boolean }> {
  return jsonRequest(`/api/repertoires/${repId}`, { method: 'DELETE' })
}

export function addRepertoireMove(
  repId: number,
  payload: { fen: string; move_uci: string; comment?: string },
): Promise<{
  node: import('./types').RepertoireNode
  created: boolean
  repertoire: import('./types').RepertoireSummary
}> {
  return jsonRequest(`/api/repertoires/${repId}/moves`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  })
}

export function deleteRepertoireMove(
  repId: number,
  nodeId: number,
): Promise<{ deleted: boolean; repertoire: import('./types').RepertoireSummary }> {
  return jsonRequest(`/api/repertoires/${repId}/moves/${nodeId}`, { method: 'DELETE' })
}

export function importRepertoirePgn(
  repId: number,
  pgn: string,
): Promise<{
  games: number
  seen: number
  added: number
  repertoire: import('./types').RepertoireSummary
}> {
  return jsonRequest(`/api/repertoires/${repId}/import-pgn`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ pgn }),
  })
}

export function exportRepertoirePgnUrl(repId: number): string {
  return `/api/repertoires/${repId}/export-pgn`
}

export function listDueRepertoireNodes(repId: number): Promise<{
  repertoire: import('./types').RepertoireSummary
  nodes: import('./types').RepertoireNode[]
}> {
  return jsonRequest(`/api/repertoires/${repId}/due`)
}

export function reviewRepertoireNode(
  repId: number,
  nodeId: number,
  rating: 1 | 2 | 3 | 4,
): Promise<{
  node: import('./types').RepertoireNode
  repertoire: import('./types').RepertoireSummary
}> {
  return jsonRequest(`/api/repertoires/${repId}/nodes/${nodeId}/review`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ rating }),
  })
}
