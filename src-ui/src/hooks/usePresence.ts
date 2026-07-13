import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useEffect, useState } from 'react'

export interface PeerPresence {
  identity: string
  mic_level: number
  is_recording: boolean
}

type PresenceEvent =
  | { type: 'Updated'; data: PeerPresence }
  | { type: 'Left'; data: string }

export interface SharedTrack {
  id: string
  meta: string
}

/**
 * Subscribes to the session mesh: per-peer presence (mic level, recording) and
 * the shared track list, both emitted from the Rust presence/sync services.
 */
export function useMesh() {
  const [presence, setPresence] = useState<Record<string, PeerPresence>>({})
  const [tracks, setTracks] = useState<SharedTrack[]>([])

  useEffect(() => {
    const unPresence = listen<PresenceEvent>('presence-event', ({ payload }) => {
      setPresence((prev) => {
        const next = { ...prev }
        if (payload.type === 'Updated') next[payload.data.identity] = payload.data
        else delete next[payload.data]
        return next
      })
    })
    const unSync = listen<SharedTrack[]>('sync-event', ({ payload }) => {
      setTracks(payload)
    })
    return () => {
      unPresence.then((fn) => fn())
      unSync.then((fn) => fn())
    }
  }, [])

  return { presence, tracks }
}

/** Join the session mesh for a code, participating as `identity`. */
export async function joinMesh(sessionCode: string, identity: string) {
  await invoke('join_mesh', { sessionCode, identity })
}

export async function leaveMesh() {
  await invoke('leave_mesh').catch(() => {})
}

/** Broadcast this participant's live presence. */
export async function setPresence(micLevel: number, isRecording: boolean) {
  await invoke('set_presence', { micLevel, isRecording }).catch(() => {})
}

/** Publish a track into the shared session list. */
export async function publishTrack(id: string, meta: string) {
  await invoke('publish_track', { id, meta }).catch(() => {})
}
