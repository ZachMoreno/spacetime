import { listen } from '@tauri-apps/api/event'
import { useEffect, useState } from 'react'
import { account, type Account } from '../lib/account'

/** Who this device is. Null until that's known. */
export function useAccount(): Account | null {
  const [view, setView] = useState<Account | null>(null)
  useEffect(() => {
    let stopped = false
    let heard = false
    const unlisten = listen<Account>('account', ({ payload }) => {
      heard = true
      if (!stopped) setView(payload)
    })
    // Asked once listening, so that no change falls in between.
    unlisten
      .then(account.view)
      .then((v) => {
        if (!stopped && !heard) setView(v)
      })
      .catch((e) => console.debug('Waiting for the account', e))
    return () => {
      stopped = true
      unlisten.then((stop) => stop()).catch(() => {})
    }
  }, [])
  return view
}
