import { PhoneOff } from 'lucide-react'
import { useCallback, useRef, useState } from 'react'
import { useDismiss } from '../hooks/useDismiss'
import { studio, unfinished, type Session, type Snapshot } from '../lib/studio'

/** Its size, and where its question opens. */
const PLACES = {
  rail: ['size-[54px]', 'bottom-0'],
  row: ['size-10', 'right-0! bottom-[calc(100%+12px)]'],
  panel: ['size-9', 'right-0! top-[calc(100%+8px)]'],
}

/** Leaves the session. A host who'd lose guests' files by it is asked first. */
export function Leave({ snapshot, session, place = 'rail', className = '' }: {
  snapshot: Snapshot
  session: Session
  /** Under the rail, in the row below everyone, or on top of the panels. */
  place?: keyof typeof PLACES
  className?: string
}) {
  const [confirming, setConfirming] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const all = useRef<HTMLDivElement>(null)
  const [size, opens] = PLACES[place]
  const { hosting } = session
  const { recording } = snapshot
  const waitingFor = hosting ? unfinished(snapshot.files) : []
  // Ending it now would cut off files still on their way.
  const risky = hosting && (recording || waitingFor.length > 0)
  const asking = confirming && risky
  const close = useCallback(() => {
    setConfirming(false)
    setError(null)
  }, [])
  useDismiss(all, asking || error !== null, close)

  const leave = async () => {
    setBusy(true)
    setError(null)
    try {
      await studio.leave()
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }
  const name = hosting ? 'End session' : 'Leave'
  return (
    <div ref={all} className={`relative shrink-0 ${className}`}>
      <button
        className={`btn p-0! rounded-full! text-red-500! ${size}`}
        aria-label={name}
        title={name}
        disabled={busy}
        onClick={() => (risky ? setConfirming(!confirming) : leave())}
      >
        <PhoneOff size={18} />
      </button>
      {(asking || error) && (
        <div role="alertdialog" aria-label={name} className={`popover ${opens}`}>
          {error && <p className="text-sm text-red-500">{error}</p>}
          {asking && (
            <>
              <p className="text-sm">
                {recording
                  ? 'This stops the recording before guests finish sending.'
                  : `Files from ${waitingFor.join(', ')} are incomplete.`}
              </p>
              <div className="flex gap-2">
                <button autoFocus className="btn flex-1" onClick={close}>
                  Stay
                </button>
                <button className="btn btn-danger flex-1" disabled={busy} onClick={leave}>
                  End anyway
                </button>
              </div>
            </>
          )}
        </div>
      )}
    </div>
  )
}
