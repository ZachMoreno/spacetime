import { useState } from 'react'
import { sentence } from '../lib/steps'

/** Runs one thing at a time, and keeps what went wrong. */
export function useTry() {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const attempt = async (what: () => Promise<unknown>) => {
    setBusy(true)
    setError(null)
    try {
      await what()
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }
  const problem = error && <p className="text-sm text-red-500 wrap-anywhere" role="alert">{sentence(error)}</p>
  return { busy, problem, attempt }
}

export type Trier = ReturnType<typeof useTry>
