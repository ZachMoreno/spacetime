// What some pages do beyond setting their toy's controls.
'use strict'

const on = (name) => document.body.classList.contains(`f-${name}`)
const heard = (key, then) => document.addEventListener('chosen', (e) => e.detail.key === key && then(e.detail.value))

if ($('flight')) {
  // Every toy, flying out of the wormhole.
  const names = Object.keys(toys)
  const now = names.map(() => ({}))
  animate($('flight'), (pen, w, h, t) => {
    const cx = w * (w < 800 ? 0.5 : 0.64)
    const cy = h * (w < 800 ? 0.56 : 0.5)
    const far = Math.hypot(w, h) * 0.75
    for (let i = 0; i < 26; i++) {
      const d = loop(i / 26 + t * 0.022, 1)
      pen.beginPath()
      pen.arc(cx, cy, far * d ** 2.6, 0, TAU)
      pen.strokeStyle = rgba(i % 5 ? [244, 248, 250] : i % 2 ? ICE : EMBER, 0.24 * clamp(d * 5) * (i % 5 ? 0.6 : 2))
      pen.lineWidth = mix(0.6, 1.6, d)
      pen.stroke()
    }
    const order = names.map((_, i) => [i, loop(i / names.length + t * 0.018, 1)]).sort((a, b) => a[1] - b[1])
    for (const [i, d] of order) {
      const out = d ** 2.3
      const a = i * 2.39996
      const x = cx + Math.cos(a) * far * out * 1.05
      const y = cy + Math.sin(a) * far * out * 0.8
      const size = mix(4, Math.min(w, 1500) * 0.3, out)
      if (size < 9 || x + size < 0 || x - size > w || y + size < 0 || y - size > h) continue
      const want = demo[names[i]](t + i)
      for (const key in want) now[i][key] = calm.matches ? Number(want[key]) : mix(now[i][key] ?? Number(want[key]), Number(want[key]), 0.09)
      // Quieter behind the words.
      const words = w < 800 ? 0.35 : mix(0.16, 1, clamp((x - w * 0.36) / (w * 0.2)))
      pen.save()
      pen.globalAlpha = clamp((size - 9) / 40) * clamp((1 - d) * 7) * words
      pen.translate(x - size / 2, y - size / 3)
      pen.beginPath()
      pen.rect(0, 0, size, size / 1.5)
      pen.clip()
      toys[names[i]](stage(pen, size, size / 1.5, 'dark'), t, now[i])
      pen.restore()
    }
  })
}

if (on('ringing') && !calm.matches) {
  // It rings by itself, once, unless you get there first.
  const button = document.querySelector('[data-set="ring"]')
  const wait = setTimeout(() => button.click(), 1300)
  button.addEventListener('click', () => clearTimeout(wait))
}

if (on('crash')) {
  const button = $('plug')
  button.addEventListener('click', () => {
    const cut = !chosen.cut
    choose('cut', cut)
    button.textContent = cut ? 'Plug it back in' : 'Pull the plug'
    document.querySelector('.outage').classList.toggle('dead', cut)
    // Once it has been drawn, it knows.
    if (cut) setTimeout(() => ($('lost').textContent = `Lost: ${toys.crash.lost.toFixed(2)} seconds. Everything before that is safe.`), 90)
    else $('lost').textContent = 'Every mark is a save.'
  })
}

