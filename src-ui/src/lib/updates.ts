import { invoke } from '@tauri-apps/api/core'

// Mirrors `UpdateView` in crates/spacetime-app/src/updates.rs.

export interface Updates {
  /** Whether to look at all. */
  checks: boolean
  /** Whether there's any point in looking, on this system. */
  possible: boolean
  current: string
  /** The newer version there is. */
  version: string | null
  /** False if it can only be downloaded, to install by hand. */
  installs: boolean
  progress:
    | { at: 'idle' }
    | { at: 'downloading'; percent: number | null }
    | { at: 'installing' }
    | { at: 'failed'; why: string }
}

export const updates = {
  view: () => invoke<Updates>('update_view'),
  install: () => invoke<void>('install_update'),
  check: (on: boolean) => invoke<void>('check_for_updates', { on }),
}
