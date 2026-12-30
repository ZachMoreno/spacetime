import { useState } from 'react'
import { studio, type Session } from '../lib/studio'

/** For a guest, in the green room: waiting for the host's answer. */
export function Waiting({ session }: { session: Session }) {
  const [leaving, setLeaving] = useState(false)
  const { entry } = session
  const denied = entry.at === 'denied'
  const [title, more] =
    denied
      ? ['The host didn\u2019t let you in', 'You can go back and ask again.']
      : entry.at === 'waiting'
        ? [`Waiting for ${entry.host || 'the host'} to let you in`, 'Nobody can see or hear you yet.']
        : ['Reaching the host\u2026', 'They need to have Spacetime open, with their session running.']
  return (
    <div className="flex flex-col gap-4 w-full max-w-md mx-auto pb-3 lg:w-80 lg:shrink-0 lg:my-auto lg:px-3 text-left">
      <div role="status">
        <p className="text-lg font-semibold text-(--text-h) wrap-anywhere">{title}</p>
        <p className="text-sm">{more}</p>
      </div>
      <button
        className={`btn ${denied ? 'btn-primary' : ''}`}
        disabled={leaving}
        onClick={() => {
          setLeaving(true)
          studio.leave().catch(() => setLeaving(false))
        }}
      >
        {denied ? 'Back' : 'Cancel'}
      </button>
    </div>
  )
}
