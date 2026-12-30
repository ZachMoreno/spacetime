import { useState } from 'react'
import { account, type Account } from '../lib/account'
import { useTry } from '../hooks/useTry'

/** Friends calling us and how our own call is going, whatever else is on screen. */
export function Calls({ view, busy }: {
  view: Account
  /** Already in a session. */
  busy: boolean
}) {
  const { busy: answering, problem, attempt } = useTry()
  const { calling, ringing } = view
  const [first] = ringing
  const [was, setWas] = useState(first?.call)
  const [failed, setFailed] = useState(false)
  if (was !== first?.call) {
    setWas(first?.call)
    setFailed(false)
  }
  if (!first && !calling) return null
  const answer = (accept: boolean) => {
    setFailed(true)
    attempt(() => account.answerCall(first.call, accept, localStorage.getItem('name')?.trim() || 'Guest'))
  }
  return (
    <div className="shrink-0 flex flex-col divide-y divide-(--border) border-b border-(--border) bg-(--accent-bg) text-left">
      {first && (
        <div className="flex flex-wrap items-center gap-2 px-4 py-2" role="alert" aria-label="Incoming call">
          <p className="flex-1 min-w-40 text-sm wrap-anywhere">
            <b className="font-medium text-(--text-h)">{first.name}</b> is calling.
            {busy && ' Leave this session to answer.'}
          </p>
          {failed && problem}
          <button type="button" className="btn h-9" disabled={answering} onClick={() => answer(false)}>Decline</button>
          {!busy && (
            <button type="button" className="btn btn-primary h-9" disabled={answering} onClick={() => answer(true)}>
              Answer
            </button>
          )}
        </div>
      )}
      {calling && (
        <div className="flex flex-wrap items-center gap-2 px-4 py-2" role="status">
          <p className="flex-1 min-w-40 text-sm wrap-anywhere">
            {calling.state === 'ringing' && <>Calling <b className="font-medium text-(--text-h)">{calling.name}</b>…</>}
            {calling.state === 'declined' && `${calling.name} can’t come just now.`}
            {calling.state === 'unanswered' && `${calling.name} didn’t answer.`}
          </p>
          <button type="button" className="btn h-9" onClick={() => account.stopCalling().catch(console.error)}>
            {calling.state === 'ringing' ? 'Stop calling' : 'OK'}
          </button>
        </div>
      )}
    </div>
  )
}
