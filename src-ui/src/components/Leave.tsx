import { PhoneOff } from 'lucide-react'
import { useCallback, useRef, useState } from 'react'
import { useDismiss } from '../hooks/useDismiss'
import { studio, unfinished, type Session, type Snapshot } from '../lib/studio'

/** Leaves the session. A host who'd lose guests' files by it is asked first. */
export function Leave({ snapshot, session, below = false }: {
  snapshot: Snapshot
  session: Session
  /** In the row below everyone, rather than in the rail. */
  below?: boolean
}) {
  const [confirming, setConfirming] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const all = useRef<HTMLDivElement>(null)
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
    <div ref={all} className="relative shrink-0">
      <button
        className={below ? 'btn size-10 p-0! text-red-500!' : 'rail-btn text-red-500!'}
        aria-label={name}
        title={name}
        disabled={busy}
        onClick={() => (risky ? setConfirming(!confirming) : leave())}
      >
        <PhoneOff size={18} />
      </button>
      {(asking || error) && (
        <div role="alertdialog" aria-label={name} className={`popover ${below ? 'right-0! bottom-[calc(100%+12px)]' : 'bottom-0'}`}>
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
