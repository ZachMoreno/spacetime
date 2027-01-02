import { useEffect, useState } from 'react'
import { account, type Account, type Ask, type Handle } from '../lib/account'
import { useTry, type Trier } from '../hooks/useTry'
import { Step } from './Steps'

const B = ({ children }: { children: string }) => <b className="font-medium text-(--text-h) wrap-anywhere">{children}</b>

function HandleField({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  return (
    <label className="flex flex-col gap-1">
      <span className="text-xs">{label}</span>
      <span className="relative">
        <span className="absolute inset-y-0 left-3 flex items-center" aria-hidden>@</span>
        <input
          className="field w-full pl-8!"
          value={value}
          maxLength={21}
          autoFocus
          autoComplete="off"
          autoCapitalize="off"
          autoCorrect="off"
          spellCheck={false}
          onChange={(e) => onChange(e.target.value.replace(/^\s*@/, ''))}
        />
      </span>
    </label>
  )
}

/** Ask for friends by handle. What it says can't depend on whether there's such a handle. */
export function AskByHandle({ name, onBack }: { name: string; onBack: () => void }) {
  const [handle, setHandle] = useState('')
  const [asked, setAsked] = useState<string | null>(null)
  const { busy, problem, attempt } = useTry()
  if (asked) return (
    <Step key="asked" title="Asked">
      <p className="text-sm" role="status">
        If <B>{`@${asked}`}</B> is someone’s handle, they’ll get your request. You’ll be friends once they say yes. Otherwise
        you won’t hear anything.
      </p>
      <button type="button" className="btn btn-primary" onClick={onBack}>Done</button>
    </Step>
  )
  return (
    <form
      className="contents"
      onSubmit={(e) => {
        e.preventDefault()
        attempt(async () => {
          await account.askHandle(handle, name)
          setAsked(handle.trim().toLowerCase())
        })
      }}
    >
      <Step key="ask" title="Ask by handle" onBack={onBack}>
        <p className="text-sm">
          They’ll see that you’re called <B>{name}</B>, and your request waits for them for up to 30 days.
        </p>
        <HandleField label="Their handle" value={handle} onChange={setHandle} />
        {problem}
        <button className="btn btn-primary" disabled={busy || !handle.trim()}>{busy ? 'Asking…' : 'Ask to be friends'}</button>
      </Step>
    </form>
  )
}

/** Get a handle, or give it up. */
export function YourHandle({ handle, name, onBack }: { handle: Handle | null; name: string; onBack: () => void }) {
  const [typed, setTyped] = useState('')
  const [leaving, setLeaving] = useState(false)
  const { busy, problem, attempt } = useTry()
  if (!handle) return (
    <form
      className="contents"
      onSubmit={(e) => {
        e.preventDefault()
        attempt(() => account.claimHandle(typed, name))
      }}
    >
      <Step key="claim" title="Get a handle" onBack={onBack}>
        <p className="text-sm">
          A name friends can ask you by, without a code. Nobody can look up who has one: they can only ask, and hear nothing
          unless you say yes.
        </p>
        <HandleField label="3 to 20 letters, digits or underscores" value={typed} onChange={setTyped} />
        {problem}
        <button className="btn btn-primary" disabled={busy || !typed.trim()}>{busy ? 'Asking…' : 'Get it'}</button>
      </Step>
    </form>
  )
  return (
    <Step key="mine" title={`@${handle.name}`} onBack={onBack}>
      {handle.lost ? (
        <p className="text-sm text-red-500" role="alert">
          The directory no longer takes this device’s word that this handle is yours, so requests don’t reach you.
          {handle.recoverable && ' If another of your devices still has it, open Spacetime there too. Otherwise your recovery words bring it back.'}
        </p>
      ) : (
        <p className="text-sm">
          Tell friends to choose <B>Ask by handle</B> in Friends. Their requests show up there on all your devices.
        </p>
      )}
      {!handle.recoverable && (
        <p className="text-sm">
          Your recovery words can’t bring this handle back, as they’re from before there were handles.
        </p>
      )}
      {problem}
      {leaving ? (
        <div role="alertdialog" aria-label="Give up your handle" className="flex flex-col gap-2">
          <p className="text-sm">
            Nobody can have it for 30 days, you included. After that, anyone can. You keep your friends.
          </p>
          <div className="flex gap-2">
            <button type="button" autoFocus className="btn flex-1" onClick={() => setLeaving(false)}>Keep</button>
            <button
              type="button"
              className="btn btn-danger flex-1"
              disabled={busy}
              onClick={() => attempt(async () => {
                await account.releaseHandle()
                onBack()
              })}
            >
              Give up
            </button>
          </div>
        </div>
      ) : (
        <button type="button" className="btn" onClick={() => setLeaving(true)}>Give up this handle</button>
      )}
    </Step>
  )
}

function AskRow({ ask, name, trier }: { ask: Ask; name: string; trier: Trier }) {
  const [blocking, setBlocking] = useState(false)
  const answer = (how: 'accept' | 'ignore' | 'block') => trier.attempt(() => account.answerAsk(ask.id, how, name))
  return (
    <li className="flex flex-col gap-2 py-3">
      <p className="text-sm"><B>{ask.name}</B> would like to be friends.</p>
      {blocking ? (
        <div role="alertdialog" aria-label={`Block ${ask.name}`} className="flex flex-col gap-2">
          <p className="text-sm">You won’t see requests from them again. They aren’t told. This can’t be undone.</p>
          <div className="flex gap-2">
            <button type="button" autoFocus className="btn flex-1" onClick={() => setBlocking(false)}>Back</button>
            <button type="button" className="btn btn-danger flex-1" disabled={trier.busy} onClick={() => answer('block')}>Block</button>
          </div>
        </div>
      ) : (
        <div className="flex items-center gap-2">
          <button type="button" className="tool" aria-label={`Block ${ask.name}`} onClick={() => setBlocking(true)}>Block</button>
          <button type="button" className="btn h-9 flex-1" aria-label={`Ignore ${ask.name}`} disabled={trier.busy} onClick={() => answer('ignore')}>
            Ignore
          </button>
          <button type="button" className="btn btn-primary h-9 flex-1" aria-label={`Be friends with ${ask.name}`} disabled={!name.trim() || trier.busy} onClick={() => answer('accept')}>
            Be friends
          </button>
        </div>
      )}
    </li>
  )
}

/** Who asked us, and whom we asked. */
export function Asks({ view, name, trier }: { view: Account; name: string; trier: Trier }) {
  const { asks, asked } = view
  useEffect(() => void account.lookForAsks().catch(console.error), [])
  return (
    <>
      {asks.length > 0 && (
        <section aria-label="Requests">
          <ul className="divide-y divide-(--border) border-y border-(--border)">
            {asks.map((a) => <AskRow key={a.id} ask={a} name={name} trier={trier} />)}
          </ul>
          <p className="text-xs pt-2">
            Anyone can go by any name, so be sure it’s them. Friends can see when you have Spacetime open, and what your devices
            are called, and they can call you.
          </p>
        </section>
      )}
      {asked.length > 0 && (
        <ul aria-label="People you asked" className="flex flex-col">
          {asked.map((name) => (
            <li key={name} className="flex items-center gap-2 text-sm">
              <span className="flex-1 min-w-0 truncate">Asked @{name}</span>
              <button
                type="button"
                className="tool -mr-2"
                aria-label={`Stop waiting for @${name}`}
                disabled={trier.busy}
                onClick={() => trier.attempt(() => account.forgetAsking(name))}
              >
                Forget
              </button>
            </li>
          ))}
        </ul>
      )}
    </>
  )
}
