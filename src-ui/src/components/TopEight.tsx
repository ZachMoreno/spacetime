import { ArrowDown, ArrowUp, Plus, X } from 'lucide-react'
import type { Friend } from '../lib/account'
import { TOP } from '../lib/page'

/** Choosing who is on your Top 8, and in which order. */
export function TopEight({ friends, top, onTop, hidden, onHidden, missing }: {
  friends: Friend[]
  /** Their ids, first to last. */
  top: string[]
  onTop: (top: string[]) => void
  /** Only for yourself. */
  hidden: boolean
  onHidden: (hidden: boolean) => void
  /** The page has nowhere to put it. */
  missing: boolean
}) {
  const on = top.flatMap((id) => friends.find((f) => f.person === id) ?? [])
  const ids = on.map((f) => f.person)
  const rest = friends.filter((f) => !ids.includes(f.person))
  const free = rest.filter((f) => f.listed)
  const move = (at: number, by: number) => {
    const next = [...ids]
    next.splice(at + by, 0, ...next.splice(at, 1))
    onTop(next)
  }
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="text-xs mb-1">Top 8</legend>
      {on.length > 0 && (
        <ol className="flex flex-col divide-y divide-(--border) border-y border-(--border)">
          {on.map((f, i) => (
            <li key={f.person} className="flex items-center gap-1 py-1">
              <span className="w-5 text-sm tabular-nums" aria-hidden>{i + 1}</span>
              <span className="flex-1 min-w-0 flex flex-col">
                <span className="truncate text-sm font-medium text-(--text-h)" title={f.name}>{f.name}</span>
                {!f.listed && (
                  <span className="text-xs">{f.listed === false ? 'Chose not to be in Top 8s, so isn’t shown' : 'Not shown until they update Spacetime'}</span>
                )}
              </span>
              <button type="button" className="tool" aria-label={`Move ${f.name} up`} title="Up" disabled={i === 0} onClick={() => move(i, -1)}>
                <ArrowUp size={16} />
              </button>
              <button type="button" className="tool" aria-label={`Move ${f.name} down`} title="Down" disabled={i === on.length - 1} onClick={() => move(i, 1)}>
                <ArrowDown size={16} />
              </button>
              <button type="button" className="tool" aria-label={`Take ${f.name} off`} title="Take off" onClick={() => onTop(ids.filter((id) => id !== f.person))}>
                <X size={16} />
              </button>
            </li>
          ))}
        </ol>
      )}
      {on.length < TOP && free.length > 0 && (
        <div className="flex flex-wrap gap-2 max-h-40 overflow-auto">
          {free.map((f) => (
            <button key={f.person} type="button" className="btn h-9 max-w-full" aria-label={`Add ${f.name} to your Top 8`} onClick={() => onTop([...ids, f.person])}>
              <Plus size={16} className="shrink-0" aria-hidden />
              <span className="truncate">{f.name}</span>
            </button>
          ))}
        </div>
      )}
      {friends.length === 0 && <p className="text-xs">Add friends first, then choose up to eight.</p>}
      {on.length < TOP && free.length < rest.length && (
        <p className="text-xs">Someone missing? They may need a newer Spacetime, or chose not to be in Top 8s.</p>
      )}
      {on.length > 0 && missing && (
        <p className="text-xs">Your HTML has no {'{{top8}}'}, so it isn’t on your page yet.</p>
      )}
      {on.length > 0 && (
        <label className="flex items-center gap-3 text-sm">
          <input type="checkbox" className="accent-(--accent)" checked={!hidden} onChange={(e) => onHidden(!e.target.checked)} />
          <span className="font-medium text-(--text-h)">Show my Top 8 to friends</span>
        </label>
      )}
    </fieldset>
  )
}
