import type { ReactNode } from 'react'

export interface Tab<Id extends string> {
  id: Id
  label: string
  /** Something small after the label, such as a count. */
  extra?: ReactNode
}

/** Tabs with a pill behind the chosen one, which slides to the next. */
export function PillTabs<Id extends string>({ tabs, chosen, onChoose, label }: {
  tabs: Tab<Id>[]
  chosen: Id
  onChoose: (id: Id) => void
  label: string
}) {
  const at = tabs.findIndex((t) => t.id === chosen)
  return (
    <div
      role="tablist"
      aria-label={label}
      className="pill-tabs"
      style={{ gridTemplateColumns: `repeat(${tabs.length}, 1fr)` }}
      onKeyDown={(e) => {
        const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
        if (!step) return
        const next = tabs[(at + step + tabs.length) % tabs.length]
        onChoose(next.id)
        document.getElementById(`tab-${next.id}`)?.focus()
      }}
    >
      <span
        className="pill-tabs-highlight"
        style={{ width: `${100 / tabs.length}%`, transform: `translateX(${100 * at}%)` }}
        aria-hidden
      />
      {tabs.map(({ id, label, extra }) => (
        <button
          key={id}
          type="button"
          role="tab"
          id={`tab-${id}`}
          aria-controls={`panel-${id}`}
          aria-selected={id === chosen}
          tabIndex={id === chosen ? 0 : -1}
          onClick={() => onChoose(id)}
        >
          <span className="truncate">{label}</span>
          {extra}
        </button>
      ))}
    </div>
  )
}
