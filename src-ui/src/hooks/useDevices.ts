import { useCallback, useEffect, useState } from 'react'
import { studio, type Available, type CameraChoice, type Choice } from '../lib/studio'

const DEFAULTS: Choice = { microphone: null, speaker: null, camera: 'auto' }
const KEY = 'devices'
const CAMERA_KEY = 'camera'

/** The camera to go back to after it's been off. */
function rememberedCamera(): CameraChoice {
  try {
    return JSON.parse(localStorage.getItem(CAMERA_KEY) ?? '"auto"')
  } catch {
    return 'auto'
  }
}

function remembered(): Choice {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? '{}') }
  } catch {
    return DEFAULTS
  }
}

/** Which devices exist and which are in use. The choice outlives the app. */
export function useDevices(ready: boolean) {
  const [available, setAvailable] = useState<Available | null>(null)
  const [choice, setChoice] = useState(remembered)
  const [camera, setCamera] = useState(() => {
    const now = remembered().camera
    return now === 'off' ? rememberedCamera() : now
  })
  const [error, setError] = useState<string | null>(null)

  const refresh = useCallback(() => {
    studio.available().then(setAvailable, (e) => setError(String(e)))
  }, [])

  useEffect(() => {
    // The first studio snapshot should reach the webview before opening native
    // devices, which can wait on OS permissions and hardware startup.
    if (!ready) return
    studio.choose(remembered()).catch((e) => setError(String(e)))
    refresh()
  }, [ready, refresh])

  const choose = useCallback(
    async (change: Partial<Choice>) => {
      const next = { ...choice, ...change }
      setError(null)
      try {
        await studio.choose(next)
        setChoice(next)
        localStorage.setItem(KEY, JSON.stringify(next))
        if (next.camera !== 'off') {
          setCamera(next.camera)
          localStorage.setItem(CAMERA_KEY, JSON.stringify(next.camera))
        }
      } catch (e) {
        setError(String(e))
      }
    },
    [choice],
  )

  // People expect a mirror when they see themselves, but not from the camera on
  // the back of a phone.
  const using =
    typeof camera === 'object' ? available?.cameras.find((c) => c.index === camera.index) : undefined
  const facingMe = !using?.name.startsWith('Back camera')

  return { available, choice, camera, choose, refresh, error, facingMe }
}

export type Devices = ReturnType<typeof useDevices>