if (on('arrives')) {
  const clock = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`
  let began = 0
  let made = 0
  let here = 0
  let ticking
  $('rec').addEventListener('click', () => {
    const rolling = $('rec').textContent === 'Rec'
    $('rec').textContent = rolling ? 'Stop' : 'Rec'
    choose('go', true)
    if (rolling) {
      began = performance.now()
      here = made = 0
      clearInterval(ticking)
    }
    const stop = !rolling
    if (rolling) ticking = setInterval(() => {
      if ($('rec').textContent === 'Stop') made = (performance.now() - began) / 1000
      // A moment behind, and then level.
      here = Math.max(here, Math.min(made, (performance.now() - began) / 1000 - 1.6))
      $('made').textContent = clock(made)
      $('here').textContent = clock(Math.max(0, here))
      if ($('rec').textContent === 'Rec' && here >= made) clearInterval(ticking)
    }, 100)
    else if (stop) made = (performance.now() - began) / 1000
  })
}

if (on('checked')) {
  const bytes = (s) => new TextEncoder().encode(s).slice(0, 64)
  let before = ''
  const show = () => {
    const hash = blake3(bytes($('words').value))
    let changed = 0
    $('hash').replaceChildren(...[...hash].map((c, i) => {
      const el = document.createElement('i')
      el.textContent = c
      if (before && before[i] !== c) {
        el.className = 'new'
        changed++
      }
      return el
    }))
    if (changed) $('changed').textContent = `${changed} of 64 characters changed. A damaged piece can’t pass for a good one.`
    before = hash
  }
  $('words').addEventListener('input', show)
  show()
}

if (on('direct')) heard('people', (n) => ($('links').textContent = `${n} people, ${(n * (n - 1)) / 2} connection${n > 2 ? 's' : ''}`))

if (on('bad-wifi')) {
  const words = 'So the lighthouse keeper looks at me and says, that’s not a boat.'.split(' ')
  const show = (loss) => {
    const gone = words.map((_, i) => luck(i * 5.3 + 2) < loss)
    $('sentence').replaceChildren(...words.flatMap((w, i) => {
      const el = document.createElement('span')
      el.textContent = w
      el.className = !gone[i] ? '' : gone[i + 1] ? 'gone' : 'saved'
      return [el, ' ']
    }))
  }
  heard('loss', show)
  show(chosen.loss)
}

if (on('chat')) {
  const counts = new Map()
  for (const e of ['👍', '❤️', '😂', '🎉', '😮', '😢', '👏', '🔥', '🙏', '👀', '💯', '👎']) {
    const b = document.createElement('button')
    b.type = 'button'
    b.textContent = e
    b.setAttribute('aria-label', `React with ${e}`)
    b.addEventListener('click', () => {
      counts.set(e, (counts.get(e) ?? 0) + 1)
      $('got').replaceChildren(...[...counts].map(([k, n]) => {
        const s = document.createElement('span')
        s.textContent = `${k} ${n}`
        return s
      }))
    })
    $('react').append(b)
  }
}

if (on('late')) heard('late', (v) => ($('arrive').textContent = `Priya joins at 14:${String(Math.round(v * 50)).padStart(2, '0')}`))

if (on('takes')) {
  const LONG = 95
  const clock = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`
  let at = 0.18
  let playing
  let last
  const seek = (v) => {
    at = clamp(v)
    choose('play', at)
    $('reel-at').textContent = `${clock(at * LONG)} of ${clock(LONG)}`
  }
  const stop = () => {
    cancelAnimationFrame(playing)
    playing = undefined
    $('run').textContent = 'Play'
  }
  const go = (now) => {
    seek(at + (now - (last ?? now)) / 1000 / LONG * 6)
    last = now
    if (at >= 1) stop()
    else playing = requestAnimationFrame(go)
  }
  $('run').addEventListener('click', () => {
    if (playing) return stop()
    if (at >= 1) at = 0
    last = undefined
    $('run').textContent = 'Pause'
    playing = requestAnimationFrame(go)
  })
  const press = (e) => {
    const box = $('reel').getBoundingClientRect()
    // The drawing leaves a little room at either end.
    const edge = 5 * Math.min(box.width / 120, box.height / 80)
    seek((e.clientX - box.left - edge) / (box.width - 2 * edge))
  }
  $('reel').addEventListener('pointerdown', (e) => {
    $('reel').setPointerCapture(e.pointerId)
    press(e)
  })
  $('reel').addEventListener('pointermove', (e) => e.buttons && press(e))
  choose('play', at)
}

if (on('past')) {
  const days = [...$('days').querySelectorAll('button')]
  const pick = (i) => {
    choose('at', i)
    days.forEach((b, j) => b.setAttribute('aria-pressed', i === j))
  }
  days.forEach((b, i) => b.addEventListener('click', () => pick(i)))
  pick(0)
}

if (on('everywhere')) {
  const looks = [...document.querySelectorAll('[data-look]')]
  for (const b of looks) b.addEventListener('click', () => {
    for (const o of looks) o.setAttribute('aria-pressed', o === b)
    for (const v of ['--c', '--d']) $('wear').style.setProperty(v, b.style.getPropertyValue(v))
    $('wear').style.setProperty('--r', ['26px', '0px', '60px'][b.dataset.look])
    choose('look', Number(b.dataset.look))
  })
}

