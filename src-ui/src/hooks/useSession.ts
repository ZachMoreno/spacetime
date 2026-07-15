import { invoke } from '@tauri-apps/api/core'
import { appLocalDataDir, join } from '@tauri-apps/api/path'
import { useCallback, useState } from 'react'
import { joinMesh, leaveMesh } from './usePresence'

export type Role = 'solo' | 'hosting' | 'guest'

async function recordingsDir() {
  const base = await appLocalDataDir()
  return join(base, 'recordings')
}

/**
 * Session membership: host a session (get a shareable code) or join one (paste
 * a peer's code). The code is a self-contained endpoint id — no rendezvous
 * server — that the recording transfer dials directly. Joining/hosting also
 * joins the presence + sync mesh for the session.
 */
export function useSession(identity: string) {
  const [role, setRole] = useState<Role>('solo')
  const [code, setCode] = useState<string | null>(null)
  const [joinCode, setJoinCode] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  // Host: start listening and get a code to share.
  const host = useCallback(async () => {
    setBusy(true)
    setError(null)
    try {
      const outDir = await recordingsDir()
      const c = await invoke<string>('host_session', { outDir })
      setCode(c)
      setRole('hosting')
      await joinMesh(c, identity)
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }, [identity])

  const stopHosting = useCallback(async () => {
    try {
      await invoke('stop_hosting')
      await leaveMesh()
    } finally {
      setCode(null)
      setRole('solo')
    }
  }, [])

  // Guest: remember a host's code; recording will stream to it, and join the mesh.
  const joinWith = useCallback(
    async (c: string) => {
      const trimmed = c.trim()
      if (!trimmed) return
      setJoinCode(trimmed)
      setRole('guest')
      setError(null)
      try {
        await joinMesh(trimmed, identity)
      } catch (e) {
        setError(String(e))
      }
    },
    [identity],
  )

  const leave = useCallback(async () => {
    await leaveMesh()
    setJoinCode(null)
    setRole('solo')
  }, [])

  return { role, code, joinCode, busy, error, host, stopHosting, joinWith, leave }
}
