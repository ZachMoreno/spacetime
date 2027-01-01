import { useEffect, useRef } from 'react'

const clamp = (v: number) => Math.min(1, Math.max(0, v))
const mix = (a: number, b: number, t: number) => a + (b - a) * t
const ease = (t: number) => t * t * (3 - 2 * t)

const RINGS = 30
const SHRINK = 0.865

/** Something like a person talking: how loud, from 0 to 1. */
function speech(t: number) {
  const turn = ((t % 8.8) + 8.8) % 8.8
  const gate = ease(clamp(turn / 0.25)) * ease(clamp((4.5 - turn) / 0.4))
  const pause = mix(0.12, 1, ease(clamp((Math.sin(t * 1.9) + 0.9) / 0.4)))
  return gate * pause * (0.2 + 0.85 * (Math.sin(t * 4.6) * Math.cos(t * 1.7)) ** 2)
}

/**
 * The logo without end, as on the website (`mouth` in `site/draw.js`): circles
 * inside circles, all touching at one point, swelling as if someone's talking.
 */
export function Mark({ className = '' }: { className?: string }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const on = canvas.current
    const pen = on?.getContext('2d')
    if (!on || !pen) return
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches
    const { color } = getComputedStyle(on)
    // Either of the two people on the website.
    const [ice, ember] = matchMedia('(prefers-color-scheme: dark)').matches
      ? ['rgb(143 211 244)', 'rgb(255 155 106)']
      : ['rgb(20 110 160)', 'rgb(200 80 20)']
    const tint = Math.random() < 0.5 ? ice : ember
    const scale = Math.min(window.devicePixelRatio || 1, 2)
    const side = on.clientWidth
    on.width = on.height = Math.round(side * scale)
    pen.scale(scale, scale)
    // Room for the biggest circle at its loudest.
    const size = side * 0.43
    let frame = 0
    const draw = (t: number) => {
      pen.clearRect(0, 0, side, side)
      const flow = (t * 0.55) % 1
      for (let i = 0; i < RINGS; i++) {
        const depth = i + 1 - flow
        // Louder rings swell, one after another.
        const r = size * SHRINK ** depth * (1 + 0.13 * speech(t - (RINGS - i) * 0.022))
        pen.globalAlpha = clamp(depth / 3) * clamp((RINGS - depth) / 8) * (i % 4 ? 0.42 : 0.95)
        pen.strokeStyle = i % 4 ? color : tint
        pen.lineWidth = mix(1.9, 0.8, i / RINGS)
        pen.beginPath()
        pen.arc(side / 2 + size - r, side / 2, r, 0, 2 * Math.PI)
        pen.stroke()
      }
    }
    if (still) return draw(2.2)
    const from = performance.now()
    const next = (now: number) => {
      draw(Math.max(0, now - from) / 1000 + 0.2)
      frame = requestAnimationFrame(next)
    }
    frame = requestAnimationFrame(next)
    return () => cancelAnimationFrame(frame)
  }, [])
  return <canvas ref={canvas} className={`mark ${className}`} aria-hidden />
}
