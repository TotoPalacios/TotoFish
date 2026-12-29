import type {
  AppSettings,
  DeepDiveSnapshot,
  EngineStatus,
  GameDetailResponse,
  GameReview,
  HealthResponse,
  ImportResponse,
  ReviewProgress,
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
  depth: number,
  callbacks: {
    onProgress: (p: ReviewProgress) => void
    onDone: (review: GameReview) => void
    onError: (msg: string) => void
  },
  signal?: AbortSignal,
): Promise<void> {
  const resp = await fetch(`/api/games/${gameId}/review?stream=true`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ depth }),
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