if (on('timeline')) {
  const canvas = $('editor')
  const LONG = 60
  const people = ['Maya', 'Jonas', 'Priya']
  const colours = [ICE, [244, 248, 250], EMBER]
  // Each clip plays `from` to `to` of its lane's recording, starting at `at`.
  let clips = [[0, 0, 52], [1, 0, 47], [2, 9, 56]].map(([lane, a, b], id) => ({ id, lane, at: a, from: a, to: b }))
  let next = 3
  let line = 24
  let picked = null
  let grab = null
  const before = []
  const say = (words) => ($('e-say').textContent = words)
  const redraw = animate(canvas, (pen, w, h) => {
    const x = (s) => 12 + (s / LONG) * (w - 24)
    const tall = (h - 24) / 3
    pen.lineCap = 'round'
    for (const c of clips) {
      const y = 12 + c.lane * tall
      const left = x(c.at)
      const wide = x(c.at + c.to - c.from) - left
      const hue = colours[c.lane]
      pen.beginPath()
      pen.roundRect(left + 1, y + 4, Math.max(2, wide - 2), tall - 8, 9)
      pen.fillStyle = rgba(hue, c.id === picked ? 0.34 : 0.12)
      pen.fill()
      pen.lineWidth = c.id === picked ? 3 : 1.2
      pen.strokeStyle = rgba(hue, 0.95)
      pen.stroke()
      pen.save()
      pen.clip()
      pen.beginPath()
      for (let px = left + 5; px < left + wide - 3; px += 4) {
        const s = c.from + ((px - left) / (w - 24)) * LONG
        const loud = 2 + (tall * 0.33) * speech(s * 0.8, c.lane * 0.7) * (0.55 + 0.45 * luck(Math.round(s * 9)))
        pen.moveTo(px, y + tall / 2 + 8 - loud)
        pen.lineTo(px, y + tall / 2 + 8 + loud)
      }
      pen.lineWidth = 2
      pen.stroke()
      pen.font = "600 15px 'Instrument Sans', system-ui, sans-serif"
      pen.fillStyle = rgba(hue, 1)
      pen.fillText(people[c.lane], left + 12, y + 24)
      pen.restore()
    }
    pen.beginPath()
    pen.moveTo(x(line), 0)
    pen.lineTo(x(line), h)
    pen.lineWidth = 2.5
    pen.strokeStyle = '#ff4b3a'
    pen.stroke()
  })
  const refresh = () => {
    $('e-delete').disabled = picked === null
    $('e-undo').disabled = !before.length
    redraw()
  }
  const change = (to) => {
    before.push(clips)
    clips = to
    refresh()
  }
  const split = () => {
    const under = clips.filter((c) => (picked === null || c.id === picked) && line > c.at + 0.3 && line < c.at + c.to - c.from - 0.3)
    if (!under.length) return say('The line isn’t over a clip that can be split.')
    change(clips.flatMap((c) => {
      if (!under.includes(c)) return [c]
      const at = c.from + line - c.at
      return [{ ...c, to: at }, { ...c, id: next++, at: line, from: at }]
    }))
    say(under.length > 1 ? 'Split everyone at the line.' : 'Split.')
  }
  const remove = () => {
    if (picked === null) return
    const id = picked
    picked = null
    change(clips.filter((c) => c.id !== id))
    say('Gone from the edit. The recording still has it.')
  }
  const undo = () => {
    if (!before.length) return
    clips = before.pop()
    if (!clips.some((c) => c.id === picked)) picked = null
    refresh()
    say('Back as it was.')
  }
  $('e-split').addEventListener('click', split)
  $('e-delete').addEventListener('click', remove)
  $('e-undo').addEventListener('click', undo)
  const place = (e) => {
    const box = canvas.getBoundingClientRect()
    const per = LONG / (box.width - 24)
    return { s: (e.clientX - box.left - 12) * per, lane: Math.floor((e.clientY - box.top - 12) / ((box.height - 24) / 3)), per }
  }
  const under = ({ s, lane, per }) => clips.findLast((c) => c.lane === lane && s > c.at - 5 * per && s < c.at + c.to - c.from + 5 * per)
  const part = (c, { s, per }) => (s < c.at + 11 * per ? 'start' : s > c.at + c.to - c.from - 11 * per ? 'end' : 'all')
  canvas.addEventListener('pointerdown', (e) => {
    canvas.setPointerCapture(e.pointerId)
    const p = place(e)
    const c = under(p)
    picked = c?.id ?? null
    line = clamp(p.s, 0, LONG)
    grab = c ? { was: clips, c, part: part(c, p), s: p.s } : { line: true }
    if (c) say(`${people[c.lane]}’s clip. Drag it, trim it, split it or delete it.`)
    refresh()
  })
  canvas.addEventListener('pointermove', (e) => {
    const p = place(e)
    if (!grab) {
      const c = under(p)
      canvas.style.cursor = !c ? 'crosshair' : part(c, p) === 'all' ? 'grab' : 'ew-resize'
      return
    }
    if (grab.line) line = clamp(p.s, 0, LONG)
    else {
      const { c, s } = grab
      const by = p.s - s
      const long = c.to - c.from
      const to = { ...c }
      if (grab.part === 'all') to.at = clamp(c.at + by, 0, LONG - long)
      // Never more of it than was recorded.
      else if (grab.part === 'end') to.to = clamp(c.to + by, c.from + 1, Math.min(56, c.from + LONG - c.at))
      else {
        const go = clamp(by, -Math.min(c.at, c.from), long - 1)
        to.at += go
        to.from += go
      }
      if (Math.abs(by) > 2 * p.per || clips !== grab.was) clips = grab.was.map((o) => (o === c ? to : o))
    }
    redraw()
  })
  const drop = () => {
    if (grab?.was && clips !== grab.was) before.push(grab.was)
    grab = null
    refresh()
  }
  canvas.addEventListener('pointerup', drop)
  canvas.addEventListener('pointercancel', drop)
  canvas.addEventListener('keydown', (e) => {
    const k = e.key.toLowerCase()
    if ((e.ctrlKey || e.metaKey) && k === 'z') undo()
    else if (e.ctrlKey || e.metaKey || e.altKey) return
    else if (k === 's') split()
    else if (k === 'delete' || k === 'backspace') remove()
    else if (k === 'arrowleft' || k === 'arrowright') {
      line = clamp(line + (k === 'arrowleft' ? -1 : 1), 0, LONG)
      redraw()
    } else return
    e.preventDefault()
  })
}

