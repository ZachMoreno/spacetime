import { useEffect, useRef } from 'react'
import { loudness } from '../lib/studio'

/** How often a new bar starts. Levels arrive about this often. */
const STEP_MS = 100
/** Bars on each side of the middle one, at most. */
const SIDE = 32
/** Narrowest a bar and its gap get; small tiles show fewer. */
const PITCH = 18
const SMALL_PITCH = 5.3
const GAP = 2
/** From these up, a voice is getting loud, and then too loud. */
const LOUD = 0.72
const TOO_LOUD = 0.86
/** Anyone quieter than this all along is left looking quiet. */
const QUIET = 0.27

/**
 * Someone without a camera, as bars across their whole tile: how loud they are
 * now is in the middle, and moves out to both sides as it gets older. The small
 * ones are also a meter: their colour is the true level, whatever their height.
 */
export function VoiceBars({ level, small = false }: { level: number; small?: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const loud = loudness(level)
  const now = useRef(loud)
  useEffect(() => {
    now.current = loud
  }, [loud])

  useEffect(() => {
    const heard = new Array<number>(SIDE + 1).fill(0)
    const shown = new Array<number>(SIDE + 1).fill(0)
    let peak = QUIET
    let frame = 0
    let last = performance.now()
    let stepped = last
    const draw = (time: number) => {
      frame = requestAnimationFrame(draw)
      const c = canvas.current
      const pen = c?.getContext('2d')
      if (!c || !pen) return

      if (time - stepped >= STEP_MS) {
        // After a pause, such as a hidden window, carry on from here.
        stepped = time - stepped > 5 * STEP_MS ? time : stepped + STEP_MS
        heard.pop()
        heard.unshift(now.current)
        // Fill the tile whether they are near the microphone or far from it.
        peak = Math.max(now.current, QUIET, peak * 0.995)
      }
      const ease = 1 - Math.exp(-(time - last) / 60)
      last = time
      let moved = false
      for (let i = 0; i <= SIDE; i++) {
        const gap = heard[i] - shown[i]
        if (Math.abs(gap) > 0.002) {
          shown[i] += gap * ease
          moved = true
        }
      }

      const scale = window.devicePixelRatio || 1
      const width = Math.round(c.clientWidth * scale)
      const height = Math.round(c.clientHeight * scale)
      if (c.width !== width || c.height !== height) {
        c.width = width
        c.height = height
      } else if (!moved) return

      const side = Math.min(SIDE, Math.max(4, Math.floor((width / scale / (small ? SMALL_PITCH : PITCH) - 1) / 2)))
      const pitch = width / (2 * side + 1)
      const bar = pitch - GAP * scale
      const fade = small ? 0 : 0.35
      const thin = (small ? 2 : 3) * scale
      pen.clearRect(0, 0, width, height)
      for (let i = -side; i <= side; i++) {
        const age = Math.abs(i)
        // Curved so that speech has peaks and dips instead of a solid block.
        const tall = Math.min(1, shown[age] / peak) ** (small ? 1.1 : 1.4) * (1 - (fade * age) / side) * height * (small ? 1 : 0.9)
        const h = Math.max(thin, tall)
        pen.fillStyle =
          small && shown[age] >= TOO_LOUD ? '#ef4444' : small && shown[age] >= LOUD ? '#eab308' : '#dedede'
        pen.beginPath()
        pen.roundRect((i + side) * pitch + (pitch - bar) / 2, (height - h) / 2, bar, h, Math.min(3 * scale, h / 2))
        pen.fill()
      }
    }
    frame = requestAnimationFrame(draw)
    return () => cancelAnimationFrame(frame)
  }, [small])

  return (
    <canvas
      ref={canvas}
      className="absolute inset-0 w-full h-full"
      role="meter"
      aria-label="Level"
      aria-valuenow={Math.round(loud * 100)}
    />
  )
}
