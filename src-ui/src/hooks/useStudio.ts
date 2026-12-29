import { listen } from '@tauri-apps/api/event'
import { useEffect, useState } from 'react'
import type { Snapshot } from '../lib/studio'

/** The studio's state, refreshed ten times a second. Null until it's up. */
export function useStudio(): Snapshot | null {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null)
  useEffect(() => {
    const unlisten = listen<Snapshot>('studio', ({ payload }) => setSnapshot(payload))
    return () => {
      unlisten.then((stop) => stop())
    }
  }, [])
  return snapshot
}
