import { invoke } from '@tauri-apps/api/core'

// Mirrors `Chosen` in crates/spacetime-app/src/servers.rs.

/** Servers used in place of the usual ones. Empty for those. */
export interface Servers {
  relays: string[]
  lookup: string | null
  ring: string | null
  directory: string | null
}

export const servers = {
  chosen: () => invoke<Servers>('servers'),
  /** `unseen` to use them even if they can't be reached just now. */
  choose: (servers: Servers, unseen: boolean) => invoke<Servers>('choose_servers', { servers, unseen }),
}
