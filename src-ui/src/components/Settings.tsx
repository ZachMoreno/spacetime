import { X } from 'lucide-react'
import { useEffect, useId, useRef, useState, type ReactNode } from 'react'
import { sentence } from '../lib/steps'
import { servers, type Servers } from '../lib/servers'
import { updates, type Updates } from '../lib/updates'

interface Typed {
  relays: string
  lookup: string
  ring: string
  directory: string
}

const NONE: Typed = { relays: '', lookup: '', ring: '', directory: '' }
const typed = (s: Servers): Typed => ({ relays: s.relays.join('\n'), lookup: s.lookup ?? '', ring: s.ring ?? '', directory: s.directory ?? '' })
const chosen = (t: Typed): Servers => ({
  relays: t.relays.split(/[\s,]+/).filter(Boolean),
  lookup: t.lookup.trim() || null,
  ring: t.ring.trim() || null,
  directory: t.directory.trim() || null,
})

function Address({ label, hint, children }: {
  label: string
  hint: string
  children: (ids: { id: string; 'aria-describedby': string }) => ReactNode
}) {
  const id = useId()
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-sm font-medium text-(--text-h)">{label}</label>
      <p id={`${id}-hint`} className="text-xs">{hint}</p>
      {children({ id, 'aria-describedby': `${id}-hint` })}
    </div>
  )
}

const plain = { autoComplete: 'off', autoCapitalize: 'off', autoCorrect: 'off', spellCheck: false }

function ServersForm() {
  const [saved, setSaved] = useState<Typed | null>(null)
  const [now, setNow] = useState(NONE)
  const [state, setState] = useState<'idle' | 'busy' | 'saved'>('idle')
  const [problem, setProblem] = useState<string | null>(null)
  useEffect(() => {
    let stopped = false
    servers.chosen().then(
      (s) => {
        if (stopped) return
        setSaved(typed(s))
        setNow(typed(s))
      },
      (e) => !stopped && setProblem(String(e)),
    )
    return () => {
      stopped = true
    }
  }, [])

  const edit = (change: Partial<Typed>) => {
    setNow({ ...now, ...change })
    setState('idle')
    setProblem(null)
  }
  const save = async (what: Typed, unseen: boolean) => {
    setState('busy')
    setProblem(null)
    try {
      const kept = typed(await servers.choose(chosen(what), unseen))
      setSaved(kept)
      setNow(kept)
      setState('saved')
    } catch (e) {
      setProblem(String(e))
      setState('idle')
    }
  }

  const busy = state === 'busy' || !saved
  const same = saved !== null && JSON.stringify(chosen(now)) === JSON.stringify(chosen(saved))
  const usual = saved !== null && JSON.stringify(saved) === JSON.stringify(NONE)
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault()
        save(now, false)
      }}
    >
      <div className="flex flex-col gap-1">
        <h3 className="m-0! text-base! font-semibold! text-(--text-h)">Servers</h3>
        <p className="text-sm">
          Spacetime uses a few small servers to connect people. They can’t see or hear your calls. To use your own,
          put their addresses here. Leave a box empty for the usual one.
        </p>
      </div>
      <Address label="Relays" hint="Pass your calls along when two devices can’t connect directly. One address per line.">
        {(ids) => (
          <textarea
            {...ids}
            {...plain}
            className="field font-mono text-sm h-auto! py-2 resize-y"
            rows={2}
            placeholder="https://relay.example.com"
            value={now.relays}
            disabled={busy}
            onChange={(e) => edit({ relays: e.target.value })}
          />
        )}
      </Address>
      <Address label="Address lookup" hint="Finds people from an invite code. Everyone you call has to use the same one.">
        {(ids) => (
          <input
            {...ids}
            {...plain}
            className="field font-mono text-sm"
            placeholder="https://dns.example.com"
            value={now.lookup}
            disabled={busy}
            onChange={(e) => edit({ lookup: e.target.value })}
          />
        )}
      </Address>
      <Address
        label="Ringing"
        hint="Rings friends’ Android phones when Spacetime is closed. Your own only works with phones running a Spacetime you built, or if it passes rings on to ours."
      >
        {(ids) => (
          <input
            {...ids}
            {...plain}
            className="field font-mono text-sm"
            placeholder="https://ring.example.com"
            value={now.ring}
            disabled={busy}
            onChange={(e) => edit({ ring: e.target.value })}
          />
        )}
      </Address>
      <Address
        label="Handles"
        hint="Looks after handles and passes on friend requests. You and whoever you ask have to use the same one."
      >
        {(ids) => (
          <input
            {...ids}
            {...plain}
            className="field font-mono text-sm"
            placeholder="https://directory.example.com"
            value={now.directory}
            disabled={busy}
            onChange={(e) => edit({ directory: e.target.value })}
          />
        )}
      </Address>
      {problem && <p className="text-sm text-red-500 wrap-anywhere" role="alert">{sentence(problem)}</p>}
      <p role="status" className={state === 'saved' ? 'text-sm' : 'sr-only'}>
        {state === 'saved' && 'Saved. New sessions use these from now on.'}
      </p>
      <div className="flex flex-wrap gap-2">
        {problem?.includes('reach') ? (
          <button type="button" className="btn flex-1" disabled={busy} onClick={() => save(now, true)}>Save anyway</button>
        ) : !usual && (
          <button type="button" className="btn flex-1" disabled={busy} onClick={() => save(NONE, true)}>Use the usual ones</button>
        )}
        <button className="btn btn-primary flex-1" disabled={busy || same}>
          {state === 'busy' ? 'Checking…' : 'Save'}
        </button>
      </div>
    </form>
  )
}

export function Settings({ view, onClose }: { view: Updates | null; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const it = dialog.current
    it?.showModal()
    return () => it?.close()
  }, [])
  return (
    <dialog
      ref={dialog}
      aria-label="Settings"
      className="m-auto w-[calc(100%-1.5rem)] max-w-lg max-h-[calc(100dvh-1.5rem)] overflow-auto p-5 text-left text-(--text) bg-(--bg) border border-(--border) rounded-(--corner-lg) shadow-(--shadow) backdrop:bg-black/50"
      onCancel={(e) => {
        e.preventDefault()
        onClose()
      }}
      onClick={(e) => e.target === dialog.current && onClose()}
    >
      <div className="flex flex-col gap-5">
        <div className="flex items-center">
          <h2 className="m-0! text-lg! font-semibold!">Settings</h2>
          <button type="button" className="tool ml-auto -mr-2" aria-label="Close" title="Close" onClick={onClose}>
            <X size={18} />
          </button>
        </div>
        {view?.possible && (
          <label className="flex items-start gap-3 text-sm">
            <input
              type="checkbox"
              className="mt-1 accent-(--accent)"
              checked={view.checks}
              onChange={(e) => updates.check(e.target.checked).catch(console.error)}
            />
            <span className="flex flex-col">
              <span className="font-medium text-(--text-h)">Check for updates</span>
              <span className="text-xs">When Spacetime opens, and once a day. Nothing is installed until you say so.</span>
            </span>
          </label>
        )}
        <hr className="border-(--border)" />
        <ServersForm />
      </div>
    </dialog>
  )
}
