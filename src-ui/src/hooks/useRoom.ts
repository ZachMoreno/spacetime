import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useCallback, useEffect, useState } from 'react'

export type RoomState = 'lobby' | 'connecting' | 'connected'

export interface ParticipantInfo {
  identity: string
  name: string
  isLocal: boolean
}

type RoomEvent =
  | { type: 'Connected'; data: { local_identity: string } }
  | { type: 'ConnectionFailed'; data: string }
  | { type: 'Disconnected'; data: null }
  | { type: 'ParticipantJoined'; data: { identity: string; name: string; is_local: boolean } }
  | { type: 'ParticipantLeft'; data: string }

export function useRoom() {
  const [roomState, setRoomState] = useState<RoomState>('lobby')
  const [participants, setParticipants] = useState<ParticipantInfo[]>([])
  const [localIdentity, setLocalIdentity] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    const unlisten = listen<RoomEvent>('room-event', ({ payload }) => {
      switch (payload.type) {
        case 'Connected': {
          const id = payload.data.local_identity
          setLocalIdentity(id)
          setParticipants([{ identity: id, name: id, isLocal: true }])
          setRoomState('connected')
          break
        }
        case 'ConnectionFailed':
          setError(payload.data)
          setRoomState('lobby')
          break
        case 'Disconnected':
          setRoomState('lobby')
          setParticipants([])
          setLocalIdentity(null)
          break
        case 'ParticipantJoined': {
          const p = payload.data
          setParticipants((prev) => [
            ...prev.filter((x) => x.identity !== p.identity),
            { identity: p.identity, name: p.name || p.identity, isLocal: p.is_local },
          ])
          break
        }
        case 'ParticipantLeft':
          setParticipants((prev) => prev.filter((x) => x.identity !== payload.data))
          break
      }
    })
    // Rehydrate after listener is registered — avoids the race where the
    // background Connected event fires before listen() resolves.
    unlisten.then(() => { invoke('sync_room_state').catch(() => {}) })
    return () => { unlisten.then((fn) => fn()) }
  }, [])

  const connect = useCallback((url: string, token: string) => {
    setError(null)
    setRoomState('connecting')
    // Fire-and-forget: on Linux/WebKitGTK, IPC command responses are unreliable
    // when two app instances run simultaneously. Events (via evaluate_script)
    // work correctly and drive all state transitions via the listener above.
    invoke('connect_room', { url, token }).catch(() => {})
  }, [])

  const disconnect = useCallback(async () => {
    await invoke('disconnect_room')
  }, [])

  return { roomState, participants, localIdentity, error, connect, disconnect }
}