if (on('befriend')) {
  const show = () => ($('vowed').textContent = chosen.me && chosen.them ? 'You’re friends.' : chosen.me || chosen.them ? 'One yes isn’t enough.' : 'Nobody’s friends yet.')
  heard('me', show)
  heard('them', show)
}

if (on('identity')) heard('made', (v) => ($('made-say').textContent = v < 0.35
  ? 'You’re nobody in particular, and you can record all you like.'
  : v < 0.9 ? 'You’ve met someone you’d like to call again.' : 'Now you’re someone, on your own device.'))

if (on('recovery')) {
  const words = [...document.querySelectorAll('.poem li')]
  const show = (n) => {
    words.forEach((w, i) => w.classList.toggle('found', i < n))
    $('words-say').textContent = n === 12 ? 'All 12. Welcome back.' : `${n} of 12. Nobody home yet.`
  }
  heard('words', show)
  show(chosen.words)
}

if (on('lost-device')) heard('gone', (gone) => $('mine-all').classList.toggle('cut', gone))

if (on('known-knock')) heard('sure', (sure) => {
  $('says').textContent = sure ? 'Priya' : '“Priya”'
  $('proof').textContent = sure ? 'is really Priya' : 'is what they typed'
})

if (on('profile')) {
  const all = [...document.querySelectorAll('[data-dress]')]
  for (const b of all) b.addEventListener('click', () => {
    for (const o of all) o.setAttribute('aria-pressed', o === b)
    $('myspace').className = `myspace ${b.dataset.dress}`
  })
}

if (on('handles')) $('ask').addEventListener('submit', (e) => {
  e.preventDefault()
  $('answer').textContent = 'If that’s someone’s handle, they’ll get your request.'
})

if (on('top-eight')) {
  const list = $('eight')
  list.addEventListener('click', (e) => {
    const row = e.target.closest('li')
    if (!row) return
    const all = [...list.children]
    const was = all.indexOf(row)
    const name = (li) => li.textContent.trim()
    if (!was) return void ($('gossip').textContent = `${name(row)} is already number one, and knows it.`)
    const old = name(all[0])
    const from = new Map(all.map((li) => [li, li.getBoundingClientRect()]))
    list.prepend(row)
    e.target.focus({ preventScroll: true })
    if (!calm.matches) for (const li of all) {
      const [a, b] = [from.get(li), li.getBoundingClientRect()]
      li.animate([{ transform: `translate(${a.left - b.left}px, ${a.top - b.top}px)` }, { transform: 'none' }], { duration: 420, easing: 'cubic-bezier(0.2, 0.8, 0.2, 1)' })
    }
    $('gossip').textContent = `${name(row)} is number one. ${old} would like a word.`
  })
}
