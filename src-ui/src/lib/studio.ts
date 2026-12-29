import { convertFileSrc, invoke } from '@tauri-apps/api/core'

// Mirrors `Snapshot` and friends in crates/spacetime-session.

export interface Progress {
  sent_bytes: number
  total_bytes: number
}

export interface Person {
  id: string
  name: string
  is_host: boolean
  connected: boolean
  level: number
  muted: boolean
  camera_on: boolean
  recording: boolean
  devices: { kind: string; name: string }[]
  rtt_ms: number
  relayed: boolean
  loss: number
}

export interface Session {
  code: string
  hosting: boolean
  name: string
  muted: boolean
  over: boolean
  people: Person[]
}

export interface RecordedFile {
  file: string
  person: string
  mine: boolean
  kind: 'audio' | 'video'
  take: number
  state: 'recording' | 'sending' | 'done' | 'incomplete'
  /** What the host has, or what is recorded if this is the host's own. */
  bytes: number
  total: number | null
  playable: boolean
}

export interface Playback {
  file: string
  has_video: boolean
  has_sound: boolean
  playing: boolean
  at: number
  seconds: number
  problem: string | null
}

export interface Snapshot {
  session: Session | null
  microphone: string | null
  level: number
  camera_on: boolean
  device_problems: Partial<Record<'microphone' | 'camera' | 'speaker', string>>
  recording: boolean
  recording_problems: string[]
  uploading: Progress | null
  upload_problem: string | null
  saved: { folder: string; tracks: number; bytes: number; problems: string[] } | null
  /** `files` are from a session of our own. */
  hosted: boolean
  files: RecordedFile[]
  playback: Playback | null
}

export type CameraChoice = 'auto' | 'off' | { index: number }

export interface Choice {
  microphone: string | null
  speaker: string | null
  camera: CameraChoice
}

export interface Available {
  microphones: string[]
  speakers: string[]
  cameras: { index: number; name: string }[]
}

/** Our own picture's id. */
export const ME = 'me'
/** The picture being played back. */
export const PLAYER = 'player'

export const studio = {
  host: (name: string) => invoke<string>('host', { name }),
  join: (name: string, code: string) => invoke<void>('join', { name, code }),
  leave: () => invoke<void>('leave'),
  mute: (muted: boolean) => invoke<void>('mute', { muted }),
  record: (on: boolean) => invoke<void>('record', { on }),
  choose: (choice: Choice) => invoke<void>('choose_devices', { choice }),
  play: (file: string) => invoke<void>('play', { file }),
  setPlaying: (playing: boolean) => invoke<void>('set_playing', { playing }),
  seek: (seconds: number) => invoke<void>('seek', { seconds }),
  closePlayer: () => invoke<void>('close_player'),
  available: () => invoke<Available>('available_devices'),
}

let serial = 0
/** Resolves, on load, to this person's next picture. */
export const pictureUrl = (id: string) => `${convertFileSrc(id, 'live')}?${serial++}`

export const megabytes = (n: number) => `${(n / 1024 / 1024).toFixed(1)} MB`

/** Speech sits around 2–20% RMS, so show decibels: -54 dB to full scale. */
export function loudness(level: number): number {
  return level <= 0 ? 0 : Math.min(1, Math.max(0, 1 + (20 * Math.log10(level)) / 54))
}
