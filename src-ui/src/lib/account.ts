import { invoke } from '@tauri-apps/api/core'

// Mirrors `AccountView` in crates/spacetime-identity.

export interface Device {
  id: string
  name: string
  added_at_ms: number
  /** The one this is. */
  this: boolean
}

/** How far linking has got. */
export type Linking =
  | { at: 'showing'; code: string; qr: { size: number; path: string } }
  | { at: 'finding' }
  /** `name` is the new device's, on the other one. */
  | { at: 'comparing'; digits: string; name: string | null }
  | { at: 'finishing' }
  | { at: 'linked' }
  | { at: 'failed'; why: string }

export interface Account {
  /** Who this is, or null for nobody yet. */
  person: string | null
  devices: Device[]
  /** False once another device has removed this one. */
  current: boolean
  problem: string | null
  linking: Linking | null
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
  /** Whether both devices show the same digits. */
  answer: (matches: boolean) => invoke<void>('answer_link', { matches }),
  stop: () => invoke<void>('stop_linking'),
  /** A code our own camera can see just now. */
  scan: (viewer: number) => invoke<string | null>('scan_link_code', { viewer }),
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
