import { invoke } from '@tauri-apps/api/core'

// Mirrors `AccountView` in crates/spacetime-identity.

export interface Device {
  id: string
  name: string
  added_at_ms: number
  /** The one this is. */
  this: boolean
}

export interface Friend {
  person: string
  name: string
  /** Has Spacetime open on some device. */
  online: boolean
  /** Has a phone that rings even while Spacetime is closed. */
  rings: boolean
  /** There's a page of theirs to see, and this changes whenever it does. */
  page: string | null
  /** May be on our Top 8, or null if they've yet to say. */
  listed: boolean | null
}

export interface Calling {
  person: string
  name: string
  state: 'ringing' | 'declined' | 'unanswered'
}

/** A friend who is calling. */
export interface Ring {
  call: string
  name: string
}

export interface Code {
  code: string
  qr: { size: number; path: string }
}

/** How far linking a device has got, or adding a friend. */
export type Linking =
  | ({ at: 'showing' } & Code)
  | { at: 'finding' }
  /** `name` is the new device's, on the other one. */
  | { at: 'comparing'; digits: string; name: string | null }
  | { at: 'finishing' }
  | { at: 'linked' }
  /** Someone with our code would like to be friends. */
  | { at: 'asked'; name: string }
  | { at: 'added'; name: string }
  | { at: 'failed'; why: string }

export interface Account {
  /** Who this is, or null for nobody yet. */
  person: string | null
  devices: Device[]
  /** False once another device has removed this one. */
  current: boolean
  problem: string | null
  linking: Linking | null
  friends: Friend[]
  /** Changes whenever this person's own page does. */
  page: string
  /** May be on friends' Top 8s. */
  listed: boolean
  calling: Calling | null
  ringing: Ring[]
}

export const account = {
  view: () => invoke<Account>('account'),
  /** For someone new, who isn't anyone until `become`. */
  newWords: () => invoke<string[]>('new_words'),
  become: (words: string, device: string) => invoke<void>('become_person', { words, device }),
  remove: (id: string) => invoke<void>('remove_device', { id }),
  /** For another device to link this one. */
  showCode: (device: string) => invoke<void>('show_link_code', { device }),
  link: (code: string) => invoke<void>('link_device', { code }),
  /** Whether both devices show the same digits, or to be friends. */
  answer: (matches: boolean) => invoke<void>('answer_link', { matches }),
  stop: () => invoke<void>('stop_linking'),
  /** A code our own camera can see just now. */
  scan: (viewer: number) => invoke<string | null>('scan_link_code', { viewer }),
  /** For someone to become a friend with, who will know us as `name`. */
  showFriendCode: (name: string) => invoke<void>('show_friend_code', { name }),
  addFriend: (code: string, name: string) => invoke<void>('add_friend', { code, name }),
  removeFriend: (person: string) => invoke<void>('remove_friend', { person }),
  /** To the session we're hosting, or a new one. */
  call: (person: string, name: string) => invoke<void>('call_friend', { person, name }),
  stopCalling: () => invoke<void>('stop_calling'),
  answerCall: (call: string, accept: boolean, name: string) => invoke<void>('answer_call', { call, accept, name }),
}

/** What to call this device, until its owner says otherwise. */
export function thisDevice() {
  const agent = navigator.userAgent
  if (/iPhone/.test(agent)) return 'iPhone'
  // An iPad says it's a Mac.
  if (/iPad/.test(agent) || (/Mac/.test(agent) && navigator.maxTouchPoints > 1)) return 'iPad'
  if (/Android/.test(agent)) return 'Android phone'
  if (/Mac/.test(agent)) return 'Mac'
  if (/Windows/.test(agent)) return 'Windows computer'
  return 'Linux computer'
}
