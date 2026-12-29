let ctx: AudioContext | null = null
const STORAGE_KEY = 'totofish_sound_muted'

export function isSoundMuted(): boolean {
  try {
    return window.localStorage.getItem(STORAGE_KEY) === '1'
  } catch {
    return false
  }
}

export function setSoundMuted(muted: boolean): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, muted ? '1' : '0')
  } catch {
    // ignore storage quota errors
  }
}

function audioCtx(): AudioContext | null {
  if (typeof window === 'undefined' || isSoundMuted()) return null
  const Ctor =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext
  if (!Ctor) return null
  if (!ctx) ctx = new Ctor()
  if (ctx.state === 'suspended') {
    void ctx.resume().catch(() => {})
  }
  return ctx
}

function tone(
  freqStart: number,
  freqEnd: number,
  durationMs: number,
  gainPeak: number,
  type: OscillatorType = 'triangle',
): void {
  const c = audioCtx()
  if (!c) return
  const now = c.currentTime
  const osc = c.createOscillator()
  const gain = c.createGain()
  osc.type = type
  osc.frequency.setValueAtTime(freqStart, now)
  if (freqEnd !== freqStart) {
    osc.frequency.exponentialRampToValueAtTime(Math.max(40, freqEnd), now + durationMs / 1000)
  }
  gain.gain.setValueAtTime(0.0001, now)
  gain.gain.linearRampToValueAtTime(gainPeak, now + 0.008)
  gain.gain.exponentialRampToValueAtTime(0.0001, now + durationMs / 1000)
  osc.connect(gain)
  gain.connect(c.destination)
  osc.start(now)
  osc.stop(now + durationMs / 1000 + 0.02)
}

export function playMove(): void {
  tone(220, 120, 65, 0.08, 'triangle')
}

export function playCapture(): void {
  tone(320, 95, 95, 0.12, 'sawtooth')
}

export function playCheck(): void {
  tone(520, 440, 80, 0.08, 'sine')
  window.setTimeout(() => tone(660, 580, 90, 0.07, 'sine'), 60)
}

export function playCorrect(): void {
  tone(523, 523, 85, 0.07, 'sine')
  window.setTimeout(() => tone(659, 659, 120, 0.08, 'sine'), 75)
}

export function playWrong(): void {
  tone(210, 145, 160, 0.09, 'triangle')
}

export function playMoveBySan(san: string | null | undefined): void {
  if (!san) {
    playMove()
    return
  }
  if (san.includes('+') || san.includes('#')) playCheck()
  else if (san.includes('x')) playCapture()
  else playMove()
}
