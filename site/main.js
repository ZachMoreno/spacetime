// Everything that moves. No libraries, and nothing leaves this page.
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

/** Calls `draw(pen, width, height, seconds)` while the canvas is in view. */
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
}

/** Something like two people taking turns: how loud `who` is, from 0 to 1. */
function speech(t, who) {
  const turn = (((t + (who ? 4.4 : 0)) % 8.8) + 8.8) % 8.8
  const gate = ease(clamp(turn / 0.25)) * ease(clamp((4.5 - turn) / 0.4))
  const pause = mix(0.12, 1, ease(clamp((Math.sin(t * 1.9 + who * 2) + 0.9) / 0.4)))
  const syllable = (Math.sin(t * 4.6 + who) * Math.cos(t * 1.7 + who * 2.4)) ** 2
  return gate * pause * (0.2 + 0.85 * syllable)
}

// MARK: Your own voice

const mine = { on: false, level: 0, past: [], stop: null }
function voiceAt(t) {
  // What was heard at `t`, from the newest back.
  for (let i = mine.past.length - 1; i >= 0; i--) {
    const [at, level] = mine.past[i]
    if (at > t) continue
    const [next, then] = mine.past[i + 1] ?? [at + 1, level]
    return mix(level, then, (t - at) / (next - at))
  }
  return 0
}

async function listen() {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: true })
  const context = new AudioContext()
  // Asked for after a wait, so some browsers start it paused.
  context.resume()
  const ear = context.createAnalyser()
  ear.fftSize = 1024
  context.createMediaStreamSource(stream).connect(ear)
  const wave = new Float32Array(ear.fftSize)
  mine.on = true
  mine.past = []
  mine.hear = (t) => {
    ear.getFloatTimeDomainData(wave)
    let sum = 0
    for (const s of wave) sum += s * s
    const db = 20 * Math.log10(Math.sqrt(sum / wave.length) + 1e-6)
    const loud = clamp((db + 52) / 38)
    mine.level = mix(mine.level, loud, loud > mine.level ? 0.6 : 0.18)
    mine.past.push([t, mine.level])
    if (mine.past.length > 400) mine.past.shift()
  }
  mine.stop = () => {
    stream.getTracks().forEach((track) => track.stop())
    context.close()
    mine.on = false
  }
}

const voice = $('voice')
const voiceNote = $('voice-note')
const quiet = () => {
  if (mine.on) mine.stop()
  voice.setAttribute('aria-pressed', 'false')
  voice.textContent = 'Try it with your voice'
  voiceNote.textContent = ''
}
voice.addEventListener('click', async () => {
  if (mine.on) return quiet()
  voice.disabled = true
  try {
    await listen()
    voice.setAttribute('aria-pressed', 'true')
    voice.textContent = 'Stop listening'
    voiceNote.textContent = 'Say something. Your voice stays on this page.'
  } catch {
    voiceNote.textContent = 'Your browser didn’t allow the microphone.'
  }
  voice.disabled = false
})
document.addEventListener('visibilitychange', () => document.hidden && quiet())

// MARK: The wormhole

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

const fold = document.querySelector('.fold')
const far = document.querySelector('.far')
const near = document.querySelector('.near')
const foot = document.querySelector('.fold-foot')
const small = matchMedia('(max-width: 800px)')

animate($('wormhole'), (pen, w, h, t) => {
  const box = fold.getBoundingClientRect()
  const p = calm.matches ? 0 : clamp(-box.top / Math.max(1, box.height - h))
  const close = ease(clamp(p / 0.62))
  const through = clamp((p - 0.64) / 0.34)
  const phone = small.matches
  if (mine.on) mine.hear(t)

  const y = h * mix(phone ? 0.53 : 0.47, 0.5, close)
  const reach = phone ? 0.15 : 0.2
  const left = mix(w * reach, w / 2, close)
  const size = Math.max(w * (phone ? 0.34 : 0.27), h * (phone ? 0.2 : 0.42)) * mix(1, 1.15, close) * (1 + 5 * through ** 2)
  const l = (at) => (mine.on ? voiceAt(at) : speech(at, 0))
  const r = (at) => (mine.on ? 0 : speech(at, 1))
  strings(pen, left, w - left, y, h * (phone ? 0.13 : 0.23), t, l, r)
  mouth(pen, left, y, size, 1, t, l, ICE)
  mouth(pen, w - left, y, size, -1, t, r, EMBER)
  if (through > 0) {
    // Out the other side.
    pen.fillStyle = PAPER
    pen.beginPath()
    pen.arc(w / 2, y, Math.hypot(w, h) * 0.56 * through ** 2.2, 0, 2 * Math.PI)
    pen.fill()
  }

  const gone = clamp(1 - (p - 0.4) / 0.2)
  const drift = phone ? 0 : close
  far.style.transform = `translate(${(w / 2 - far.offsetLeft - far.offsetWidth / 2) * drift}px, 0)`
  near.style.transform = `translate(${(w / 2 - near.offsetLeft - near.offsetWidth / 2) * drift}px, 0)`
  far.style.opacity = near.style.opacity = gone
  const reading = clamp(1 - p / 0.16)
  foot.style.opacity = reading
  foot.style.visibility = reading ? 'visible' : 'hidden'
})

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

