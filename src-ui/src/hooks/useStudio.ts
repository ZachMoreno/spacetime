import { listen } from '@tauri-apps/api/event'
import { useEffect, useState } from 'react'
import { studio, type Snapshot } from '../lib/studio'

/** The studio's state, refreshed ten times a second. Null until it's up. */
export function useStudio(): Snapshot | null {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null)
  useEffect(() => {
    let stopped = false
    let lastEventAt = 0
    let eventVersion = 0
    let requesting = false
    const accept = (payload: Snapshot) => {
      if (stopped) return
      setSnapshot(payload)
    }
    const refresh = async () => {
      if (stopped || requesting) return
      requesting = true
      const version = eventVersion
      try {
        const payload = await studio.snapshot()
        // Never overwrite a newer event with a slower snapshot request.
        if (version === eventVersion) accept(payload)
      } catch (error) {
        if (!stopped) console.debug('Waiting for studio state', error)
      } finally {
        requesting = false
      }
    }
    const unlisten = listen<Snapshot>('studio', ({ payload }) => {
      eventVersion += 1
      lastEventAt = Date.now()
      accept(payload)
    }).catch((error) => {
      if (!stopped) console.debug('Waiting for studio events', error)
      return () => {}
    })
    // Bootstrap independently of the event subscription. The native studio
    // may already be ready by the time this webview mounts.
    void refresh()
    const retry = window.setInterval(() => {
      if (!document.hidden && Date.now() - lastEventAt > 2000) void refresh()
    }, 1000)
    const visible = () => {
      if (!document.hidden) void refresh()
    }
    window.addEventListener('focus', visible)
    document.addEventListener('visibilitychange', visible)
    return () => {
      stopped = true
      window.clearInterval(retry)
      window.removeEventListener('focus', visible)
      document.removeEventListener('visibilitychange', visible)
      unlisten.then((stop) => stop()).catch(() => {})
    }
  }, [])
  return snapshot
}
