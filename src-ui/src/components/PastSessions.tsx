import { ChevronDown } from 'lucide-react'
import { useEffect, useState } from 'react'
import { clock, studio, type PastSession } from '../lib/studio'

const when = new Intl.DateTimeFormat(undefined, { weekday: 'short', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' })

/** Sessions hosted on this device before, to go back and edit. */
export function PastSessions({ onReopened }: { onReopened: () => void }) {
  const [sessions, setSessions] = useState<PastSession[] | null>(null)
  const [open, setOpen] = useState(false)
  const [opening, setOpening] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    let stopped = false
    studio.past().then(
      (all) => !stopped && setSessions(all),
      (e) => !stopped && setError(String(e)),
    )
    return () => {
      stopped = true
    }
  }, [])

  const reopen = async (id: string) => {
    setOpening(id)
    setError(null)
    try {
      await studio.reopen(id)
      onReopened()
    } catch (e) {
      setError(String(e))
    } finally {
      setOpening(null)
    }
  }

  return (
    <div className="flex flex-col">
      <button
        type="button"
        className="btn flex items-center justify-center gap-2"
        aria-expanded={open}
        aria-controls="past-sessions"
        onClick={() => setOpen(!open)}
      >
        Past sessions
        {sessions !== null && <span className="font-normal tabular-nums text-(--text)">{sessions.length}</span>}
        <ChevronDown size={16} className={`transition-transform motion-reduce:transition-none ${open ? 'rotate-180' : ''}`} aria-hidden />
      </button>
      <div
        id="past-sessions"
        className={`grid transition-[grid-template-rows] duration-200 motion-reduce:transition-none ${open ? 'grid-rows-[1fr]' : 'grid-rows-[0fr]'}`}
        inert={!open}
      >
        <div className="min-h-0 overflow-hidden">
          {sessions?.length === 0 && <p className="pt-3 text-xs">Sessions you host and record are kept here.</p>}
          <ul className="pt-2 max-h-60 overflow-auto">
            {sessions?.map((s) => (
              <li key={s.id}>
                <button
                  type="button"
                  className="w-full px-3 py-2 rounded-lg text-left enabled:cursor-pointer enabled:hover:bg-(--accent-bg) disabled:opacity-50 focus-visible:outline-2 -outline-offset-2 outline-(--accent)"
                  disabled={opening !== null}
                  title={s.id}
                  onClick={() => reopen(s.id)}
                >
                  <span className="block text-sm truncate text-(--text-h)">{s.people.join(', ')}</span>
                  <span className="block text-xs truncate tabular-nums">
                    {opening === s.id
                      ? 'Opening…'
                      : `${when.format(s.started_at_ms)} · ${clock(s.seconds)}${s.recordings > 1 ? ` · ${s.recordings} recordings` : ''}`}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </div>
      </div>
      {error && <p className="pt-2 text-sm text-red-500">{error}</p>}
    </div>
  )
}
