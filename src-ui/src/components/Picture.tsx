import { useEffect, useRef } from 'react'
import { pictureUrl } from '../lib/studio'

/**
 * Someone's live video. Each frame is requested once the last has been drawn,
 * so a busy window shows fewer frames instead of older ones.
 */
export function Picture({
  id,
  mirrored = false,
  whole = false,
}: {
  id: string
  mirrored?: boolean
  /** Fit all of it in, rather than filling the space. */
  whole?: boolean
}) {
  const canvas = useRef<HTMLCanvasElement>(null)

  useEffect(() => {
    let stopped = false
    let retry: ReturnType<typeof setTimeout>
    const image = new Image()
    const next = () => {
      if (!stopped) image.src = pictureUrl(id)
    }
    image.onload = () => {
      const c = canvas.current
      if (c && image.naturalWidth > 0) {
        if (c.width !== image.naturalWidth) c.width = image.naturalWidth
        if (c.height !== image.naturalHeight) c.height = image.naturalHeight
        c.getContext('2d')?.drawImage(image, 0, 0)
      }
      next()
    }
    // No picture yet.
    image.onerror = () => {
      retry = setTimeout(next, 100)
    }
    next()
    return () => {
      stopped = true
      clearTimeout(retry)
    }
  }, [id])

  return (
    <canvas
      ref={canvas}
      className={`absolute inset-0 w-full h-full ${whole ? 'object-contain' : 'object-cover'}`}
      style={mirrored ? { transform: 'scaleX(-1)' } : undefined}
    />
  )
}
