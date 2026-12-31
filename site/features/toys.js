// A drawing for every feature. Each is given a stage at least 120 by 80 with 0,0 in
// the middle (X and Y say how far it really reaches), the time, and `s`: what its
// page's controls are set to, easing from one value to the next.
'use strict'

const INK = [15, 25, 31]
const COLOURS = {
  dark: { line: [244, 248, 250], a: ICE, b: EMBER, bg: [12, 19, 24] },
  paper: { line: INK, a: [16, 104, 148], b: [190, 66, 18], bg: [223, 232, 237] },
  ice: { line: INK, a: INK, b: [158, 40, 8], bg: ICE },
  ember: { line: INK, a: [10, 66, 98], b: INK, bg: EMBER },
}
const TAU = 2 * Math.PI
/** Always the same "random" number for the same n. */
const luck = (n) => (((Math.sin(n * 127.1 + 311.7) * 43758.5453) % 1) + 1) % 1
const loop = (t, every) => (((t % every) + every) % every) / every
const step = (from, to, v) => ease(clamp((v - from) / (to - from)))

function stage(pen, w, h, on) {
  const k = Math.min(w / 120, h / 80)
  pen.translate(w / 2, h / 2)
  pen.scale(k, k)
  const P = 1 / k
  pen.lineCap = pen.lineJoin = 'round'
  const K = COLOURS[on] ?? COLOURS.dark
  const g = { pen, P, K, X: (w / 2) * P, Y: (h / 2) * P }
  const stroke = (c, a, wide) => {
    pen.strokeStyle = rgba(c, a)
    pen.lineWidth = wide * P
    pen.stroke()
  }
  g.line = (points, c = K.line, a = 0.8, wide = 1.4) => {
    pen.beginPath()
    for (const [x, y] of points) pen.lineTo(x, y)
    stroke(c, a, wide)
  }
  g.ring = (x, y, r, c = K.line, a = 0.8, wide = 1.4) => {
    pen.beginPath()
    pen.arc(x, y, Math.max(0, r), 0, TAU)
    stroke(c, a, wide)
  }
  g.dot = (x, y, r, c = K.line, a = 1) => {
    pen.beginPath()
    pen.arc(x, y, Math.max(0, r), 0, TAU)
    pen.fillStyle = rgba(c, a)
    pen.fill()
  }
  g.box = (x, y, bw, bh, c = K.line, a = 0.8, { fill = 0, round = 1.5, wide = 1.4 } = {}) => {
    if (bw <= 0 || bh <= 0) return
    pen.beginPath()
    pen.roundRect(x, y, bw, bh, Math.min(round, bw / 2, bh / 2))
    if (fill) {
      pen.fillStyle = rgba(c, fill)
      pen.fill()
    }
    if (a) stroke(c, a, wide)
  }
  g.text = (words, x, y, size, c = K.line, a = 1, align = 'center', mono = false) => {
    pen.font = `600 ${size}px ${mono ? 'ui-monospace, Menlo, Consolas, monospace' : "'Instrument Sans', system-ui, sans-serif"}`
    pen.textAlign = align
    pen.textBaseline = 'middle'
    pen.fillStyle = rgba(c, a)
    pen.fillText(words, x, y)
  }
  /** A person: circles inside circles, all touching at one point. */
  g.nest = (x, y, r, c = K.a, a = 1, loud = 0) => {
    for (let i = 0; i < 6; i++) {
      const q = r * 0.77 ** i * (1 + 0.12 * loud)
      g.ring(x, y + r - q, q, i % 3 ? K.line : c, a * (i % 3 ? 0.45 : 1), 1.5)
    }
  }
  /** A voice, as a bundle of strings from x0 to x1. */
  g.voice = (x0, x1, y, tall, t, who = 0, { n = 9, c = K.line, a = 1, tight = true, level } = {}) => {
    if (x1 - x0 < 1) return
    const steps = Math.round(clamp((x1 - x0) / 1.1, 8, 190))
    const loud = level ?? ((x) => speech(x * 0.055 - t, who))
    const shape = []
    for (let i = 0; i <= steps; i++) {
      const u = i / steps
      const x = mix(x0, x1, u)
      shape.push([x, tall * (0.03 + loud(x)) * (tight ? Math.sin(Math.PI * u) ** 0.35 : 1), Math.sin(x * 0.45 - t * 3) * 0.3])
    }
    for (let k = 0; k < n; k++) {
      const p = n > 1 ? (2 * k) / (n - 1) - 1 : 1
      g.line(shape.map(([x, l, q]) => [x, y + l * (p + q * (1 - p * p))]), c, a * (0.35 + 0.6 * (1 - Math.abs(p))), 1.1)
    }
  }
  return g
}

