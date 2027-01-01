import { ExternalLink } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { GOES, pages, render, RULES, TO_FRIEND, type Page, type Topped } from '../lib/page'
import { useTry } from '../hooks/useTry'

/**
 * Someone's page, which can't do anything but be looked at. It's the frame's
 * rules that stop scripts: with the sandbox doing it, Safari's engine doesn't let
 * us see which link was pressed either.
 */
export function PageFrame({ html, name, page, top, onFriend, onEscape }: {
  html: string
  name: string
  page: Page
  top: Topped[]
  /** Someone on the Top 8 was pressed, who has a page too. */
  onFriend?: (person: string) => void
  /** Pressed while the page has the keyboard. */
  onEscape?: () => void
}) {
  const frame = useRef<HTMLIFrameElement>(null)
  /** The rules are in force, so there can be something under them. */
  const [ready, setReady] = useState(false)
  const [leaving, setLeaving] = useState<string | null>(null)
  const { busy, problem, attempt } = useTry()
  const latest = useRef({ top, onFriend, onEscape })
  useEffect(() => {
    latest.current = { top, onFriend, onEscape }
  })

  useEffect(() => {
    const inside = frame.current?.contentDocument
    if (!ready || !inside) return
    const at = inside.scrollingElement?.scrollTop ?? 0
    const made = render(html, name, page, top)
    inside.replaceChild(inside.importNode(made.documentElement, true), inside.documentElement)
    inside.scrollingElement?.scrollTo(0, at)
  }, [ready, html, name, page, top])

  const listen = () => {
    const inside = frame.current?.contentDocument
    if (!inside) return
    const follow = (e: Event) => {
      const link = (e.target as Element | null)?.closest?.(`[${GOES}]`)
      if (!link) return
      e.preventDefault()
      const goes = link.getAttribute(GOES)!
      if (!goes.startsWith('#')) return setLeaving(goes)
      if (goes.startsWith(TO_FRIEND)) {
        const { top, onFriend } = latest.current
        const person = top[Number(goes.slice(TO_FRIEND.length))]?.person
        if (person) onFriend?.(person)
        return
      }
      const id = goes.slice(1)
      if (id) inside.getElementById(id)?.scrollIntoView()
      else inside.scrollingElement?.scrollTo(0, 0)
    }
    inside.addEventListener('click', follow)
    inside.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') follow(e)
      if (e.key === 'Escape') latest.current.onEscape?.()
    })
    setReady(true)
  }

  return (
    <div className="relative flex flex-1 min-h-0 min-w-0">
      <iframe
        ref={frame}
        className="flex-1 min-w-0 border-0 bg-white"
        title={`${name}’s page`}
        sandbox="allow-same-origin allow-scripts"
        srcDoc={RULES}
        onLoad={listen}
      />
      {leaving && (
        <div
          role="alertdialog"
          aria-label="Open this link?"
          className="absolute inset-x-3 bottom-3 mx-auto max-w-md flex flex-col gap-3 p-4 text-left text-sm text-(--text) bg-(--bg) border border-(--border) rounded-(--corner-lg) shadow-(--shadow)"
        >
          <p>This goes to</p>
          <p className="font-medium text-(--text-h) wrap-anywhere line-clamp-4" title={leaving}>{leaving}</p>
          {problem}
          <div className="flex gap-2">
            <button type="button" className="btn flex-1" onClick={() => setLeaving(null)}>Stay here</button>
            <button
              type="button"
              autoFocus
              className="btn btn-primary flex-1"
              disabled={busy}
              onClick={() => attempt(() => pages.openLink(leaving).then(() => setLeaving(null)))}
            >
              <ExternalLink size={16} aria-hidden />
              Open in browser
            </button>
          </div>
        </div>
      )}
    </div>
  )
}
