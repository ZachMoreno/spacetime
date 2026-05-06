import type { ParticipantInfo } from '../hooks/useRoom'

interface RoomProps {
  participants: ParticipantInfo[]
  localIdentity: string
  onDisconnect: () => void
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

  return (
    <div className="flex flex-col min-h-screen" style={{ background: 'var(--bg)' }}>
      <header
        className="flex items-center justify-between px-6 py-3 border-b"
        style={{ borderColor: 'var(--border)' }}
      >
        <span className="text-sm font-medium" style={{ color: 'var(--text-h)' }}>
          {participants.length} participant{participants.length !== 1 ? 's' : ''}
        </span>
        <button
          onClick={onDisconnect}
          className="px-3 py-1.5 rounded-md text-sm font-medium hover:opacity-80 transition-opacity"
          style={{ background: '#ef4444', color: '#fff' }}
        >
          Leave
        </button>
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
