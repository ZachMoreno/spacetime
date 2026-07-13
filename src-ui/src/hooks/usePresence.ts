import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useEffect, useState } from 'react'

export interface DeviceInfo {
  kind: string
  name: string
}
export interface TransferProgress {
  sent_bytes: number
  total_bytes: number
}
export interface LinkQuality {
  rtt_ms: number
  relayed: boolean
}

export interface PeerPresence {
  identity: string
  mic_level: number
  is_recording: boolean
  devices: DeviceInfo[]
  transfer: TransferProgress | null
  link: LinkQuality | null
  rpc_addr: string | null
}

type PresenceEvent =
  | { type: 'Updated'; data: PeerPresence }
  | { type: 'Left'; data: string }

export interface SharedTrack {
  id: string
  meta: string
}

// Mirrors the Rust `Prompt` enum (serde tag="kind", content="value").
export type Prompt =
  | { kind: 'SwitchAudioDevice'; value: string }
  | { kind: 'SwitchVideoDevice'; value: string }
  | { kind: 'SetResolution'; value: { width: number; height: number } }
  | { kind: 'StartRecording' }
  | { kind: 'StopRecording' }
  | { kind: 'Message'; value: string }

export interface IncomingPrompt {
  id: string
  prompt: Prompt
}

/**
 * Subscribes to the session mesh: per-peer presence (mic level, recording,
 * devices, transfer progress, link), the shared track list, and inbound prompts
 * from the host.
 */
export function useMesh() {
  const [presence, setPresence] = useState<Record<string, PeerPresence>>({})
  const [tracks, setTracks] = useState<SharedTrack[]>([])
  const [prompt, setPrompt] = useState<IncomingPrompt | null>(null)

  useEffect(() => {
    const unPresence = listen<PresenceEvent>('presence-event', ({ payload }) => {
      setPresence((prev) => {
        const next = { ...prev }
        if (payload.type === 'Updated') next[payload.data.identity] = payload.data
        else delete next[payload.data]
        return next
      })
    })
    const unSync = listen<SharedTrack[]>('sync-event', ({ payload }) => setTracks(payload))
    const unPrompt = listen<IncomingPrompt>('prompt-event', ({ payload }) => setPrompt(payload))
    return () => {
      unPresence.then((fn) => fn())
      unSync.then((fn) => fn())
      unPrompt.then((fn) => fn())
    }
  }, [])

  const respondPrompt = async (id: string, accepted: boolean) => {
    await invoke('respond_prompt', { id, accepted }).catch(() => {})
    setPrompt((p) => (p?.id === id ? null : p))
  }

  return { presence, tracks, prompt, respondPrompt }
}

export async function joinMesh(sessionCode: string, identity: string) {
  await invoke('join_mesh', { sessionCode, identity })
}

export async function leaveMesh() {
  await invoke('leave_mesh').catch(() => {})
}

export async function setPresence(micLevel: number, isRecording: boolean) {
  await invoke('set_presence', { micLevel, isRecording }).catch(() => {})
}

export async function publishTrack(id: string, meta: string) {
  await invoke('publish_track', { id, meta }).catch(() => {})
}

/** Host: send a prompt to a guest at `rpcAddr` (from their presence). */
export async function sendPrompt(rpcAddr: string, prompt: Prompt): Promise<string> {
  const resp = await invoke<{ kind: string }>('send_prompt', { rpcAddr, prompt })
  return resp.kind // "Accepted" | "Declined" | "Error"
}