const toys = {
  'own-track'(g, t, s) {
    const apart = 1 - s.mix
    ;[g.K.a, g.K.line, g.K.b].forEach((c, i) => {
      const off = s['m' + i] * apart
      g.voice(-g.X, g.X, (i - 1) * 25 * apart, 13 * (1 - 0.93 * off), t * 0.7, i * 0.9 + 0.1, { n: 11, c, a: 1 - 0.65 * off, tight: false })
    })
  },

  'raw-sound'(g, t, s) {
    // The same wave, from a minute wide to single samples.
    const wide = mix(1, 0.018, s.zoom ** 0.4)
    const at = (x) => {
      const u = x * wide + t * 0.6 * wide
      return (Math.sin(u * 7) * 0.5 + Math.sin(u * 17.3 + 1) * 0.28 + Math.sin(u * 41) * 0.16) * (0.35 + 0.75 * speech(u * 0.3 + 2, 0)) * 25
    }
    const points = []
    for (let x = -g.X; x <= g.X; x += 0.35) points.push([x, at(x)])
    g.line(points, g.K.b, 1, 2.2)
    const seen = step(0.6, 0.95, s.zoom)
    if (seen > 0) {
      for (let x = Math.ceil(-g.X / 5) * 5; x <= g.X; x += 5) {
        g.line([[x, 0], [x, at(x)]], g.K.line, 0.35 * seen)
        g.dot(x, at(x), 1.05 * seen)
      }
    }
  },

  'full-video'(g, t, s) {
    // Both frames in true proportion: 640 pixels wide inside 1920.
    const w = Math.min(g.X * 2 - 6, (g.Y * 2 - 6) * (16 / 9))
    const h = (w * 9) / 16
    const x = -w / 2
    const y = -h / 2
    const k = mix(1 / 3, 1, s.full)
    g.box(x, y, w, h, g.K.line, 0.35)
    for (let i = 3; i >= 0; i--) {
      const back = i * 1.6 * s.full
      g.box(x + back, y - back, w * k, h * k, i ? g.K.line : g.K.b, i ? 0.25 * s.full : 1, { wide: i ? 1 : 2.2 })
    }
    // Someone in the picture, in more or fewer lines.
    const cx = x + (w * k) / 2
    const foot = y + h * k
    const lines = Math.round(mix(7, 34, s.full))
    const nod = Math.sin(t * 1.3) * 0.02
    for (let i = 1; i < lines; i++) {
      const v = i / lines
      const head = Math.sqrt(Math.max(0, 1 - ((v - 0.4) / 0.23) ** 2)) * 0.13
      const body = v > 0.66 ? 0.12 + 0.2 * Math.sqrt(clamp((v - 0.66) / 0.34)) : 0
      const r = Math.max(head, body) * w * k
      if (r > 0.2) g.line([[cx - r + nod * w * k * (1 - v), y + h * k * v], [cx + r + nod * w * k * (1 - v), y + h * k * v]], g.K.a, 0.9, 1.3)
    }
    g.text(s.full > 0.5 ? '1920 × 1080' : '640 × 360', x + w * k - 2, foot - 3.2, 2.6, g.K.line, 0.8, 'right')
  },

  offline(g, t, s) {
    const up = -20
    const live = 1 - s.cut
    g.nest(-46, up - 9, 9, g.K.a, 1, speech(t, 0))
    g.nest(46, up - 9, 9, g.K.b, mix(0.3, 1, live), 0)
    const gap = 30 * s.cut
    g.voice(-36, mix(36, -8, s.cut), up, 7, t, 0, { c: g.K.a, a: mix(0.45, 1, live) })
    if (gap > 1) {
      g.line([[-4, up - 5], [4, up + 5]], g.K.b, s.cut, 2.4)
      g.line([[4, up - 5], [-4, up + 5]], g.K.b, s.cut, 2.4)
    }
    // What's on their own disk never pauses.
    g.voice(-g.X, g.X, 20, 14, t, 0, { n: 13, c: g.K.line, tight: false })
  },

  crash(g, t, s) {
    const head = g.X * 0.45
    const tick = 14
    const from = -(t * tick) % tick
    const lost = s.cut
    // The last mark before the power went: a second apart, so this is what's lost.
    const saved = head - ((((head - from) % tick) + tick) % tick)
    toys.crash.lost = (head - saved) / tick
    g.pen.save()
    g.pen.beginPath()
    g.pen.rect(-g.X, -g.Y, g.X + mix(head, saved, lost), 2 * g.Y)
    g.pen.clip()
    g.voice(-g.X - 2, head, 0, 25, t * 0.77, 0, { n: 17, c: g.K.b, tight: false })
    g.pen.restore()
    for (let x = from + tick * Math.ceil((-g.X - from) / tick); x < head + 0.01; x += tick) g.line([[x, 29], [x, 33]], g.K.line, 0.7)
    if (lost > 0.02) {
      const x = head - 3
      g.line([[x + 5, -34], [x - 2, -6], [x + 5, -4], [x - 3, 30]], g.K.line, lost, 2.6)
    } else g.line([[head, -34], [head, 34]], g.K.line, 0.8, 1.6)
  },

  arrives(g, t, s) {
    const cols = 8
    const rows = 5
    const n = cols * rows
    const have = s.go * loop(t, 11) * (n + 8)
    g.nest(-47, -11, 11, g.K.a, 1, speech(t, 0))
    for (let i = 0; i < n; i++) {
      const x = 4 + (i % cols) * 6.6
      const y = -17 + Math.floor(i / cols) * 7
      const u = ease(clamp((have - i) / 6))
      g.box(x, y, 5.4, 5.8, g.K.line, 0.22, { round: 0.8, wide: 1 })
      if (u > 0) {
        const px = mix(-42, x, u)
        const py = mix(0, y, u) - Math.sin(Math.PI * u) * 13 * (luck(i) - 0.35)
        g.box(px, py, 5.4, 5.8, g.K.b, 0.9, { fill: 0.25 + 0.55 * u, round: 0.8, wide: 1 })
      }
    }
  },

  checked(g, t, s) {
    for (let i = 0; i < 24; i++) {
      const x = -45 + (i % 6) * 15.4
      const y = -29 + Math.floor(i / 6) * 15
      const bad = i === 14 ? s.bad : 0
      const dx = bad * Math.sin(t * 38) * 0.7
      const scan = clamp(1 - Math.abs(loop(t, 5) * 30 - 3 - i) / 3)
      g.box(x + dx, y, 13, 12.6, bad > 0.5 ? g.K.b : g.K.line, 0.5 + bad * 0.5, { fill: bad ? 0.75 * bad : 0.22 * scan, round: 1 })
      for (let j = 0; j < 7; j++) {
        const tall = 1 + 4 * luck(i * 7 + j)
        const px = x + dx + 2 + j * 1.5
        g.line([[px, y + 6.3 - tall], [px, y + 6.3 + tall]], bad > 0.5 ? g.K.bg : g.K.line, 0.85, 1.5)
      }
    }
  },

  direct(g, t, s) {
    const n = Math.max(2, Math.round(s.people))
    const r = 27
    const spots = Array.from({ length: n }, (_, i) => {
      const a = (i / n) * TAU - Math.PI / 2 + t * 0.05
      return [Math.cos(a) * r * 1.55, 4 + Math.sin(a) * r]
    })
    for (let i = 0; i < n; i++) {
      for (let j = i + 1; j < n; j++) {
        const [ax, ay] = spots[i]
        const [bx, by] = spots[j]
        const long = Math.hypot(bx - ax, by - ay)
        const nx = -(by - ay) / long
        const ny = (bx - ax) / long
        for (const k of [-1, 0, 1]) {
          const points = []
          for (let u = 0; u <= 1.001; u += 0.05) {
            const o = Math.sin(Math.PI * u) * (k * 1.3 * (0.4 + speech(t - u, i % 2)) + Math.sin(u * 14 - t * 5 + i) * 0.4)
            points.push([mix(ax, bx, u) + nx * o, mix(ay, by, u) + ny * o])
          }
          g.line(points, k ? g.K.line : g.K.a, k ? 0.28 : 0.85, 1.1)
        }
      }
    }
    spots.forEach(([x, y], i) => {
      g.dot(x, y, 6.6, g.K.bg)
      g.nest(x, y, 6, i ? g.K.a : g.K.b, 1, speech(t, i % 2))
    })
  },

  'bad-wifi'(g, t, s) {
    const wide = 15
    const shift = (t * 7) % wide
    const first = Math.floor((t * 7) / wide)
    const gone = (n) => luck(n * 3.7 + 0.5) < s.loss
    for (let i = -Math.ceil(g.X / wide) - 1; i <= g.X / wide + 1; i++) {
      const n = i + first
      const x = i * wide - shift
      const lost = gone(n)
      const saved = lost && !gone(n + 1)
      const level = (px) => 0.15 + 0.85 * speech((px + shift + first * wide) * 0.06, 0)
      // On its way: a packet, with a small copy of the one before.
      g.box(x, -30, wide - 2.5, 20, lost ? g.K.b : g.K.line, lost ? 0.45 : 0.75, { round: 1, wide: lost ? 1 : 1.4 })
      if (lost) g.line([[x + 3, -27], [x + wide - 5.5, -13]], g.K.b, 0.8)
      else {
        g.voice(x + 1, x + wide - 3.5, -23, 5, 0, 0, { n: 5, c: g.K.line, level, tight: false })
        g.voice(x + 1, x + wide - 3.5, -13.5, 1.8, 0, 0, { n: 3, c: g.K.b, level: (px) => level(px - wide), tight: false })
      }
      // What's heard.
      g.voice(x, x + wide + 0.2, 18, lost && !saved ? 3 : 14, 0, 0, { n: 9, c: saved ? g.K.b : g.K.a, level, tight: false, a: lost && !saved ? 0.4 : 1 })
    }
  },

  echo(g, t, s) {
    const voice = (x) => speech(x * 0.055 - t, 0)
    const clean = (x) => mix(voice(x), clamp(voice(x) * 2.6, 0, 0.72), s.level)
    if (s.echo < 0.99) {
      for (const d of [9, 17]) g.voice(-g.X, g.X, 0, 22 * (1 - s.echo), t, 0, { n: 5, c: g.K.b, a: 0.55 * (1 - s.echo), tight: false, level: (x) => voice(x - d) })
    }
    g.voice(-g.X, g.X, 0, 26, t, 0, { n: 13, c: g.K.a, tight: false, level: clean })
    if (s.noise < 0.99) {
      for (let k = 0; k < 3; k++) {
        const points = []
        for (let x = -g.X; x <= g.X; x += 0.9) points.push([x, (luck(Math.round(x * 10) + k * 99 + Math.floor(t * 14)) - 0.5) * 15 * (1 - s.noise)])
        g.line(points, g.K.line, 0.5 * (1 - s.noise), 1)
      }
    }
  },

  priority(g, t, s) {
    const room = mix(9, 31, s.room)
    const talk = 5.5
    const edge = (x) => mix(33, room, Math.exp(-((x / 26) ** 2)))
    const wall = (side) => {
      const points = []
      for (let x = -g.X; x <= g.X; x += 2) points.push([x, side * edge(x)])
      return points
    }
    g.line(wall(-1), g.K.line, 0.9, 2)
    g.line(wall(1), g.K.line, 0.9, 2)
    // The call keeps its place. Files get what is left.
    g.voice(-g.X, g.X, 0, talk, t * 1.4, 0, { n: 7, c: g.K.a, tight: false, level: (x) => 0.35 + 0.65 * speech(x * 0.055 - t * 1.4, 0) })
    const lanes = 6
    for (let k = 0; k < lanes; k++) {
      for (const side of [-1, 1]) {
        const shown = clamp(((room - talk - 2) / 24) * lanes - k + 0.15)
        if (!shown) continue
        for (let i = 0; i < 16; i++) {
          const x = -g.X + loop(i / 16 + t * 0.035 * (0.5 + s.room) + luck(k + (side > 0 ? 9 : 0)), 1) * 2 * g.X
          const y = side * mix(talk + 2, edge(x) - 1.5, (k + 0.6) / lanes)
          g.box(x, y - 1, 5, 2, g.K.b, 0, { fill: 0.85 * shown, round: 0.6 })
        }
      }
    }
  },

  'green-room'(g, t, s) {
    // The door first, all the way, and then whoever knocked.
    const open = step(0, 0.5, s.open)
    const walk = step(0.4, 1, s.open)
    g.line([[8, -40 - g.Y], [8, -15]], g.K.line, 0.9, 2)
    g.line([[8, 17], [8, 40 + g.Y]], g.K.line, 0.9, 2)
    const a = (open * Math.PI) / 2
    g.line([[8, -15], [8 + Math.sin(a) * 32, -15 + Math.cos(a) * 32]], g.K.b, 1, 3)
    g.nest(48, 5, 11, g.K.a, 1, speech(t, 0))
    const knock = 1 - open
    for (let i = 0; i < 3; i++) {
      const w = loop(t * 0.7 + i / 3, 1)
      g.pen.beginPath()
      g.pen.arc(5, 4, 3 + w * 13, Math.PI * 0.7, Math.PI * 1.3)
      g.pen.strokeStyle = rgba(g.K.b, knock * (1 - w))
      g.pen.lineWidth = 1.6 * g.P
      g.pen.stroke()
    }
    const bob = (x) => 8 - Math.abs(Math.sin(x * 0.28)) * 2.5 * Math.sin(Math.PI * walk)
    ;[[-10, 25, g.K.b, 1], [-30, -12, g.K.line, 0.7], [-50, -32, g.K.line, 0.45]].forEach(([from, to, c, seen]) => {
      const x = mix(from, to, walk)
      g.nest(x, bob(x), 8, c, seen, 0)
    })
  },

  chat(g, t, s) {
    const said = [[-52, 46, 0], [-52, 62, 0], [4, 48, 1], [-52, 34, 0], [-8, 60, 1]]
    const up = loop(t, 14) * 5
    for (let i = 0; i < 8; i++) {
      const [x, w, mine] = said[i % 5]
      const y = 34 - (up + 3 - i) * 16
      const seen = clamp(up + 3.2 - i) * clamp((y + 46) / 14)
      if (seen <= 0) continue
      g.box(x, y - 13 + (1 - clamp(up + 3.2 - i)) * 8, w, 11.5, mine ? g.K.a : g.K.line, seen * 0.9, { fill: mine ? 0.9 * seen : 0, round: 5 })
      g.line([[x + 6, y - 7.3], [x + w - 8 - 6 * luck(i), y - 7.3]], mine ? g.K.bg : g.K.line, seen * 0.8, 2.4)
      if (i % 3 === 1) {
        const pop = clamp((up + 2.4 - i) * 3) * (1 + 0.08 * Math.sin(t * 6))
        g.dot(x + w - 3, y - 2, 3.6 * pop, g.K.b, seen)
      }
    }
  },

  late(g, t, s) {
    const x0 = -g.X + 4
    const x1 = g.X - 4
    const at = mix(x0 + 14, x1 - 24, s.late)
    g.voice(x0, x1, -26, 8, t * 0.4, 0, { c: g.K.a, tight: false })
    g.voice(x0, x1, -4, 8, t * 0.4, 1, { c: g.K.line, tight: false })
    g.line([[x0, 21], [at, 21]], g.K.line, 0.25)
    g.voice(at, x1, 21, 9, t * 0.4, 0.5, { n: 11, c: g.K.b, tight: false })
    g.line([[at, -38], [at, 34]], g.K.b, 1, 1.8)
    const turn = s.late * TAU - Math.PI / 2
    g.dot(at, 21, 8.4, g.K.bg)
    g.ring(at, 21, 7.5, g.K.b, 1, 2)
    g.line([[at, 21], [at + Math.cos(turn) * 5.4, 21 + Math.sin(turn) * 5.4]], g.K.b, 1, 2)
    g.line([[at, 21], [at, 17.6]], g.K.b, 1, 2)
  },

  takes(g, t, s) {
    const x0 = -g.X + 5
    const wide = 2 * g.X - 10
    const head = clamp(s.play)
    const n = Math.round(wide / 2.1)
    for (let i = 0; i < n; i++) {
      const u = i / n
      const tall = 1 + 14 * (0.12 + speech(u * 16, 0)) * (0.55 + 0.45 * luck(i))
      const x = x0 + u * wide
      g.line([[x, -16 - tall], [x, -16 + tall]], u < head ? g.K.b : g.K.line, u < head ? 1 : 0.5, 2.4)
    }
    const frames = Math.round(wide / 17)
    const f = wide / frames
    for (let i = 0; i < frames; i++) {
      const x = x0 + i * f
      const now = head * frames >= i && head * frames < i + 1
      g.box(x + 0.5, 8, f - 1, 20, now ? g.K.b : g.K.line, now ? 1 : 0.45, { round: 0.8, wide: now ? 2.2 : 1.1 })
      const lean = (luck(i) - 0.5) * 4
      g.ring(x + f / 2 + lean, 16, 3, g.K.line, now ? 1 : 0.5)
      g.pen.save()
      g.pen.beginPath()
      g.pen.rect(x + 0.5, 8, f - 1, 20)
      g.pen.clip()
      g.ring(x + f / 2 + lean, 28, 7, g.K.line, now ? 1 : 0.5)
      g.pen.restore()
    }
    g.line([[x0 + head * wide, -36], [x0 + head * wide, 33]], g.K.b, 1, 1.8)
  },

  timeline(g, t, s) {
    const cut = s.cut
    ;[-26, 0, 26].forEach((y, i) => {
      const c = [g.K.a, g.K.line, g.K.b][i]
      const parts = [[-54, -14], [-14, 12], [12, 54]]
      parts.forEach(([a, b], j) => {
        if (j === 1 && s.pull > 0.98) return
        const slide = j === 2 ? -26 * s.pull : 0
        const lift = j === 1 ? -s.pull * 9 : 0
        const x0 = a + slide + (j ? cut * 0.8 : 0)
        const x1 = b + slide - (j < 2 ? cut * 0.8 : 0)
        const alpha = j === 1 ? 1 - s.pull : 1
        g.box(x0, y - 10 + lift, x1 - x0, 20, c, 0.85 * alpha, { fill: 0.1 * alpha, round: 1.6 * cut })
        g.voice(x0 + 1.5, x1 - 1.5, y + lift, 8, 0, i * 0.8, { n: 5, c, a: alpha, tight: false, level: (x) => speech((x - slide) * 0.1 + i * 3, 0) })
      })
    })
    g.line([[mix(-40, -14, cut), -40], [mix(-40, -14, cut), 40]], g.K.b, 1, 2)
  },

  unchanged(g, t, s) {
    const e = s.edit
    const home = [[-54, -30], [-30, -6], [-6, 20], [20, 54]]
    const moved = [[-54, -30], [4, 28], [-28, -2], [32, 54]]
    g.box(-54, 12, 108, 20, g.K.line, 0.9, { fill: 0.06 })
    home.forEach(([a, b], i) => {
      const x = mix(a, moved[i][0], e)
      const w = mix(b - a, moved[i][1] - moved[i][0], e)
      const level = (from) => (px) => speech((px - from + a) * 0.1, 0)
      const c = i % 2 ? g.K.b : g.K.a
      g.voice(a + 0.5, b - 0.5, 22, 8, 0, 0, { n: 7, c: g.K.line, tight: false, level: level(a) })
      const y = -22 - Math.sin(Math.PI * e) * (i === 1 ? 7 : i === 2 ? -5 : 0)
      g.box(x + 0.4, y - 10, w - 0.8, 20, c, 0.95, { fill: 0.12 })
      g.voice(x + 1, x + w - 1, y, 8, 0, 0, { n: 7, c, tight: false, level: level(x) })
      g.line([[x + w / 2, y + 10], [(a + b) / 2, 12]], c, 0.6, 1.2)
    })
  },

  export(g, t, s) {
    const from = [-28, -9.5, 9.5, 28]
    const mid = mix(g.X, 2, s.go)
    from.forEach((y, i) => {
      const c = [g.K.a, g.K.line, g.K.b, g.K.line][i]
      for (let k = 0; k < 5; k++) {
        const points = []
        for (let x = -g.X; x <= mid; x += 1.6) {
          const u = step(-g.X * 0.6, 2, x) * s.go
          const l = 7 * speech(x * 0.055 - t, i * 0.7)
          points.push([x, y * (1 - u) + l * ((k - 2) / 2) * (1 - 0.3 * u)])
        }
        g.line(points, c, k === 2 ? 0.95 : 0.5, 1.1)
      }
    })
    if (s.go > 0.02) {
      g.voice(2, g.X, 0, 17 * s.go, t, 0, { n: 13, c: g.K.b, a: s.go, tight: false, level: (x) => Math.max(...[0, 0.7, 1.4, 2.1].map((w) => speech(x * 0.055 - t, w))) })
    }
  },

  past(g, t, s) {
    const at = s.at
    for (let i = 7; i >= 0; i--) {
      const d = i - at
      if (d < -0.9) continue
      const k = 0.84 ** Math.max(0, d)
      const x = -34 * k + Math.max(0, d) * 3
      const y = 2 - Math.max(0, d) * 6.2 + Math.max(0, -d) * 46
      const a = clamp(1 + d * 1.1) * clamp(1.2 - d * 0.14)
      g.box(x, y, 68 * k, 32 * k, g.K.bg, 0, { fill: a, round: 2.5 })
      g.box(x, y, 68 * k, 32 * k, d < 0.5 ? g.K.b : g.K.line, a, { round: 2.5, wide: d < 0.5 ? 2 : 1.2 })
      for (let j = 0; j < 3; j++) {
        g.voice(x + 5 * k, x + (30 + 33 * luck(i * 3 + j)) * k, y + (8 + j * 8) * k, 3.4 * k, 0, 0, { n: 3, c: [g.K.a, g.K.line, g.K.b][j], a: a * 0.9, level: (px) => speech(px * 0.12 + i * 5 + j * 2, 0) })
      }
    }
  },

  'no-account'(g, t, s) {
    const code = 'k7f29ce04b81d6'
    const n = code.length
    const go = s.go
    g.nest(-48, -9, 9, g.K.a, 1, 0)
    g.nest(48, -9, 9, g.K.b, mix(0.35, 1, step(0.8, 1, go)), 0)
    for (let i = 0; i < n; i++) {
      const u = clamp(go * 1.7 - (n - i) * 0.05)
      const x = mix(-33, 33, i / (n - 1))
      const y = Math.sin(t * 2 - i * 0.5) * 2.2 - Math.sin(Math.PI * u) * 13
      g.text(code[i], x, y, 6.6, u > 0.95 ? g.K.b : g.K.line, 0.95, 'center', true)
    }
    if (go > 0.8) g.voice(-39, 39, 17, 7, t, 0, { c: g.K.a, a: step(0.8, 1, go) })
  },

  friends(g, t, s) {
    const all = [[-38, -14, 9], [-10, 18, 7], [14, -17, 11], [42, 6, 8.5], [-34, 24, 5], [30, 30, 5], [-12, -32, 4.5], [48, -26, 4.5]]
    const at = all.map(([x, y], i) => [x * (g.X / 60) + Math.sin(t * 0.5 + i * 2) * 1.5, y + Math.cos(t * 0.4 + i) * 1.5])
    const [you, priya] = [0, 2]
    // It rings for a moment before it's answered.
    if (s.call < 0.02) s.rang = undefined
    else s.rang ??= t
    const answered = s.rang === undefined ? 0 : calm.matches ? 1 : step(1.5, 2.2, t - s.rang)
    const ringing = s.call * (1 - answered)
    if (answered > 0) {
      const [[ax, ay], [bx, by]] = [at[you], at[priya]]
      const long = Math.hypot(bx - ax, by - ay)
      const [dx, dy] = [(bx - ax) / long, (by - ay) / long]
      const [from, to] = [all[you][2] + 1.5, long - all[priya][2] - 1.5]
      // From whoever answered, back to you.
      const reach = mix(to, from, answered)
      for (let k = -4; k <= 4; k++) {
        const points = []
        for (let i = 0; i <= 70; i++) {
          const d = mix(reach, to, i / 70)
          const u = (d - from) / (to - from)
          const loud = 0.06 + speech(t - u * 0.8, 0) + speech(t - (1 - u) * 0.8, 1)
          const o = Math.sin(Math.PI * u) * 7.5 * loud * (k / 4 + Math.sin(u * 13 - t * 5) * 0.3 * (1 - (k / 4) ** 2))
          points.push([ax + dx * d - dy * o, ay + dy * d + dx * o])
        }
        g.line(points, k % 2 ? g.K.line : g.K.a, s.call * (0.9 - Math.abs(k) * 0.12), 1.2)
      }
    }
    all.forEach(([, , r], i) => {
      const on = [1, 0, 1, s.more, 0, 1, s.more, 0][i]
      const [x, y] = at[i]
      // Once two are talking, each moves with their own voice and no one else's.
      const loud = i === you ? answered * speech(t, 0) : i === priya ? answered * speech(t, 1) : 0
      g.nest(x, y, r, on > 0.5 ? g.K.a : g.K.line, 0.3 + 0.7 * on, loud)
      if (on > 0.5) g.dot(x + r * 0.71, y - r * 0.71, 1.7, g.K.b)
      if (i === you || i === priya) g.text(i === you ? 'You' : 'Priya', x, y + r + 4.5, 3.8)
      if (i === priya && ringing > 0.01) {
        for (let k = 0; k < 4; k++) {
          const w = loop(t * 0.6 + k / 4, 1)
          g.ring(x, y, r + w * 20, g.K.b, ringing * (1 - w), 2)
        }
      }
    })
  },

  ringing(g, t, s) {
    const { pen } = g
    // Larger where there's height to fill, as on a phone.
    const near = clamp(g.Y / g.X, 1, 1.9)
    pen.scale(near, near)
    const [X, Y] = [g.X / near, g.Y / near]
    pen.translate(0, -3)
    // A call runs in along the strings, and only then does the phone light up.
    if (s.ring < 0.02) s.rang = undefined
    else s.rang ??= t
    const since = calm.matches ? 9 : s.rang === undefined ? 0 : t - s.rang
    const come = clamp(since / 0.75)
    const lit = s.ring * step(0.65, 1.15, since)
    // Two buzzes and a rest.
    const buzz = (at) => {
      const u = loop(at, 2.2) * 2.2
      return calm.matches ? 0.8 : step(0, 0.08, u) * (1 - step(0.5, 0.75, u)) + step(0.85, 0.93, u) * (1 - step(1.35, 1.7, u))
    }
    const now = since - 0.75
    const glow = pen.createRadialGradient(0, 0, 0.1, 0, 0, 1)
    glow.addColorStop(0, rgba(g.K.b, lit * (0.3 + 0.16 * buzz(now))))
    glow.addColorStop(0.45, rgba(g.K.b, lit * 0.1))
    glow.addColorStop(1, rgba(g.K.b, 0))
    pen.save()
    pen.scale(Math.min(X, 78), Y - 3)
    pen.fillStyle = glow
    pen.fillRect(-1, -1, 2, 2)
    pen.restore()
    // Its own outline, thrown outwards.
    for (let k = 0; k < 6; k++) {
      const w = loop(now * 0.4 + k / 6, 1)
      const out = w * 46
      g.box(-13 - out, -28 - out, 26 + 2 * out, 56 + 2 * out, g.K.b, lit * 0.55 * (1 - w) ** 1.6, { round: 4.5 + out, wide: 1.5 })
    }
    for (let k = -6; k <= 6; k++) {
      const p = k / 6
      const points = []
      for (let i = 0; i <= 200; i++) {
        const x = mix(-X - 1, X + 1, i / 200)
        const d = Math.max(0, Math.abs(x) - 13)
        const sound = lit * 17 * buzz(now - d * 0.012) * Math.exp(-d / 26) * (0.55 + 0.45 * Math.sin(d * 0.42 - t * 15))
        const call = s.ring * 7 * (1 - step(0.9, 1, come)) * Math.exp(-(((x - mix(-X - 14, -10, come)) / 7) ** 2))
        points.push([x, p * (0.5 + sound + call) + Math.sin(x * 0.3 - t * 6) * 0.35 * sound * (1 - p * p)])
      }
      g.line(points, k % 3 ? g.K.line : g.K.b, (0.16 + 0.5 * Math.max(lit, s.ring * (1 - come))) * (1 - 0.6 * Math.abs(p)), 1.1)
    }
    // The phone, shaking on the table.
    pen.rotate(lit * buzz(now) * Math.sin(t * 55) * 0.022)
    g.box(-13, -28, 26, 56, g.K.bg, 0, { round: 4.5, fill: 1 })
    pen.save()
    pen.beginPath()
    pen.roundRect(-11.8, -26.8, 23.6, 53.6, 3.5)
    pen.clip()
    g.text('9:41', 0, -13, 7, g.K.line, 0.34 * (1 - lit))
    // Whoever's calling fills the screen, from the middle out.
    g.dot(0, -7, 42 * lit, g.K.b)
    const beat = lit * buzz(now)
    for (let i = 0; i < 6; i++) {
      const q = 8.2 * 0.77 ** i * (1 + 0.1 * beat)
      g.ring(0, -9 + 8.2 - q, q, g.K.bg, lit * (i % 3 ? 0.6 : 1), 1.6)
    }
    g.text('Priya', 0, 5.2, 4.6, g.K.bg, lit)
    g.text('is calling', 0, 9.6, 2.4, g.K.bg, 0.8 * lit)
    for (const x of [-5.6, 5.6]) g.dot(x, 18.5, 3.5, g.K.bg, lit)
    g.line([[-6.8, 17.3], [-4.4, 19.7]], g.K.b, lit, 1.8)
    g.line([[-4.4, 17.3], [-6.8, 19.7]], g.K.b, lit, 1.8)
    g.line([[4.1, 18.6], [5.2, 19.7], [7.2, 17.3]], g.K.b, lit, 1.8)
    pen.restore()
    g.box(-13, -28, 26, 56, g.K.line, 0.5 + 0.5 * lit, { round: 4.5, wide: 2 })
    g.line([[-2.5, -24.6], [2.5, -24.6]], lit > 0.5 ? g.K.bg : g.K.line, 0.6, 2.4)
  },

  devices(g, t, s) {
    const lap = [-38, 4]
    const tel = [38, 4]
    g.box(-56, -14, 36, 24, g.K.line, 0.95, { round: 2, wide: 1.8 })
    g.line([[-60, 14], [-16, 14]], g.K.line, 0.95, 2.6)
    g.box(30, -17, 17, 34, g.K.line, 0.95, { round: 3, wide: 1.8 })
    const same = s.match
    g.nest(lap[0], -9, 7, g.K.a, 1, speech(t, 0))
    g.nest(tel[0] + 0.5, -9, 6, g.K.a, mix(0.2, 1, same), speech(t, 0) * same)
    for (let i = 0; i < 6; i++) {
      const u = i / 5
      const x = mix(-14, 25, u)
      const y = Math.sin(t * 2 + i) * 1.4 * (1 - same) - Math.sin(Math.PI * u) * 9
      g.text('482913'[i], x, y, 6.4, same > 0.5 ? g.K.b : g.K.line, 0.95, 'center', true)
    }
    if (same > 0.02) g.voice(-15, 29, 11, 4.5, t, 0, { n: 5, c: g.K.b, a: same })
  },

  'own-servers'(g, t, s) {
    const own = s.own
    g.nest(-48, 14, 8, g.K.a, 1, speech(t, 0))
    g.nest(48, 14, 8, g.K.a, 1, speech(t, 1))
    const via = (x, y, c, a) => {
      for (let k = -2; k <= 2; k++) {
        const points = []
        for (let u = 0; u <= 1.001; u += 0.025) {
          const px = mix(-42, 42, u)
          const swell = k * 0.9 * (0.4 + speech(t - u, 0)) * Math.sin(Math.PI * u)
          points.push([px + x * Math.sin(Math.PI * u), 18 + (y - 18) * Math.sin(Math.PI * u) + swell])
        }
        g.line(points, c, a * (k ? 0.45 : 1), 1.2)
      }
    }
    const server = (x, y, c, a) => {
      for (let i = 0; i < 3; i++) {
        g.box(x - 11, y - 10 + i * 7, 22, 5.8, g.K.bg, 0, { fill: 1, round: 1 })
        g.box(x - 11, y - 10 + i * 7, 22, 5.8, c, a, { round: 1, fill: 0.12 * a })
        g.dot(x + 7.5, y - 7.1 + i * 7, 0.9, c, a * (0.4 + 0.6 * speech(t * 2 + i, 0)))
      }
    }
    via(0, -24, g.K.line, 1 - own)
    via(0, 30, g.K.b, own)
    server(0, -24, g.K.line, mix(1, 0.3, own))
    server(0, 29, g.K.b, mix(0.3, 1, own))
  },

  befriend(g, t, s) {
    const both = s.me * s.them
    const near = mix(27, 13, both)
    ;[[-1, s.me, 0], [1, s.them, 1]].forEach(([side, yes, who]) => {
      const x = side * near
      g.nest(x, 0, 12, side < 0 ? g.K.a : g.K.b, mix(0.45, 1, yes), yes * speech(t, who))
      g.pen.beginPath()
      const from = side < 0 ? Math.PI / 2 : -Math.PI / 2
      g.pen.arc(side * (1 - both) * 16, 0, 33, from, from + Math.PI * yes)
      g.pen.strokeStyle = rgba(g.K.b, yes)
      g.pen.lineWidth = 3 * g.P
      if (yes > 0.01) g.pen.stroke()
    })
    if (both > 0.02) for (let k = 0; k < 3; k++) {
      const w = loop(t * 0.35 + k / 3, 1)
      g.ring(0, 0, 33 + w * 24, g.K.b, both * (1 - w) * 0.7)
    }
  },

  'walk-in'(g, t, s) {
    const open = step(0, 0.5, s.friend)
    const go = step(0.4, 1, s.friend)
    const x = 14
    g.line([[x, -g.Y], [x, -15]], g.K.line, 0.9, 2.2)
    g.line([[x, 19], [x, g.Y]], g.K.line, 0.9, 2.2)
    g.line([[-g.X, 19], [g.X, 19]], g.K.line, 0.9, 2.2)
    const a = (open * Math.PI) / 2
    g.line([[x, -15], [x + Math.sin(a) * 34, -15 + Math.cos(a) * 34]], g.K.b, 1, 3.4)
    g.nest(mix(-9, 44, go), 8 - Math.abs(Math.sin(go * Math.PI * 3)) * 5, 11, g.K.a, 1, speech(t, 0))
    // Whoever isn't a friend stays where they are.
    g.nest(-37, 10, 9, g.K.line, 0.5, 0)
    for (let i = 0; i < 3; i++) {
      const w = loop(t * 0.8 + i / 3, 1)
      g.line([[9 - w * 5, -6 - w * 7], [6 - w * 9, -1 - w * 8]], g.K.b, (1 - open) * (1 - w), 2)
    }
  },

  identity(g, t, s) {
    const m = s.made
    for (let i = 0; i < 110; i++) {
      const ring = i % 6
      const q = 31 * 0.77 ** ring
      const a = luck(i) * TAU + t * 0.12 * (ring % 2 ? 1 : -1)
      const hx = Math.cos(a) * q
      const hy = 31 - q + Math.sin(a) * q
      const fx = (luck(i + 400) - 0.5) * 2 * g.X + Math.sin(t * 0.4 + i) * 3
      const fy = (luck(i + 800) - 0.5) * 2 * g.Y + Math.cos(t * 0.3 + i) * 3
      const u = ease(clamp(m * 1.5 - luck(i + 77) * 0.5))
      g.dot(mix(fx, hx, u), mix(fy, hy, u), mix(0.6, 0.95, u), ring % 3 ? g.K.line : g.K.a, mix(0.45, 1, u))
    }
    g.nest(0, 0, 31, g.K.a, step(0.75, 1, m), speech(t, 0) * m)
  },

  recovery(g, t, s) {
    const have = s.words
    for (let i = 0; i < 12; i++) {
      const a = (i / 12) * TAU - Math.PI / 2
      const lit = clamp(have - i)
      const [c, v] = [Math.cos(a), Math.sin(a)]
      g.line([[c * 29, v * 29], [c * (32 + 5 * lit), v * (32 + 5 * lit)]], lit > 0.5 ? g.K.b : g.K.line, mix(0.3, 1, lit), mix(2, 6, lit))
    }
    const all = step(11.2, 12, have)
    for (let k = 0; k < 6; k++) {
      const q = 22 * 0.77 ** k
      // Every other circle is out of place until the words are all there.
      const off = (1 - all) * (12 - have) * 0.5
      g.ring(Math.sin(t * 0.9 + k * 2) * off, 22 - q + Math.cos(t * 0.7 + k * 3) * off, q, k % 3 ? g.K.line : g.K.a, mix(0.12 + have * 0.03, k % 3 ? 0.6 : 1, all), 1.8)
    }
  },

  'lost-device'(g, t, s) {
    const away = s.gone
    const spots = [[-30, -17], [30, -17], [30 + away * 17, 18 + away * 9], [-30, 18]]
    for (let i = 0; i < 4; i++) {
      for (let j = i + 1; j < 4; j++) {
        const hit = i === 2 || j === 2
        if (hit && away > 0.97) continue
        const [a, b] = [spots[i], spots[j]]
        const points = []
        for (let u = 0; u <= 1.001; u += 0.05) points.push([mix(a[0], b[0], u), mix(a[1], b[1], u) + Math.sin(u * 12 - t * 4) * Math.sin(Math.PI * u) * (1 + (hit ? away * 9 : 0))])
        g.line(points, hit && away > 0.1 ? g.K.b : g.K.line, (hit ? 1 - away : 1) * 0.6)
      }
    }
    spots.forEach(([x, y], i) => {
      const phone = i > 1
      const [w, h] = phone ? [12, 22] : [27, 18]
      const a = i === 2 ? 1 - 0.65 * away : 1
      g.box(x - w / 2, y - h / 2, w, h, g.K.bg, 0, { fill: 1, round: 2 })
      g.box(x - w / 2, y - h / 2, w, h, i === 2 && away > 0.5 ? g.K.b : g.K.line, a, { round: 2.2, wide: 2 })
      if (!phone) g.line([[x - w / 2 - 3, y + h / 2 + 2.5], [x + w / 2 + 3, y + h / 2 + 2.5]], g.K.line, 1, 2.6)
      g.nest(x, y - 4.5, 4.5, g.K.a, i === 2 ? 1 - away : 1, 0)
      if (i === 2 && away > 0.05) {
        g.line([[x - 4, y - 4], [x + 4, y + 4]], g.K.b, away, 3)
        g.line([[x + 4, y - 4], [x - 4, y + 4]], g.K.b, away, 3)
      }
    })
  },

  profile(g, t, s) {
    const w = s.wild
    const lean = w * Math.sin(t * 1.4) * 0.05
    g.pen.save()
    g.pen.rotate(lean)
    g.box(-42, -33, 84, 66, w > 0.5 ? g.K.b : g.K.line, 0.95, { round: mix(2, 9, w), wide: mix(1.8, 4, w), fill: 0.12 * w })
    g.nest(mix(-27, 0, w), mix(-25, -28, w), mix(8, 12, w), g.K.a, 1, speech(t, 0))
    for (let i = 0; i < 3; i++) g.line([[mix(-12, -34, w), mix(-22 + i * 6, -22 + i * 3, w)], [mix(30 - i * 12, -19, w), mix(-22 + i * 6, -22 + i * 9, w)]], g.K.line, 0.7, mix(2.6, 4, w))
    for (let i = 0; i < 8; i++) {
      const x = -35 + (i % 4) * 18
      const y = 1 + Math.floor(i / 4) * 15
      const c = [g.K.a, g.K.b, g.K.line][i % 3]
      g.box(x, y + w * Math.sin(t * 5 + i) * 1.6, 15, 12.5, w > 0.5 ? c : g.K.line, 0.8, { round: mix(1, 6, w), fill: w * 0.5 })
      g.ring(x + 7.5, y + 6.2 + w * Math.sin(t * 5 + i) * 1.6, 3, g.K.line, 0.8)
    }
    g.pen.restore()
  },

  'top-eight'(g, t, s) {
    // Every so often two of them trade places.
    const turn = Math.floor(t / 1.8)
    const u = ease(clamp(((t / 1.8) % 1) * 2.2))
    const order = [0, 1, 2, 3, 4, 5, 6, 7]
    const pair = (n) => [Math.floor(luck(n) * 8), (Math.floor(luck(n) * 8) + 1 + Math.floor(luck(n + 50) * 7)) % 8]
    for (let n = turn - 40; n < turn; n++) {
      const [a, b] = pair(n)
      ;[order[a], order[b]] = [order[b], order[a]]
    }
    const spot = (i) => [-45 + (i % 4) * 28, i < 4 ? -19 : 17]
    const [a, b] = pair(turn)
    for (let i = 0; i < 8; i++) {
      const [x, y] = spot(i)
      g.text(String(i + 1), x + 12.5, y - 8, 5.6, g.K.line, i ? 0.55 : 1)
      const to = i === a ? spot(b) : i === b ? spot(a) : [x, y]
      const lift = Math.sin(Math.PI * u) * (i === a ? 7 : i === b ? -7 : 0)
      const px = mix(x, to[0], u)
      const py = mix(y, to[1], u) + lift
      g.dot(px, py, 11, g.K.bg)
      g.nest(px, py, 11, order[i] % 3 ? g.K.a : g.K.b, 1, speech(t + order[i], order[i] % 2) * 0.8)
    }
  },

  handles(g, t, s) {
    g.box(-14, -20, 28, 40, g.K.line, 1, { round: 3, wide: 2.4, fill: 0.08 })
    g.text('?', 0, 1, 20, g.K.b)
    ;[-22, 0, 22].forEach((y, i) => {
      const u = loop(t * 0.16 + i * 0.33, 1)
      const into = clamp(u * 2.2)
      const out = clamp((u - 0.52) * 2.1)
      if (into < 1) {
        const x = mix(-g.X, -16, into)
        g.text(['@zach', '@nobody', '@priya'][i], x - 2, y * (1 - into) , 5.4, g.K.line, clamp((1 - into) * 6), 'right')
      }
      if (out > 0) for (let k = 0; k < 3; k++) g.dot(mix(16, g.X + 6, out) + k * 4.4, y * out, 1.4, g.K.b, clamp((1 - out) * 5))
    })
  },

  'known-knock'(g, t, s) {
    const sure = s.sure
    for (let i = 0; i < 4; i++) g.ring(0, 0, 36 - i * 1.7, g.K.line, 1 - i * 0.22, 2.2)
    g.pen.save()
    g.pen.beginPath()
    g.pen.arc(0, 0, 30.5, 0, TAU)
    g.pen.clip()
    // Out of focus until they've proved it.
    for (let k = -3; k <= 3; k++) {
      const off = k * 2.6 * (1 - sure)
      const a = k ? 0.32 * (1 - sure) : mix(0.5, 1, sure)
      if (a > 0.01) g.nest(off + Math.sin(t * 0.8) * 2, 2 + Math.abs(k) * 0.5 * (1 - sure), 16, sure > 0.5 ? g.K.a : g.K.line, a, speech(t, 0) * sure)
    }
    g.pen.restore()
    if (sure > 0.02) {
      g.dot(25, 25, 9 * sure, g.K.b)
      g.line([[21, 25], [24, 28], [29.5, 21.5]], g.K.bg, sure, 4)
    }
  },

  everywhere(g, t, s) {
    const hue = [g.K.b, g.K.a, g.K.line][Math.round(s.look) % 3]
    g.box(-50, -26, 58, 38, g.K.line, 0.95, { round: 2.5, wide: 1.8 })
    g.line([[-28, 21], [-14, 21]], g.K.line, 0.95, 2.6)
    g.line([[-21, 12], [-21, 21]], g.K.line, 0.95, 1.8)
    g.box(2, -8, 38, 25, g.K.bg, 0, { fill: 1, round: 2 })
    g.box(2, -8, 38, 25, g.K.line, 0.95, { round: 2, wide: 1.8 })
    g.line([[-2, 21], [44, 21]], g.K.line, 0.95, 2.6)
    g.box(36, -14, 17, 35, g.K.bg, 0, { fill: 1, round: 3 })
    g.box(36, -14, 17, 35, g.K.line, 0.95, { round: 3, wide: 1.8 })
    g.voice(-g.X, g.X, 3, 11, t, 0, { n: 9, c: hue, tight: false })
  },
}

