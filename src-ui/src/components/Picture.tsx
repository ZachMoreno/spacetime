import { useEffect, useRef } from 'react'
import { newViewer, pictureUrl } from '../lib/studio'

const feeds = new Map<string, { viewers: Set<HTMLCanvasElement>; stop: () => void }>()

function draw(on: HTMLCanvasElement, what: CanvasImageSource, width: number, height: number) {
  if (on.width !== width) on.width = width
  if (on.height !== height) on.height = height
  // A phone held upright; the styles then don't crop it to a wide space.
  on.toggleAttribute('data-upright', height > width)
  on.getContext('2d')?.drawImage(what, 0, 0)
}

/**
 * Keep drawing someone's pictures on `canvas`. Each can only be fetched once, so
 * everywhere that shows them shares them. The next is requested once the last
 * has been drawn, so a busy window shows fewer frames instead of older ones. One
 * that's hidden shows none: what's drawn there piles up in memory until it's back.
 */
function watch(id: string, canvas: HTMLCanvasElement): () => void {
  let feed = feeds.get(id)
  if (!feed) {
    const viewers = new Set<HTMLCanvasElement>()
    let stopped = false
    let retry: ReturnType<typeof setTimeout>
    let turn = 0
    const image = new Image()
    const viewer = newViewer()
    const next = () => {
      if (!stopped) image.src = pictureUrl(id, viewer)
    }
    image.onload = () => {
      const { naturalWidth: width, naturalHeight: height } = image
      if (width > 0) viewers.forEach((v) => draw(v, image, width, height))
      turn = requestAnimationFrame(next)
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
        cancelAnimationFrame(turn)
      },
    }
    feeds.set(id, feed)
    next()
  }
  const { viewers, stop } = feed
  // While paused, the next picture could be a long time coming.
  const [other] = viewers
  if (other) draw(canvas, other, other.width, other.height)
  viewers.add(canvas)
  return () => {
    viewers.delete(canvas)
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

  useEffect(() => (canvas.current ? watch(id, canvas.current) : undefined), [id])

  return (
    <canvas
      ref={canvas}
      className={`absolute inset-0 w-full h-full ${whole ? 'object-contain' : 'picture-fill'}`}
      style={mirrored ? { transform: 'scaleX(-1)' } : undefined}
    />
  )
}
