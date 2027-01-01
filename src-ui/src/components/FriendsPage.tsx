import { ArrowLeft, X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import type { Friend } from '../lib/account'
import { htmlOf, pages, type Page, type Topped } from '../lib/page'
import { sentence } from '../lib/steps'
import { PageFrame } from './PageFrame'

/** A friend's page, in the whole window. The bar is ours, so that no page can
 *  pass for someone else's. */
export function FriendsPage({ friend: first, friends, onClose }: {
  friend: Friend
  /** Everyone whose page a Top 8 could lead to. */
  friends: Friend[]
  onClose: () => void
}) {
  /** Who was pressed on a Top 8, one after another. */
  const [trail, setTrail] = useState<string[]>([])
  const at = trail.at(-1)
  const friend = friends.find((f) => f.person === at) ?? first
  const dialog = useRef<HTMLDialogElement>(null)
  const [page, setPage] = useState<(Page & { top8: Topped[]; of: string }) | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const { person, name, page: version } = friend
  useEffect(() => {
    const it = dialog.current
    it?.showModal()
    return () => it?.close()
  }, [])
  useEffect(() => {
    let stopped = false
    pages.of(person).then(
      (p) => {
        if (stopped) return
        setPage({ ...p, of: person })
        setProblem(null)
      },
      (e) => !stopped && setProblem(String(e)),
    )
    return () => {
      stopped = true
      setProblem(null)
    }
  }, [person, version])
  // Never one's page under another's name.
  const shown = page?.of === person ? page : null
  return (
    <dialog
      ref={dialog}
      aria-label={`${name}’s page`}
      className="m-0 w-dvw h-dvh max-w-none max-h-none p-0 text-left text-(--text) bg-(--bg) open:flex flex-col pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)]"
      onCancel={(e) => {
        e.preventDefault()
        onClose()
      }}
    >
      <div className="flex items-center gap-3 px-4 py-2 border-b border-(--border)">
        {at && (
          <button type="button" className="tool -ml-2" aria-label="Back" title="Back" onClick={() => setTrail(trail.slice(0, -1))}>
            <ArrowLeft size={18} />
          </button>
        )}
        {shown?.picture && <img src={shown.picture} alt="" className="size-9 rounded-full object-cover" />}
        <div className="flex-1 min-w-0">
          <h2 className="m-0! text-sm! font-semibold! truncate" title={name}>{name}</h2>
          <p className="text-xs">Your friend’s page</p>
        </div>
        <button type="button" className="tool -mr-2" aria-label="Close" title="Close" onClick={onClose}>
          <X size={18} />
        </button>
      </div>
      {problem ? (
        <p className="p-4 text-sm text-red-500 wrap-anywhere" role="alert">{sentence(problem)}</p>
      ) : shown && (
        <PageFrame
          key={person}
          html={htmlOf(shown)}
          name={name}
          page={shown}
          top={shown.top8}
          onFriend={(next) => setTrail([...trail, next])}
          onEscape={onClose}
        />
      )}
    </dialog>
  )
}
