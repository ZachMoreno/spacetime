// The technology page. `draw.js` comes first.
'use strict'

/** The same answer for the same number, from 0 to 1. */
const chance = (n) => {
  const x = Math.sin(n * 127.1) * 43758.5453
  return x - Math.floor(x)
}

// MARK: One voice, two paths

animate($('fork'), (pen, w, h, t) => {
  const phone = w < 800
  const from = w * (phone ? 0.2 : 0.18)
  const split = w * (phone ? 0.42 : 0.36)
  const said = (at) => speech(at, 0) * 0.75 + speech(at, 1) * 0.6
  const STRINGS = 22
  const STEP = 5
  const SPEED = 170
  const PACKET = phone ? 34 : 46
  for (const call of [true, false]) {
    const end = h * (phone ? (call ? 0.27 : 0.73) : call ? 0.2 : 0.7)
    const colour = pen.createLinearGradient(from, 0, w, 0)
    colour.addColorStop(0, rgba([244, 248, 250], 0.9))
    colour.addColorStop(0.45, rgba(call ? EMBER : ICE, 1))
    colour.addColorStop(1, rgba(call ? EMBER : ICE, 1))
    pen.strokeStyle = colour
    for (let k = 0; k < STRINGS; k++) {
      const place = (2 * k) / (STRINGS - 1) - 1
      pen.globalAlpha = 0.25 + 0.6 * (1 - Math.abs(place))
      pen.lineWidth = 1.1
      pen.beginPath()
      let down = false
      for (let x = from; x <= w + STEP; x += STEP) {
        const apart = ease(clamp((x - from) / (split - from + w * 0.16)))
        const along = x - t * SPEED
        const packet = Math.floor(along / PACKET)
        const missing = call && apart > 0.98 && (along - packet * PACKET < 9 || chance(packet) < 0.16)
        if (missing) {
          down = false
          continue
        }
        const loud = 0.035 + said(t - (x - from) / SPEED) * ease(clamp((x - from) / (w * 0.12)))
        const y = mix(h / 2, end, apart) + place * loud * h * (phone ? 0.15 : 0.11)
        if (down) pen.lineTo(x, y)
        else pen.moveTo(x, y)
        down = true
      }
      pen.stroke()
    }
  }
  pen.globalAlpha = 1
  mouth(pen, from, h / 2, Math.min(w * 0.24, h * 0.42), 1, t, said, ICE)
})

// MARK: Everyone calls everyone

let people = 4
const MOST = 8
const showPeople = () => {
  const each = people - 1
  $('mesh-count').textContent = `${people} people`
  $('mesh-say').textContent =
    people === 2
      ? 'That’s 1 direct connection.'
      : `That’s ${(people * each) / 2} direct connections, with each person sending their voice and picture ${each} times.`
  $('fewer').disabled = people === 2
  $('more').disabled = people === MOST
}
const setPeople = (n) => {
  people = clamp(n, 2, MOST)
  showPeople()
  redrawMesh()
}
$('fewer').addEventListener('click', () => setPeople(people - 1))
$('more').addEventListener('click', () => setPeople(people + 1))
showPeople()

/** Where each person is now, on their way to where they belong. */
const spots = []
const redrawMesh = animate($('mesh'), (pen, w, h, t) => {
  const reach = Math.min(w, h) * 0.36
  const size = Math.max(17, Math.min(w, h) * 0.055)
  for (let i = 0; i < people; i++) {
    const angle = Math.PI + (2 * Math.PI * i) / people
    const x = w / 2 + reach * 1.12 * Math.cos(angle)
    const y = h / 2 + reach * Math.sin(angle)
    const spot = (spots[i] ??= { x: w / 2, y: h / 2 })
    const pull = calm.matches ? 1 : 0.12
    spot.x = mix(spot.x, x, pull)
    spot.y = mix(spot.y, y, pull)
  }
  spots.length = people
  const talker = Math.floor(t / 2.6) % people
  const loud = (i) => (i === talker ? 0.35 + 0.65 * Math.sin(t * 7) ** 2 : 0)

  for (let i = 0; i < people; i++) {
    for (let j = i + 1; j < people; j++) {
      pen.strokeStyle = 'rgba(15,25,31,0.3)'
      pen.lineWidth = 1.2
      pen.beginPath()
      pen.moveTo(spots[i].x, spots[i].y)
      pen.lineTo(spots[j].x, spots[j].y)
      pen.stroke()
    }
  }
  // Whoever is talking, on the way to everyone else.
  pen.fillStyle = '#b8420f'
  for (let j = 0; j < people; j++) {
    if (j === talker) continue
    for (let k = 0; k < 5; k++) {
      const u = (t * 0.7 + k / 5) % 1
      pen.beginPath()
      pen.arc(mix(spots[talker].x, spots[j].x, u), mix(spots[talker].y, spots[j].y, u), 3.4, 0, 2 * Math.PI)
      pen.fill()
    }
  }
  // Recordings, on their own connections to the host.
  pen.fillStyle = '#0b7a4b'
  for (let j = 1; j < people; j++) {
    const [a, b] = [spots[j], spots[0]]
    const far = Math.hypot(b.x - a.x, b.y - a.y) || 1
    const aside = [(-(b.y - a.y) / far) * 9, ((b.x - a.x) / far) * 9]
    for (let k = 0; k < 4; k++) {
      const u = (t * 0.22 + k / 4 + j * 0.13) % 1
      pen.fillRect(mix(a.x, b.x, u) + aside[0] - 4, mix(a.y, b.y, u) + aside[1] - 4, 8, 8)
    }
  }
  pen.textAlign = 'center'
  pen.textBaseline = 'middle'
  pen.font = `600 ${Math.max(13, size * 0.42)}px 'Instrument Sans', system-ui, sans-serif`
  spots.forEach(({ x, y }, i) => {
    const r = size * (i ? 1 : 1.35)
    pen.fillStyle = '#0f191f'
    pen.beginPath()
    pen.arc(x, y, r, 0, 2 * Math.PI)
    pen.fill()
    pen.strokeStyle = '#b8420f'
    pen.lineWidth = 2.5
    if (loud(i)) {
      pen.globalAlpha = loud(i)
      pen.beginPath()
      pen.arc(x, y, r + 5 + 5 * loud(i), 0, 2 * Math.PI)
      pen.stroke()
      pen.globalAlpha = 1
    }
    pen.fillStyle = '#f4f8fa'
    pen.fillText(i ? 'Guest'.slice(0, r > 24 ? 5 : 1) : 'Host', x, y + 1)
  })
})

