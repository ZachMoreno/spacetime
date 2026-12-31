import { BadgeCheck, Check, Copy, TriangleAlert } from 'lucide-react'
import { useEffect, useState } from 'react'
import { useTry } from '../hooks/useTry'
import { account as you, type Account } from '../lib/account'
import { whoKnocks } from '../lib/knocks'
import { studio, type Session } from '../lib/studio'
import { Avatar } from './Avatar'

/** The code that brings people to the door, and who is at it. */
export function Invite({ session, account }: { session: Session; account: Account | null }) {
  const { code, hosting, knocks } = session
  const online = (hosting && account?.friends.filter((f) => f.online)) || []
  const calling = account?.calling?.state === 'ringing'
  const { busy, problem, attempt } = useTry()
  const [outcome, setOutcome] = useState<'copied' | 'failed' | null>(null)
  /** All of the code, and not just how it begins. */
  const [whole, setWhole] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!outcome) return
    const t = setTimeout(() => setOutcome(null), 2000)
    return () => clearTimeout(t)
  }, [outcome])

  const copy = async () => {
    try {
      await studio.copy(code)
      setOutcome('copied')
    } catch {
      setOutcome('failed')
      // They'll have to copy it by hand.
      setWhole(true)
    }
  }

  const answer = async (id: string, admit: boolean) => {
    setError(null)
    try {
      await studio.answer(id, admit)
    } catch (e) {
      setError(String(e))
    }
  }

  return (
    <div className="flex-1 min-h-0 overflow-auto p-4 flex flex-col gap-6 text-left">
      <section className="flex flex-col gap-2" aria-label="Invite code">
        <h2 className="m-0! text-xs! font-normal! tracking-normal! text-(--text)!">Invite code</h2>
        {/* All of it takes two lines, and leaves no room beside it. */}
        <div className={`flex gap-2 ${whole ? 'flex-col' : ''}`}>
          {whole ? (
            <code className="block! select-all break-all text-sm!">{code}</code>
          ) : (
            <button
              className="flex-1 min-w-0 text-left cursor-pointer rounded-(--corner) focus-visible:outline-2 focus-visible:outline-(--accent)"
              aria-label="Show the whole invite code"
              title="Show all of it"
              onClick={() => setWhole(true)}
            >
              <code className="flex! items-center h-full select-none text-sm!">{code.slice(0, 4)}…</code>
            </button>
          )}
          <button className={`btn ${whole ? '' : 'w-32'}`} onClick={copy}>
            {outcome === 'copied' ? <Check size={16} /> : <Copy size={16} />}
            <span aria-live="polite">
              {outcome === 'copied' ? 'Copied' : outcome === 'failed' ? 'Couldn’t copy' : 'Copy code'}
            </span>
          </button>
        </div>
        <p className="text-xs">
          {hosting
            ? 'People with this code can ask to join. You decide who gets in.'
            : 'People with this code can ask to join. The host decides who gets in.'}
        </p>
      </section>
      {online.length > 0 && (
        <section className="flex flex-col gap-3" aria-label="Friends online">
          <h2 className="m-0! text-xs! font-normal! tracking-normal! text-(--text)!">Friends online</h2>
          <ul className="flex flex-col gap-3">
            {online.map((f) => (
              <li key={f.person} className="flex items-center gap-2">
                <p className="flex-1 min-w-0 truncate text-sm font-medium text-(--text-h)" title={f.name}>{f.name}</p>
                <button
                  className="btn h-9 px-3!"
                  aria-label={`Call ${f.name}`}
                  disabled={calling || busy}
                  onClick={() => attempt(() => you.call(f.person, session.name))}
                >
                  Call
                </button>
              </li>
            ))}
          </ul>
          <p className="text-xs">They come straight in when they answer.</p>
          {problem}
        </section>
      )}
      {error && <p className="text-sm text-red-500" role="alert">{error}</p>}
      {knocks.length > 0 && (
        <section className="flex flex-col gap-4" aria-label="Waiting to join">
          <h2 className="m-0! text-xs! font-normal! tracking-normal! text-(--text)!">Waiting to join</h2>
          <ul className="flex flex-col gap-4">
            {knocks.map((k) => {
              const { name, friend, alias, like } = whoKnocks(k, account?.friends ?? [])
              return (
                <li key={k.id} className="flex flex-col gap-2">
                  <div className="flex items-center gap-2">
                    <Avatar name={name} picture={null} level={0} away />
                    <p className="flex-1 min-w-0 text-sm font-medium text-(--text-h) wrap-anywhere line-clamp-2" title={name}>
                      {name}
                    </p>
                    <button className="btn h-9 px-3!" aria-label={`Turn ${name} away`} onClick={() => answer(k.id, false)}>
                      Deny
                    </button>
                    <button className="btn btn-primary h-9 px-3!" aria-label={`Let ${name} in`} onClick={() => answer(k.id, true)}>
                      Admit
                    </button>
                  </div>
                  {friend && (
                    <p className="flex gap-1.5 text-xs text-green-600 dark:text-green-500 wrap-anywhere">
                      <BadgeCheck size={14} className="shrink-0 mt-px" aria-hidden />
                      Confirmed: your friend{alias && `, here as “${alias}”`}
                    </p>
                  )}
                  {like && (
                    <p className="flex gap-1.5 text-xs text-amber-500 wrap-anywhere">
                      <TriangleAlert size={14} className="shrink-0 mt-px" aria-hidden />
                      {friend
                        ? `You have another friend called ${like}. This isn’t them.`
                        : `Not confirmed as your friend ${like}. Anyone can use that name.`}
                    </p>
                  )}
                </li>
              )
            })}
          </ul>
        </section>
      )}
    </div>
  )
}
