import { useEffect, useState } from 'react'
import type { ParticipantInfo } from '../hooks/useRoom'
import { useRecording, recordingLevel } from '../hooks/useRecording'
import { useSession } from '../hooks/useSession'
import { useMesh, setPresence, publishTrack, type PeerPresence, type SharedTrack } from '../hooks/usePresence'
import { VuMeter } from './VuMeter'

interface RoomProps {
  participants: ParticipantInfo[]
  localIdentity: string
  onDisconnect: () => void
}

const btn =
  'px-3 py-1.5 rounded-md text-sm font-medium hover:opacity-80 transition-opacity disabled:opacity-40'

type SessionApi = ReturnType<typeof useSession>

function SessionControls({ session }: { session: SessionApi }) {
  const { role, code, joinCode, busy, error, host, stopHosting, joinWith, leave } = session
  const [copied, setCopied] = useState(false)
  const [entry, setEntry] = useState('')

  if (role === 'hosting') {
    return (
      <div className="flex items-center gap-2">
        <span className="text-xs opacity-60" style={{ color: 'var(--text)' }}>
          Session code
        </span>
        <code
          className="text-xs px-2 py-1 rounded max-w-[16rem] truncate"
          style={{ background: 'var(--code-bg)', color: 'var(--text)' }}
          title={code ?? ''}
        >
          {code}
        </code>
        <button
          className={btn}
          style={{ background: 'var(--accent-bg)', color: 'var(--accent)' }}
          onClick={() => {
            if (code) {
              navigator.clipboard.writeText(code)
              setCopied(true)
              setTimeout(() => setCopied(false), 1500)
            }
          }}
        >
          {copied ? 'Copied' : 'Copy'}
        </button>
        <button className={btn} style={{ background: 'var(--code-bg)', color: 'var(--text)' }} onClick={stopHosting}>
          End
        </button>
      </div>
    )
  }

  if (role === 'guest') {
    return (
      <div className="flex items-center gap-2">
        <span className="text-xs opacity-60" style={{ color: 'var(--text)' }}>
          Streaming to host
        </span>
        <code className="text-xs px-2 py-1 rounded max-w-[10rem] truncate" style={{ background: 'var(--code-bg)', color: 'var(--text)' }} title={joinCode ?? ''}>
          {joinCode}
        </code>
        <button className={btn} style={{ background: 'var(--code-bg)', color: 'var(--text)' }} onClick={leave}>
          Leave
        </button>
      </div>
    )
  }

  return (
    <div className="flex items-center gap-2">
      <button className={btn} style={{ background: 'var(--accent-bg)', color: 'var(--accent)' }} disabled={busy} onClick={host}>
        {busy ? 'Starting…' : 'Host session'}
      </button>
      <input
        value={entry}
        onChange={(e) => setEntry(e.target.value)}
        onKeyDown={(e) => e.key === 'Enter' && joinWith(entry)}
        placeholder="paste a code to join"
        className="text-xs px-2 py-1.5 rounded w-44 outline-none"
        style={{ background: 'var(--code-bg)', color: 'var(--text)', border: '1px solid var(--border)' }}
      />
      {error && (
        <span className="text-xs" style={{ color: '#ef4444' }}>
          {error}
        </span>
      )}
    </div>
  )
}

function RecordControls({ session, identity }: { session: SessionApi; identity: string }) {
  const { role, joinCode } = session
  const { state, summary, error, start, stop } = useRecording()
  const recording = state === 'recording'

  // While recording, poll the input level and broadcast it as presence so peers
  // see a live mic meter.
  useEffect(() => {
    if (!recording) return
    const iv = setInterval(async () => {
      await setPresence(await recordingLevel(), true)
    }, 150)
    return () => clearInterval(iv)
  }, [recording])

  async function toggle() {
    if (recording) {
      await stop()
      await setPresence(0, false)
    } else {
      await start(role === 'guest' ? joinCode : undefined)
      await setPresence(0, true)
      // Announce this participant's audio track to the shared session list.
      await publishTrack(`${identity}/0`, JSON.stringify({ kind: 'audio', participant: identity }))
    }
  }

  return (
    <div className="flex items-center gap-3">
      {summary && !recording && (
        <span className="text-xs opacity-60" style={{ color: 'var(--text)' }}>
          {(summary.total_bytes / 1024).toFixed(0)} KB · {summary.tracks} track
          {summary.tracks !== 1 ? 's' : ''}
        </span>
      )}
      {error && (
        <span className="text-xs" style={{ color: '#ef4444' }}>
          {error}
        </span>
      )}
      <button
        onClick={toggle}
        disabled={state === 'stopping'}
        className="flex items-center gap-2 px-3 py-1.5 rounded-md text-sm font-medium hover:opacity-80 transition-opacity"
        style={{
          background: recording ? '#ef4444' : 'var(--accent-bg)',
          color: recording ? '#fff' : 'var(--accent)',
        }}
      >
        <span className="inline-block w-2.5 h-2.5 rounded-full" style={{ background: recording ? '#fff' : '#ef4444' }} />
        {recording ? 'Stop' : state === 'stopping' ? 'Saving…' : 'Record'}
      </button>
    </div>
  )
}

