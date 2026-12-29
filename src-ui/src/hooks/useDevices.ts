import { useCallback, useEffect, useState } from 'react'
import { studio, type Available, type Choice } from '../lib/studio'

const DEFAULTS: Choice = { microphone: null, speaker: null, camera: 'auto' }
const KEY = 'devices'

function remembered(): Choice {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? '{}') }
  } catch {
    return DEFAULTS
  }
}

/** Which devices exist and which are in use. The choice outlives the app. */
export function useDevices() {
  const [available, setAvailable] = useState<Available | null>(null)
  const [choice, setChoice] = useState(remembered)
  const [error, setError] = useState<string | null>(null)

  const refresh = useCallback(() => {
    studio.available().then(setAvailable, (e) => setError(String(e)))
  }, [])

  useEffect(() => {
    studio.choose(remembered()).catch((e) => setError(String(e)))
    refresh()
  }, [refresh])

  const choose = useCallback(
    async (change: Partial<Choice>) => {
      const next = { ...choice, ...change }
      setError(null)
      try {
        await studio.choose(next)
        setChoice(next)
        localStorage.setItem(KEY, JSON.stringify(next))
      } catch (e) {
        setError(String(e))
      }
    },
    [choice],
  )

  // People expect a mirror when they see themselves, but not from the camera on
  // the back of a phone.
  const { camera } = choice
  const using =
    typeof camera === 'object' ? available?.cameras.find((c) => c.index === camera.index) : undefined
  const facingMe = !using?.name.startsWith('Back camera')

  return { available, choice, choose, refresh, error, facingMe }
}

export type Devices = ReturnType<typeof useDevices>