/** What each does by itself on the gallery's wall. */
const swing = (t, every = 8, from = 0.45) => (loop(t, every) > from ? 1 : 0)
const demo = {
  'own-track': (t) => ({ mix: 1 - swing(t, 9, 0.25), m0: 0, m1: swing(t, 9, 0.65), m2: 0 }),
  'raw-sound': (t) => ({ zoom: 0.5 - 0.5 * Math.cos(t * 0.5) }),
  'full-video': (t) => ({ full: swing(t) }),
  offline: (t) => ({ cut: swing(t) }),
  crash: (t) => ({ cut: swing(t, 7, 0.6) }),
  arrives: () => ({ go: 1 }),
  checked: (t) => ({ bad: swing(t, 5, 0.55) }),
  direct: (t) => ({ people: 2 + Math.floor(loop(t, 14) * 7) }),
  'bad-wifi': () => ({ loss: 0.28 }),
  echo: (t) => ({ echo: swing(t, 12, 0.25), noise: swing(t, 12, 0.45), level: swing(t, 12, 0.65) }),
  priority: (t) => ({ room: 1 - swing(t, 9, 0.5) }),
  'green-room': (t) => ({ open: swing(t, 7, 0.5) }),
  chat: () => ({}),
  late: (t) => ({ late: 0.5 - 0.4 * Math.cos(t * 0.5) }),
  takes: (t) => ({ play: loop(t, 12) }),
  timeline: (t) => ({ cut: swing(t, 8, 0.25), pull: swing(t, 8, 0.55) }),
  unchanged: (t) => ({ edit: swing(t, 7, 0.4) }),
  export: (t) => ({ go: swing(t, 8, 0.3) }),
  past: (t) => ({ at: Math.floor(loop(t, 12) * 6) }),
  'no-account': (t) => ({ go: swing(t, 8, 0.3) }),
  friends: (t) => ({ more: swing(t, 10, 0.2), call: swing(t, 10, 0.4) }),
  ringing: (t) => ({ ring: swing(t, 6, 0.35) }),
  devices: (t) => ({ match: swing(t, 7, 0.45) }),
  'own-servers': (t) => ({ own: swing(t, 8, 0.5) }),
  befriend: (t) => ({ me: swing(t, 8, 0.25), them: swing(t, 8, 0.5) }),
  'walk-in': (t) => ({ friend: swing(t, 7, 0.45) }),
  identity: (t) => ({ made: swing(t, 8, 0.4) }),
  recovery: (t) => ({ words: Math.min(12, Math.floor(loop(t, 9) * 17)) }),
  'lost-device': (t) => ({ gone: swing(t, 7, 0.45) }),
  profile: (t) => ({ wild: swing(t, 8, 0.5) }),
  'top-eight': () => ({}),
  handles: () => ({}),
  'known-knock': (t) => ({ sure: swing(t, 7, 0.45) }),
  everywhere: (t) => ({ look: Math.floor(loop(t, 9) * 3) }),
}

