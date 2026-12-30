// The home page. `draw.js` comes first.
'use strict'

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
