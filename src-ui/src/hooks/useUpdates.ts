import { listen } from '@tauri-apps/api/event'
import { useEffect, useState } from 'react'
import { updates, type Updates } from '../lib/updates'

/** Whether there's a newer version. Null until the app says. */
export function useUpdates(): Updates | null {
  const [view, setView] = useState<Updates | null>(null)
  useEffect(() => {
    let stopped = false
    let heard = false
    const unlisten = listen<Updates>('update', ({ payload }) => {
      heard = true
      if (!stopped) setView(payload)
    })
    // Asked once listening, so that no change falls in between.
    unlisten
      .then(updates.view)
      .then((v) => {
        if (!stopped && !heard) setView(v)
      })
      .catch((e) => console.debug('Waiting for updates', e))
    return () => {
      stopped = true
      unlisten.then((stop) => stop()).catch(() => {})
    }
  }, [])
  return view
}
