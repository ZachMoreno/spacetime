import { convertFileSrc, invoke } from '@tauri-apps/api/core'

// Mirrors `Snapshot` and friends in crates/spacetime-session.

export interface Progress {
  sent_bytes: number
  total_bytes: number
}

/** How good a connection is. */
export interface Link {
  rtt_ms: number
  relayed: boolean
  loss: number
}

export interface Person extends Link {
  id: string
  name: string
  is_host: boolean
  connected: boolean
  level: number
  muted: boolean
  camera_on: boolean
  recording: boolean
  devices: { kind: string; name: string }[]
  /** Their app is recent enough to have a chat. */
  chats: boolean
}

export interface Message {
  id: string
  author: string
  name: string
  mine: boolean
  text: string
  at_ms: number
  /** `people` are their names. */
  reactions: { emoji: string; people: string[]; mine: boolean }[]
}

export interface Knock {
  id: string
  /** What they call themselves, which could be anything. */
  name: string
  /** Which friend they've proven to be. */
  friend: string | null
}

export interface Session {
  code: string
  hosting: boolean
  name: string
  over: boolean
  /** How far a guest has got. */
  entry: { at: 'connecting' | 'denied' | 'inside' } | { at: 'waiting'; host: string }
  /** People for the host to let in or turn away, longest waiting first. */
  knocks: Knock[]
  people: Person[]
  /** Your own, while there's someone to measure it with. */
  link: Link | null
  /** Changes whenever the chat does. */
  chat_revision: number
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

/** A stretch of someone's part, `from` to `to`, that plays from `at`. */
export interface Clip {
  id: number
  lane: string
  at: number
  from: number
  to: number
}

export interface Edit {
  clips: Clip[]
  /** Lanes that aren't heard. */
  muted: string[]
}

export interface Track {
  file: string
  starts: number
  seconds: number
}

/** Someone's part of a recording, in seconds from when it began. */
export interface Lane {
  id: string
  person: string
  mine: boolean
  /** Id of the picture shown while it plays. */
  picture: string
  starts: number
  ends: number
  sound: Track | null
  video: Track | null
}

/** A session hosted before. */
export interface PastSession {
  id: string
  started_at_ms: number
  people: string[]
  recordings: number
  seconds: number
}

export interface EditorState {
  take: number
  lanes: Lane[]
  edit: Edit
}

export interface Playback {
  file: string
  /** Which recording this is an edit of, if it isn't just a file. */
  edit: number | null
  has_video: boolean
  has_sound: boolean
  playing: boolean
  at: number
  seconds: number
  problem: string | null
}

/** A recording has the whole window, rather than the people on the call. */
export const isPlaying = (playback: Playback | null): playback is Playback =>
  playback !== null && playback.has_video && playback.edit === null

export interface Snapshot {
  session: Session | null
  microphone: string | null
  level: number
  /** On the call, or for the next one. */
  muted: boolean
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
  snapshot: () => invoke<Snapshot>('studio_snapshot'),
  host: (name: string) => invoke<string>('host', { name }),
  join: (name: string, code: string) => invoke<void>('join', { name, code }),
  leave: () => invoke<void>('leave'),
  /** Let someone who knocked in, or turn them away. */
  answer: (id: string, admit: boolean) => invoke<void>('answer', { id, admit }),
  rename: (name: string) => invoke<void>('rename', { name }),
  chat: () => invoke<Message[]>('chat'),
  say: (text: string) => invoke<void>('say', { text }),
  react: (message: string, emoji: string, on: boolean) => invoke<void>('react', { message, emoji, on }),
  copy: (text: string) => invoke<void>('copy', { text }),
  mute: (muted: boolean) => invoke<void>('mute', { muted }),
  record: (on: boolean) => invoke<void>('record', { on }),
  choose: (choice: Choice) => invoke<void>('choose_devices', { choice }),
  /** Starts `from` this far through, between 0 and 1. */
  play: (file: string, from = 0) => invoke<void>('play', { file, from }),
  /** Bars from 0 to 255. */
  waveform: (file: string) => invoke<number[]>('waveform', { file }),
  /** A JPEG of pictures side by side. */
  filmstrip: (file: string) => invoke<ArrayBuffer>('filmstrip', { file }),
  /** Twenty a second, from 0 at -54 dB to 255 at full scale. */
  loudness: (file: string) => invoke<ArrayBuffer>('loudness', { file }),
  /** Newest first. */
  past: () => invoke<PastSession[]>('past'),
  /** Its files then show up as if it had just ended. */
  reopen: (id: string) => invoke<void>('reopen', { id }),
  openEdit: (take: number) => invoke<EditorState>('open_edit', { take }),
  saveEdit: (take: number, edit: Edit) => invoke<void>('save_edit', { take, edit }),
  playEdit: (take: number, edit: Edit, at: number, playing: boolean) =>
    invoke<void>('play_edit', { take, edit, at, playing }),
  /** Where the new file is. */
  exportEdit: (take: number, edit: Edit) => invoke<string>('export_edit', { take, edit }),
  setPlaying: (playing: boolean) => invoke<void>('set_playing', { playing }),
  seek: (seconds: number) => invoke<void>('seek', { seconds }),
  closePlayer: () => invoke<void>('close_player'),
  available: () => invoke<Available>('available_devices'),
}

let serial = 0
/** To tell whoever wants pictures apart. */
export const newViewer = () => Math.floor(Math.random() * 0xffffffff) + 1
/** Resolves, on load, to this person's next picture that `viewer` hasn't had. */
export const pictureUrl = (id: string, viewer: number) => `${convertFileSrc(id, 'live')}?${viewer}-${serial++}`

/** Minutes and seconds, and hours if there are any. */
export function clock(seconds: number) {
  const s = Math.floor(seconds)
  const two = (n: number) => String(n).padStart(2, '0')
  const hours = Math.floor(s / 3600)
  const minutes = Math.floor(s / 60) % 60
  return hours > 0 ? `${hours}:${two(minutes)}:${two(s % 60)}` : `${minutes}:${two(s % 60)}`
}

/** Guests whose recording hasn't fully reached this host. */
export function unfinished(files: RecordedFile[]): string[] {
  return [...new Set(files.filter((f) => !f.mine && f.state !== 'done').map((f) => f.person))]
}

export const megabytes = (n: number) => `${(n / 1024 / 1024).toFixed(1)} MB`

/** Speech sits around 2–20% RMS, so show decibels: -54 dB to full scale. */
export function loudness(level: number): number {
  return level <= 0 ? 0 : Math.min(1, Math.max(0, 1 + (20 * Math.log10(level)) / 54))
}

/** Undoes `loudness`, for a byte of `studio.loudness`. */
export const levelOf = (byte: number) => (byte <= 0 ? 0 : 10 ** (((byte / 255 - 1) * 54) / 20))

export function initials(name: string) {
  const words = name.trim().split(/\s+/)
  return words
    .slice(0, 2)
    .map((w) => [...w][0] ?? '')
    .join('')
    .toUpperCase()
}
