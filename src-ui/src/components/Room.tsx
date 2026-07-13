import { useState } from 'react'
import type { ParticipantInfo } from '../hooks/useRoom'
import { useRecording } from '../hooks/useRecording'
import { useSession } from '../hooks/useSession'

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

function RecordControls({ session }: { session: SessionApi }) {
  const { role, joinCode } = session
  const { state, summary, error, start, stop } = useRecording()
  const recording = state === 'recording'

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
        onClick={() => (recording ? stop() : start(role === 'guest' ? joinCode : undefined))}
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

function ParticipantTile({ participant }: { participant: ParticipantInfo }) {
  const initials = participant.name
    .split(' ')
    .map((w) => w[0])
    .join('')
    .toUpperCase()
    .slice(0, 2)

  return (
    <div
      className="relative flex flex-col items-center justify-center rounded-xl gap-3"
      style={{
        background: 'var(--code-bg)',
        border: '1px solid var(--border)',
        aspectRatio: '16/9',
      }}
    >
      <div
        className="w-16 h-16 rounded-full flex items-center justify-center text-xl font-semibold"
        style={{ background: 'var(--accent-bg)', color: 'var(--accent)' }}
      >
        {initials}
      </div>
      <span className="text-sm" style={{ color: 'var(--text)' }}>
        {participant.name}
        {participant.isLocal && (
          <span className="ml-1 text-xs opacity-60">(you)</span>
        )}
      </span>
    </div>
  )
}

export function Room({ participants, onDisconnect }: RoomProps) {
  const cols = Math.max(1, Math.ceil(Math.sqrt(participants.length)))
  const session = useSession()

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
          <RecordControls session={session} />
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
            <ParticipantTile key={p.identity} participant={p} />
          ))}
        </div>
      </main>
    </div>
  )
}