/** Puts a toy on a canvas. `wants(t)` says what its controls are set to. */
function play(canvas, name, wants) {
  const now = {}
  let last = 0
  let since = 0
  let stopped = null
  const redraw = animate(canvas, (pen, w, h, t) => {
    const by = clamp(t - last, 0, 0.1)
    last = t
    const want = wants(calm.matches ? 5.2 : t - since)
    for (const key in want) {
      const to = Number(want[key])
      const from = now[key]
      now[key] = calm.matches || from === undefined || Math.abs(to - from) < 0.0005 ? to : mix(from, to, 1 - Math.exp(-by * 7))
    }
    // With the power out, time stands still.
    stopped = want.cut && name === 'crash' ? (stopped ?? t) : null
    pen.save()
    toys[name](stage(pen, w, h, canvas.dataset.on), stopped ?? t, now)
    pen.restore()
  })
  return { redraw, restart: () => (since = last) }
}

/** Every canvas that names a toy gets it. Those on a feature's own page listen to its controls. */
const chosen = {}
const drawings = []
const choose = (key, value) => {
  chosen[key] = value
  for (const d of drawings) d.redraw()
  document.dispatchEvent(new CustomEvent('chosen', { detail: { key, value } }))
}
for (const c of document.querySelectorAll('[data-set]')) {
  const key = c.dataset.set
  if (c.type === 'range') {
    const value = () => (c.dataset.whole === undefined ? c.value / 100 : +c.value)
    chosen[key] = value()
    c.addEventListener('input', () => choose(key, value()))
  } else {
    const [off, on] = [c.textContent, c.dataset.other]
    chosen[key] = c.getAttribute('aria-pressed') === 'true'
    c.addEventListener('click', () => {
      const next = !chosen[key]
      // A button that says something else each time needn't also say it's pressed.
      if (on) c.textContent = next ? on : off
      else c.setAttribute('aria-pressed', next)
      choose(key, next)
    })
  }
}
for (const c of document.querySelectorAll('canvas[data-toy]')) {
  const name = c.dataset.toy
  if (c.dataset.live !== undefined) drawings.push(play(c, name, () => ({ ...demo[name](0), ...chosen })))
  else {
    const it = play(c, name, demo[name])
    const link = c.closest('a')
    const was = c.dataset.on
    const wake = (on) => () => {
      if (link.dataset.wake) c.dataset.on = on ? link.dataset.wake : (was ?? 'dark')
      it.redraw()
    }
    if (link) {
      for (const e of ['pointerenter', 'focus']) link.addEventListener(e, wake(true))
      for (const e of ['pointerleave', 'blur']) link.addEventListener(e, wake(false))
      // The drawing you press becomes the one on the page it opens.
      link.addEventListener('click', () => {
        for (const o of document.querySelectorAll('canvas')) o.style.viewTransitionName = 'none'
        c.style.viewTransitionName = 'toy'
      })
    }
  }
}