function ParticipantTile({
  participant,
  presence,
}: {
  participant: ParticipantInfo
  presence?: PeerPresence
}) {
  const initials = participant.name
    .split(' ')
    .map((w) => w[0])
    .join('')
    .toUpperCase()
    .slice(0, 2)
  const recording = presence?.is_recording ?? false

  return (
    <div
      className="relative flex flex-col items-center justify-center rounded-xl gap-3"
      style={{
        background: 'var(--code-bg)',
        border: recording ? '1px solid #ef4444' : '1px solid var(--border)',
        aspectRatio: '16/9',
      }}
    >
      {recording && (
        <span
          className="absolute top-2 left-2 flex items-center gap-1 text-[10px] font-semibold px-1.5 py-0.5 rounded"
          style={{ background: '#ef4444', color: '#fff' }}
        >
          <span className="inline-block w-1.5 h-1.5 rounded-full bg-white animate-pulse" />
          REC
        </span>
      )}
      <div
        className="w-16 h-16 rounded-full flex items-center justify-center text-xl font-semibold"
        style={{ background: 'var(--accent-bg)', color: 'var(--accent)' }}
      >
        {initials}
      </div>
      <span className="text-sm" style={{ color: 'var(--text)' }}>
        {participant.name}
        {participant.isLocal && <span className="ml-1 text-xs opacity-60">(you)</span>}
      </span>
      {recording && (
        <div className="absolute bottom-2">
          <VuMeter level={presence?.mic_level ?? 0} />
        </div>
      )}
    </div>
  )
}

function trackKind(meta: string): string {
  try {
    return JSON.parse(meta).kind ?? ''
  } catch {
    return ''
  }
}

function TrackList({ tracks }: { tracks: SharedTrack[] }) {
  if (tracks.length === 0) return null
  return (
    <div
      className="mt-3 rounded-lg p-3 text-sm"
      style={{ background: 'var(--code-bg)', border: '1px solid var(--border)' }}
    >
      <div className="text-xs font-medium mb-2 opacity-60" style={{ color: 'var(--text)' }}>
        Session tracks ({tracks.length})
      </div>
      <ul className="flex flex-col gap-1">
        {tracks.map((t) => {
          const kind = trackKind(t.meta)
          return (
            <li key={t.id} className="flex items-center gap-2" style={{ color: 'var(--text)' }}>
              <span className="font-mono text-xs">{t.id}</span>
              {kind && (
                <span className="text-[10px] px-1.5 py-0.5 rounded" style={{ background: 'var(--accent-bg)', color: 'var(--accent)' }}>
                  {kind}
                </span>
              )}
            </li>
          )
        })}
      </ul>
    </div>
  )
}

export function Room({ participants, localIdentity, onDisconnect }: RoomProps) {
  const cols = Math.max(1, Math.ceil(Math.sqrt(participants.length)))
  const session = useSession(localIdentity)
  const { presence, tracks } = useMesh()

  return (
    <div className="flex flex-col min-h-screen" style={{ background: 'var(--bg)' }}>
      <header
        className="flex items-center justify-between px-6 py-3 border-b"
        style={{ borderColor: 'var(--border)' }}
      >
        <span className="text-sm font-medium" style={{ color: 'var(--text-h)' }}>
          {participants.length} participant{participants.length !== 1 ? 's' : ''}
        </span>
        <div className="flex items-center gap-3">
          <SessionControls session={session} />
          <RecordControls session={session} identity={localIdentity} />
          <button
            onClick={onDisconnect}
            className="px-3 py-1.5 rounded-md text-sm font-medium hover:opacity-80 transition-opacity"
            style={{ background: '#ef4444', color: '#fff' }}
          >
            Leave
          </button>
        </div>
      </header>

      <main className="flex-1 p-4">
        <div
          className="grid gap-3 h-full"
          style={{ gridTemplateColumns: `repeat(${cols}, 1fr)` }}
        >
          {participants.map((p) => (
            <ParticipantTile key={p.identity} participant={p} presence={presence[p.identity]} />
          ))}
        </div>
        <TrackList tracks={tracks} />
      </main>
    </div>
  )
}