// MARK: Pulling the plug

const PITCH = 9
const RATE = 14
/** How far behind the host's copy usually is, in bars. */
const BEHIND = 7
const plug = $('plug')
const plugState = $('plug-state')
const take = { bars: [], heard: [], got: 0, connected: true, last: 0, at: 0, touched: false }
for (let i = 0; i < 400; i++) {
  take.bars.push(speech(i / RATE, 0) * 0.85 + speech(i / RATE, 1) * 0.6)
  take.heard.push(true)
}
take.got = take.bars.length - BEHIND

function connect(on) {
  take.connected = on
  plug.textContent = on ? 'Cut Jonas off' : 'Reconnect Jonas'
}
plug.addEventListener('click', () => {
  take.touched = true
  connect(!take.connected)
})

function grow(t) {
  // After a while out of view, carry on from here.
  if (t - take.at > 0.5) take.last = t
  take.at = t
  while (t - take.last > 1 / RATE) {
    take.last += 1 / RATE
    const n = take.bars.length / RATE
    take.bars.push(speech(n, 0) * 0.85 + speech(n, 1) * 0.6)
    take.heard.push(take.connected)
    if (take.connected) take.got = Math.min(take.bars.length - BEHIND, take.got + 5)
    if (take.bars.length > 4000) {
      // Whole turns, so the voice doesn't jump.
      const drop = Math.round(8.8 * RATE * 20)
      take.bars.splice(0, drop)
      take.heard.splice(0, drop)
      take.got -= drop
    }
  }
  const owed = take.bars.length - BEHIND - take.got
  const say = take.connected
    ? owed > 3
      ? 'Jonas is back. The missing part is on its way.'
      : 'Jonas is connected. You have everything.'
    : 'Jonas dropped out, but the laptop is still recording.'
  if (plugState.textContent !== say) plugState.textContent = say
}

for (const canvas of document.querySelectorAll('[data-lane]')) {
  const lane = canvas.dataset.lane
  animate(canvas, (pen, w, h, t) => {
    if (!calm.matches && t !== take.at) grow(t)
    const { bars, heard } = take
    const slide = calm.matches ? 0 : clamp((t - take.last) * RATE)
    const middle = h * 0.6
    const count = Math.ceil(w / PITCH) + 2
    for (let i = 0; i < count; i++) {
      const n = bars.length - 1 - i
      if (n < 0) break
      const x = w - (i + slide) * PITCH
      const have = lane === 'local' || (lane === 'call' ? heard[n] : n < take.got)
      const tall = Math.max(3, bars[n] * h * 0.6)
      pen.fillStyle = lane === 'host' ? '#0b7a4b' : '#0f191f'
      if (have) {
        pen.beginPath()
        pen.roundRect(x, middle - tall / 2, PITCH - 4, tall, 2.5)
        pen.fill()
      } else {
        pen.fillStyle = lane === 'call' ? '#c4281c' : '#8fa3b0'
        pen.fillRect(x, middle - 1, PITCH - 4, 2)
      }
    }
  })
}

// Show it once to anyone who doesn't press the button.
new IntersectionObserver(([e], watch) => {
  if (!e.isIntersecting || calm.matches) return
  watch.disconnect()
  setTimeout(() => {
    if (take.touched) return
    connect(false)
    setTimeout(() => take.touched || connect(true), 4500)
  }, 2500)
}, { threshold: 0.8 }).observe(plug)
