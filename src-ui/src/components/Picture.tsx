import { useEffect, useRef } from 'react'
import { pictureUrl } from '../lib/studio'

type Show = (image: HTMLImageElement) => void
const feeds = new Map<string, { viewers: Set<Show>; stop: () => void }>()

/**
 * Hand each of someone's pictures to `show`. Each can only be fetched once, so
 * everywhere that shows them shares them. The next is requested once the last
 * has been drawn, so a busy window shows fewer frames instead of older ones.
 */
function watch(id: string, show: Show): () => void {
  let feed = feeds.get(id)
  if (!feed) {
    const viewers = new Set<Show>()
    let stopped = false
    let retry: ReturnType<typeof setTimeout>
    const image = new Image()
    const next = () => {
      if (!stopped) image.src = pictureUrl(id)
    }
    image.onload = () => {
      if (image.naturalWidth > 0) viewers.forEach((v) => v(image))
      next()
    }
    // No picture yet.
    image.onerror = () => {
      retry = setTimeout(next, 100)
    }
    feed = {
      viewers,
      stop: () => {
        stopped = true
        clearTimeout(retry)
      },
    }
    feeds.set(id, feed)
    next()
  }
  const { viewers, stop } = feed
  viewers.add(show)
  return () => {
    viewers.delete(show)
    if (viewers.size) return
    stop()
    feeds.delete(id)
  }
}

/** Someone's live video. */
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

  useEffect(
    () =>
      watch(id, (image) => {
        const c = canvas.current
        if (!c) return
        if (c.width !== image.naturalWidth) c.width = image.naturalWidth
        if (c.height !== image.naturalHeight) c.height = image.naturalHeight
        c.getContext('2d')?.drawImage(image, 0, 0)
      }),
    [id],
  )

  return (
    <canvas
      ref={canvas}
      className={`absolute inset-0 w-full h-full ${whole ? 'object-contain' : 'object-cover'}`}
      style={mirrored ? { transform: 'scaleX(-1)' } : undefined}
    />
  )
}
