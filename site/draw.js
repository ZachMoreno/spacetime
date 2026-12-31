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

// At the foot of every page: the name, on strings you can play.
{
  const canvas = $('mouth')
  const name = new Image()
  // Where "space" ends and "time" begins, as phones get them on two lines.
  const [WIDE, TALL, SPLIT] = [4747, 888, 2714]
  let made = ''
  let rows = []
  let gap = 7
  let plucks = []
  let finger = null
  let now = 0

  /** Finds, for every string, where it runs through a letter. */
  function string(w, h) {
    const key = `${w} ${h} ${name.complete}`
    if (key === made) return
    made = key
    gap = clamp(w / 190, 4.4, 11)
    const board = document.createElement('canvas')
    board.width = w
    board.height = h
    const pen = board.getContext('2d', { willReadFrequently: true })
    const edge = w * 0.035
    if (name.naturalWidth) {
      if (w < 700) {
        const k = (w - 2 * edge) / SPLIT
        const top = (h - TALL * k * 1.86) / 2
        pen.save()
        pen.beginPath()
        pen.rect(0, 0, w, top + TALL * k * 0.98)
        pen.clip()
        pen.beginPath()
        pen.rect(edge, 0, SPLIT * k, h)
        pen.clip()
        pen.drawImage(name, edge, top, WIDE * k, TALL * k)
        pen.restore()
        pen.beginPath()
        pen.rect(w - edge - (WIDE - SPLIT) * k, 0, w, h)
        pen.clip()
        pen.drawImage(name, w - edge - WIDE * k, top + TALL * k * 0.86, WIDE * k, TALL * k)
      } else {
        const k = (w - 2 * edge) / WIDE
        pen.drawImage(name, edge, (h - TALL * k) / 2, WIDE * k, TALL * k)
      }
    }
    const ink = pen.getImageData(0, 0, w, h).data
    rows = []
    for (let y = gap; y < h - gap / 2; y += gap) {
      const spans = []
      const line = Math.round(y) * w
      for (let x = 0, from = -1; x <= w; x++) {
        const inside = x < w && ink[(line + x) * 4 + 3] > 127
        if (inside && from < 0) from = x
        else if (!inside && from >= 0) {
          spans.push([from, x])
          from = -1
        }
      }
      rows.push({ y, spans })
    }
  }

  /** How far from its place a string is at x. */
  function bend(n, x, w, t, felt) {
    const u = x / w
    const loud = speech(t - u * 1.5, 0) * (1 - u) + speech(t - (1 - u) * 1.5, 1) * u
    let d = loud * gap * 1.5 * Math.sin(u * 24 - t * 6 + n * 0.22)
    if (finger) {
      const off = rows[n].y - finger.y
      d += Math.sign(off || 1) * gap * 3.4 * Math.exp(-(((x - finger.x) / 75) ** 2) - (off / 46) ** 2)
    }
    for (const p of felt) {
      const age = t - p.at
      const out = Math.abs(x - p.x) - age * 760
      d += p.by * Math.exp(-age * 1.9) * Math.cos(age * 34 - Math.abs(x - p.x) * 0.02) * (out < 0 ? Math.exp(out / 420) : Math.exp(-((out / 36) ** 2)))
    }
    return d
  }

  const redraw = animate(canvas, (pen, w, h, t) => {
    now = t
    string(w, h)
    plucks = plucks.filter((p) => t - p.at < 2.4)
    const along = pen.createLinearGradient(0, 0, w, 0)
    along.addColorStop(0, rgba(ICE, 1))
    along.addColorStop(0.5, 'rgb(244,248,250)')
    along.addColorStop(1, rgba(EMBER, 1))
    pen.strokeStyle = along
    const every = Math.max(7, w / 170)
    const bare = new Path2D()
    const letters = new Path2D()
    rows.forEach(({ y, spans }, n) => {
      const felt = plucks.filter((p) => p.row === n && p.at <= t)
      const at = (x) => y + bend(n, x, w, t, felt)
      for (let x = 0; x <= w + every; x += every) bare[x ? 'lineTo' : 'moveTo'](x, at(x))
      for (const [from, to] of spans) {
        letters.moveTo(from, at(from))
        for (let x = Math.ceil((from + 1) / every) * every; x < to; x += every) letters.lineTo(x, at(x))
        letters.lineTo(to, at(to))
      }
    })
    pen.globalAlpha = 0.2
    pen.lineWidth = 1
    pen.stroke(bare)
    pen.globalAlpha = 1
    pen.lineWidth = gap * 0.66
    pen.stroke(letters)
  })

  // Sound, made here and only once asked for.
  let sound = null
  const notes = {}
  function ring(row, x) {
    if (!sound || !sound.on || sound.currentTime < sound.next) return
    sound.next = sound.currentTime + 0.022
    // Five notes to the octave, so nothing clashes.
    const up = Math.round((1 - row / rows.length) * 16)
    if (!notes[up]) {
      const pitch = 98 * 2 ** (Math.floor(up / 5) + [0, 2, 4, 7, 9][up % 5] / 12)
      const [rate, period] = [sound.sampleRate, Math.round(sound.sampleRate / pitch)]
      const buffer = sound.createBuffer(1, rate * 1.6, rate)
      const wave = buffer.getChannelData(0)
      // A burst of noise going round and round, softer each time: a string.
      for (let i = 0; i < wave.length; i++) wave[i] = i < period ? Math.random() * 2 - 1 : 0.498 * (wave[i - period] + wave[Math.max(0, i - period - 1)])
      for (let i = 0; i < wave.length; i++) wave[i] *= Math.min(1, i / 60, (wave.length - i) / 4000)
      notes[up] = buffer
    }
    const from = sound.createBufferSource()
    const side = sound.createStereoPanner()
    side.pan.value = clamp(x / canvas.clientWidth) * 1.4 - 0.7
    from.buffer = notes[up]
    from.connect(side).connect(sound.out)
    from.start()
  }

  function pluck(row, x, by, later = 0) {
    if (!rows[row]) return
    plucks.push({ row, x, by, at: now + later })
    if (plucks.length > 160) plucks.shift()
    if (sound) setTimeout(() => ring(row, x), later * 1000)
  }
  const strum = () => rows.forEach((_, n) => pluck(n, canvas.clientWidth * (0.2 + (0.6 * n) / rows.length), gap * 2.6 * (n % 2 ? 1 : -1), n * 0.028))

  canvas.addEventListener('pointermove', (e) => {
    const [x, y] = [e.offsetX, e.offsetY]
    if (finger && !calm.matches) {
      const [a, b] = [Math.min(finger.y, y), Math.max(finger.y, y)]
      rows.forEach((r, n) => r.y > a && r.y <= b && pluck(n, x, gap * Math.sign(y - finger.y) * clamp((b - a) / 9, 1.2, 3)))
    } else if (finger) rows.forEach((r, n) => r.y > Math.min(finger.y, y) && r.y <= Math.max(finger.y, y) && ring(n, x))
    finger = { x, y }
  })
  canvas.addEventListener('pointerdown', (e) => {
    finger = { x: e.offsetX, y: e.offsetY }
    rows.forEach((r, n) => Math.abs(r.y - finger.y) < gap * 2 && pluck(n, finger.x, gap * 3))
  })
  for (const e of ['pointerleave', 'pointerup', 'pointercancel']) canvas.addEventListener(e, (e) => (e.type !== 'pointerup' || e.pointerType !== 'mouse') && (finger = null))

  const button = $('strum')
  button?.addEventListener('click', () => {
    if (!sound) {
      sound = new AudioContext()
      sound.next = 0
      sound.out = sound.createGain()
      sound.out.gain.value = 0.22
      sound.out.connect(sound.destination)
    }
    sound.on = !sound.on
    sound.resume()
    button.textContent = sound.on ? 'Mute the strings' : 'Play the strings'
    if (sound.on) strum()
  })
  // Someone runs a hand down them as they come into view.
  if (!calm.matches && button) {
    const seen = new IntersectionObserver(([e]) => {
      if (!e.isIntersecting || !rows.length) return
      seen.disconnect()
      strum()
    }, { threshold: 0.55 })
    seen.observe(canvas)
  }
  name.onload = redraw
  name.src = new URL('wordmark.svg', document.currentScript.src).href
}
