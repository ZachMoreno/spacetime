import { invoke } from '@tauri-apps/api/core'
import { appLocalDataDir, join } from '@tauri-apps/api/path'
import { useCallback, useState } from 'react'

export type RecordingState = 'idle' | 'recording' | 'stopping'

export interface RecordingSummary {
  session_id: string
  tracks: number
  total_bytes: number
}

/**
 * Drives local recording via the Rust `start_recording` / `stop_recording`
 * commands. Files land under the app's local data directory; if a host ticket
 * is supplied, chunks are streamed to that host progressively while recording.
 */
export function useRecording() {
  const [state, setState] = useState<RecordingState>('idle')
  const [summary, setSummary] = useState<RecordingSummary | null>(null)
  const [error, setError] = useState<string | null>(null)

  const start = useCallback(async (joinCode?: string | null) => {
    setError(null)
    setSummary(null)
    try {
      const base = await appLocalDataDir()
      const outDir = await join(base, 'recordings')
      await invoke('start_recording', { outDir, joinCode: joinCode ?? null })
      setState('recording')
    } catch (e) {
      setError(String(e))
      setState('idle')
    }
  }, [])

  const stop = useCallback(async () => {
    setState('stopping')
    try {
      const s = await invoke<RecordingSummary>('stop_recording')
      setSummary(s)
    } catch (e) {
      setError(String(e))
    } finally {
      setState('idle')
    }
  }, [])

  return { state, summary, error, start, stop }
}

/** Current input level (0..1) while recording; 0 otherwise. */
export async function recordingLevel(): Promise<number> {
  return invoke<number>('recording_level').catch(() => 0)
}
