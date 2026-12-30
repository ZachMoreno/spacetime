// What the pages draw with. No libraries, and nothing leaves them.
'use strict'

const calm = matchMedia('(prefers-reduced-motion: reduce)')
const $ = (id) => document.getElementById(id)
const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v))
const mix = (a, b, t) => a + (b - a) * t
const ease = (t) => t * t * (3 - 2 * t)
const ICE = [143, 211, 244]
const EMBER = [255, 155, 106]
const PAPER = '#dfe8ed'
const rgba = (c, a) => `rgba(${c[0]},${c[1]},${c[2]},${a})`

/**
 * Calls `draw(pen, width, height, seconds)` while the canvas is in view. Returns
 * a way to draw once more, for those who have motion turned off.
 */
function animate(canvas, draw) {
  const pen = canvas.getContext('2d')
  let wanted = false
  let queued = false
  const frame = (ms) => {
    queued = false
    const scale = Math.min(devicePixelRatio || 1, 2)
    const w = canvas.clientWidth
    const h = canvas.clientHeight
    if (canvas.width !== Math.round(w * scale) || canvas.height !== Math.round(h * scale)) {
      canvas.width = Math.round(w * scale)
      canvas.height = Math.round(h * scale)
    }
    pen.setTransform(scale, 0, 0, scale, 0, 0)
    pen.clearRect(0, 0, w, h)
    // Those who'd rather not have motion get one good moment, held still.
    draw(pen, w, h, calm.matches ? 2.2 : ms / 1000)
    if (!calm.matches) ask()
  }
  const ask = () => {
    if (wanted && !queued) {
      queued = true
      requestAnimationFrame(frame)
    }
  }
  new IntersectionObserver(([e]) => {
    wanted = e.isIntersecting
    ask()
  }).observe(canvas)
  addEventListener('resize', ask)
  calm.addEventListener('change', ask)
  return ask
}

/** Something like two people taking turns: how loud `who` is, from 0 to 1. */
function speech(t, who) {
  const turn = (((t + (who ? 4.4 : 0)) % 8.8) + 8.8) % 8.8
  const gate = ease(clamp(turn / 0.25)) * ease(clamp((4.5 - turn) / 0.4))
  const pause = mix(0.12, 1, ease(clamp((Math.sin(t * 1.9 + who * 2) + 0.9) / 0.4)))
  const syllable = (Math.sin(t * 4.6 + who) * Math.cos(t * 1.7 + who * 2.4)) ** 2
  return gate * pause * (0.2 + 0.85 * syllable)
}

/** The logo without end: circles inside circles, all touching at one point. */
function mouth(pen, x, y, size, side, t, level, colour, strength = 1) {
  const RINGS = 30
  const SHRINK = 0.865
  const flow = (t * 0.55) % 1
  for (let i = 0; i < RINGS; i++) {
    const depth = i + 1 - flow
    // Louder rings swell, one after another.
    const r = size * SHRINK ** depth * (1 + 0.13 * level(t - (RINGS - i) * 0.022))
    const shown = clamp(depth / 3) * clamp((RINGS - depth) / 8)
    pen.beginPath()
    pen.arc(x - side * r, y, r, 0, 2 * Math.PI)
    pen.lineWidth = mix(1.9, 0.8, i / RINGS)
    pen.strokeStyle = rgba(i % 4 ? [244, 248, 250] : colour, strength * shown * (i % 4 ? 0.42 : 0.95))
    pen.stroke()
  }
}

/** Voices on their way between the two mouths, as a bundle of strings. */
function strings(pen, from, to, y, tall, t, left, right) {
  const width = to - from
  if (width < 4) return
  const STRINGS = 34
  const STEPS = Math.max(24, Math.min(150, Math.round(width / 7)))
  const across = pen.createLinearGradient(from, 0, to, 0)
  across.addColorStop(0, rgba(ICE, 1))
  across.addColorStop(0.5, 'rgba(244,248,250,0.9)')
  across.addColorStop(1, rgba(EMBER, 1))
  const shape = []
  for (let s = 0; s <= STEPS; s++) {
    const u = s / STEPS
    const pinch = Math.sin(Math.PI * u) ** 0.8
    shape.push([
      from + width * u,
      pinch * (0.05 + left(t - u * 1.5) + right(t - (1 - u) * 1.5)),
      Math.sin(u * 21 - t * 5) * 0.16 * pinch,
    ])
  }
  pen.strokeStyle = across
  for (let k = 0; k < STRINGS; k++) {
    const place = (2 * k) / (STRINGS - 1) - 1
    pen.globalAlpha = 0.2 + 0.6 * (1 - Math.abs(place))
    pen.lineWidth = 1.1
    pen.beginPath()
    for (const [x, loud, wave] of shape) pen.lineTo(x, y + tall * loud * (place + wave * (1 - place * place) * 3))
    pen.stroke()
  }
  pen.globalAlpha = 1
}

// At the foot of every page.
animate($('mouth'), (pen, w, h, t) => {
  const y = h * 0.52
  const reach = Math.min(w * 0.22, h * 0.7)
  const size = Math.min(w * 0.2, h * 0.44)
  const l = (at) => speech(at, 0)
  const r = (at) => speech(at, 1)
  strings(pen, reach + size * 0.2, w - reach - size * 0.2, y, h * 0.3, t, l, r)
  mouth(pen, reach + size * 0.2, y, size, 1, t, l, ICE)
  mouth(pen, w - reach - size * 0.2, y, size, -1, t, r, EMBER)
})