// MARK: Every piece is checked

/** BLAKE3 of up to 64 bytes, which is one turn of its handle. */
function blake3(bytes) {
  const IV = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]
  const ORDER = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8]
  const block = new Uint8Array(64)
  block.set(bytes)
  const view = new DataView(block.buffer)
  let m = Array.from({ length: 16 }, (_, i) => view.getUint32(4 * i, true))
  // The only block of the only chunk, which is also the root.
  const FLAGS = 1 | 2 | 8
  const v = new Uint32Array([...IV, ...IV.slice(0, 4), 0, 0, bytes.length, FLAGS])
  const turn = (x, n) => (x >>> n) | (x << (32 - n))
  const g = (a, b, c, d, x, y) => {
    v[a] = v[a] + v[b] + x
    v[d] = turn(v[d] ^ v[a], 16)
    v[c] = v[c] + v[d]
    v[b] = turn(v[b] ^ v[c], 12)
    v[a] = v[a] + v[b] + y
    v[d] = turn(v[d] ^ v[a], 8)
    v[c] = v[c] + v[d]
    v[b] = turn(v[b] ^ v[c], 7)
  }
  for (let round = 0; round < 7; round++) {
    g(0, 4, 8, 12, m[0], m[1])
    g(1, 5, 9, 13, m[2], m[3])
    g(2, 6, 10, 14, m[4], m[5])
    g(3, 7, 11, 15, m[6], m[7])
    g(0, 5, 10, 15, m[8], m[9])
    g(1, 6, 11, 12, m[10], m[11])
    g(2, 7, 8, 13, m[12], m[13])
    g(3, 4, 9, 14, m[14], m[15])
    m = ORDER.map((i) => m[i])
  }
  const out = new DataView(new ArrayBuffer(32))
  for (let i = 0; i < 8; i++) out.setUint32(4 * i, v[i] ^ v[i + 8], true)
  return Array.from(new Uint8Array(out.buffer), (b) => b.toString(16).padStart(2, '0')).join('')
}

const BARS = 26
const say = $('pieces-say')
for (let n = 0; n < 8; n++) {
  const bytes = Uint8Array.from({ length: BARS }, (_, i) => {
    const at = (n * BARS + i) / 16
    return 12 + 225 * clamp(speech(at, 0) * 0.9 + speech(at, 1) * 0.8)
  })
  const hash = blake3(bytes)
  const piece = document.createElement('button')
  piece.type = 'button'
  piece.className = 'piece'
  const draw = (data) =>
    `<svg viewBox="0 0 ${BARS * 4} 64" preserveAspectRatio="none" aria-hidden="true">${Array.from(data, (b, i) => {
      const tall = Math.max(2, (b / 255) * 60)
      return `<rect x="${i * 4 + 0.6}" y="${32 - tall / 2}" width="2.6" height="${tall}" rx="1.2"/>`
    }).join('')}</svg>`
  const show = (state, data, name, note) => {
    piece.dataset.state = state
    piece.innerHTML = `${draw(data)}<code>${name.slice(0, 12)}</code><span>${note}</span>`
    piece.setAttribute('aria-label', `Piece ${n + 1}, ${note.toLowerCase()}. Damage it.`)
  }
  show('good', bytes, hash, 'Matches')
  piece.addEventListener('click', () => {
    if (piece.dataset.state === 'bad') return
    const damaged = bytes.slice()
    damaged[Math.floor(Math.random() * BARS)] ^= 1 << Math.floor(Math.random() * 8)
    const wrong = blake3(damaged)
    show('bad', damaged, wrong, 'Refused')
    say.textContent = `Piece ${n + 1} should be ${hash.slice(0, 12)} but came out as ${wrong.slice(0, 12)}. The host refuses it, and it’s sent again.`
    setTimeout(() => {
      show('good', bytes, hash, 'Matches')
      say.textContent = `Piece ${n + 1} arrived whole the second time.`
    }, 2600)
  })
  $('pieces').append(piece)
}
