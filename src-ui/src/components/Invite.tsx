import { Check, Copy, UserPlus } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { useDismiss } from '../hooks/useDismiss'
import { studio } from '../lib/studio'

/** A button that opens the session's code, ready to copy. */
export function Invite({ code, prominent }: { code: string; prominent: boolean }) {
  const [open, setOpen] = useState(false)
  const [outcome, setOutcome] = useState<'copied' | 'failed' | null>(null)
  const all = useRef<HTMLDivElement>(null)

  const close = useCallback(() => setOpen(false), [])
  useDismiss(all, open, close)

  useEffect(() => {
    if (!outcome) return
    const t = setTimeout(() => setOutcome(null), 2000)
    return () => clearTimeout(t)
  }, [outcome])

  return (
    <div ref={all} className="relative shrink-0">
      <button
        className={`btn w-10 h-10 p-0! ${prominent ? 'btn-primary' : ''}`}
        aria-label="Invite"
        aria-haspopup="dialog"
        aria-expanded={open}
        title="Invite"
        onClick={() => setOpen(!open)}
      >
        <UserPlus size={18} />
      </button>
      {open && (
        <div
          role="dialog"
          aria-label="Invite"
          className="popover top-0"
        >
          <p className="text-xs">Session code</p>
          <code className="block! select-all break-all text-sm!">{code}</code>
          <button
            autoFocus
            className="btn btn-primary"
            onClick={() => studio.copy(code).then(() => setOutcome('copied'), () => setOutcome('failed'))}
          >
            {outcome === 'copied' ? <Check size={16} /> : <Copy size={16} />}
            <span aria-live="polite">
              {outcome === 'copied' ? 'Copied' : outcome === 'failed' ? 'Couldn’t copy' : 'Copy code'}
            </span>
          </button>
        </div>
      )}
    </div>
  )
}
