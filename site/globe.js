// At the foot of every page: the Earth as it is right now, and somebody to call.
// Coastlines are from Natural Earth, which is in the public domain.
'use strict'

{
  // One bit for every 1.2 degrees: land, or sea.
  const [MW, MH] = [300, 150]
  const map = atob('AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAP4fAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA8P//x7n//w8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPj/////////fwAAAAAAAAAAAAAABwAAAAAAAAAAAAAAAAAAAADA///H/////38AAAD7DwAgAAAAAPgBAAAAAAAAAAAAAAAAAAAgOPP/x///////AwAA+B8AAAAAAAAA/AMAAAAAAAAAAAAAAAAAHAPg8B/8/////z8AAAAcAwAAAAAAAAA8AAAAAAAAAAAAAAAAAPDP4H3/AP//////AwAAAAAAAADgBwAA8P8BAAAAAAAAAAAAAAAA4D/M/gcA4P///z8AAAAAAAAA4AMAgP//HwAAfgYAAAAAAAAAAPwBADy3AAD4////AQAAAAAAAIAHAMD///8AAAABAAAAAAAAAADA/3f++X8AAP///w8AAAAAAAAAHAAH/v////8BfAAAABAAAAAAALz/h5//PwDw////AAAAAAAAAOAB/P//////P///AAAAAID/DwAI8P/h8/8fAP7//w8AAAAA/wAAAMD3//////////8HAAAA/v//////H/t4/APg//8fAAAAAP7/AQDw/f//////////////B/D////////538P+APz/HwAAAAD8//+Y///3//////////////8P/v////////8/4D/g/z8AAAAA4P//n/////////////////////j//////////4C/A/w/APwDAAD//Yf//////////////////w8C//////////89/g+A/wCAPwAA/O////////////////////9/AOD/////////hwL8APgPAAAAAPA//////////////////////w8A/////////x8APgAAfgAAAADA//H///////////////////8fAPD/////////AOAPAMADAAAAAPwf///////////////////4PwAA+Dfg/////w8A/hgAAAAAAADA/+P/////////////////BwcAAAA8APj/////AeD/AwAAAAAABJgP/P//////////////DwA8AAAAwAYA+P////8A/H8AAAAAAOAA9vD//////////////z8A8AMAAIADAAD/////P8D/DwAAAAAADuAH////////////////AQA/AAAABgAA4P////8///8DAAAAANgDHv///////////////w8A8AEAAAAAAID8//////P/fwAAAADAOfj/////////////////HwAPAAAAAAAAgP////8///8PAAAAANzn//////////////////8DMAAAAAAAAAD4/////////wAAAAAA/P//////////////////PwAAAAAAAAAAAP///////3cMAAAAAAD8/////////////////38DAAAAAAAAAADg////////4AMAAAAA+P//////////////////NwAAAAAAAAAAAPz//////w8+AAAAAID//////////////////z8BAAAAAAAAAACA////////DwAAAAAA4P///+9//P//////////AQAAAAAAAAAAAPj//////38AAAAAAAD+3//H/uH//////////w8BAAAAAAAAAACA//////+fAAAAAAAA4N/5P8Af/v////////9/cAAAAAAAAAAAAPz//////wAAAAAAAPwfOP4D8MP//////////4IDAAAAAAAAAADA//////8HAAAAAACA/yDPPx9/+P////////8HCAAAAAAAAAAAAPz/////HwAAAAAAAPgHwj3//4f/////////P4AAAAAAAAAAAACA//////8AAAAAAADAPyCI8/9/+P///////8EBDAAAAAAAAAAAAPD/////BwAAAAAAAPwDYDD//4f///////8fPMAAAAAAAAAAAAAA/////38AAAAAAAAAj38A4f///f///////48DDwAAAAAAAAAAAOD/////BwAAAAAAAGD+BwAg//////////8/OH4AAAAAAAAAAAAA/P///z8AAAAAAAAA/38AAPD//////////wP4AQAAAAAAAAAAAAD/////AAAAAAAAAPj/DwCA//////////9/wAMAAAAAAAAAAAAA4P///wcAAAAAAADA//+HB/j//////////w8MAAAAAAAAAAAAAAD2//8/AAAAAAAAAPz/////////////////AAAAAAAAAAAAAAAAQP//DwcAAAAAAADA//////9//////////w8AAAAAAAAAAAAAAADo/wNgAAAAAAAAAP///////+f/////////AAAAAAAAAAAAAAAAgP0fAAYAAAAAAAD4//////P//P///////wcAAAAAAAAAAAAAAACw/wHAAAAAAAAAwP////9//x/8//////8/AAAAAAAAAAAAAAAAAPIfAAAAAAAAAAD+/////+//GcD//////wkAAAAAAAAAAAAAAABA/gEAAAAAAAAA4P///////P8H+P/////PAAAAAAAAAAAAAAAAAMAfAB8AAAAAAAD//////9///wD/////PwAAAAAAAAAAAAAAAAAA/IEDBwAAAAAA8P//////+f8H8P+H/28AAAAAAAAAAAAQAAAAAMA/HMAEAAAAAAD//////x//fwD4P/h/BgAAAAAAAAAAAAAAAAAA+OcB4AEAAAAA8P//////8/8DgP8B/ycAAAAAAAAAAAAAAAAAAAD+HwAAAAAAAAD//////z/+HwD4D+B/AAwAAAAAAAAAAAAAAAAAAP8BAAAAAAAA8P//////xz8AgD8A/g/AAAAAAAAAAAAAAAAAAAAA/wEAAAAAAAD////////8AQDwAYD/AQwAAAAAAAAAAAAAAAAAAMAfAAAAAAAA8P//////3wcAAB8A8B/AAQAAAAAAAAAAAAAAAAAA4AEAAAAAAAD///////8PAADwAQD/ASAAAAAAAAAAAAAAAAAAAAAc4AEAAAAA4P//////PxgAAB4AEB8ABQAAAAAAAAAAAAAAAAAAgIH/BwAAAAD8////////AQDgAQDhADAAAAAAAAAAAAAAAAAAAACw/f8AAAAAgP///////w8AADwAEAQABQAAAAAAAAAAAAAAAAAAAOT/HwAAAAD4////////AAAAAwADAPAAAAAAAAAAAAAAAAAAAAAA/v8DAAAAAP///////wcAACAAYAAIBgAAAAAAAAAAAAAAAAAAAOD//wMAAADAf/z///9/AAAAAEAMwAEAAAAAAAAAAAAAAAAAAAAA/v9/AAAAAAiA/////wMAAAAAzAAeAAAAAAAAAAAAAAAAAAAAAOD//w8AAAAAAMD///8fAAAAAIAd8AAAAAAAAAAAAAAAAAAAAAAA////AAAAAAAA/P///wAAAAAA8MEfAAAAAAAAAAAAAAAAAAAAAPj//w8AAAAAAMD///8HAAAAAAAO/j0BAAAAAAAAAAAAAAAAAACA////AwAAAAAA/v//PwAAAAAA4OFPAAEAAAAAAAAAAAAAAAAAAPj///8BAAAAAMD///8BAAAAAAAc/g44AgAAAAAAAAAAAAAAAACA/////wEAAAAA/P//DwAAAAAAgMPnIP8BAAAAAAAAAAAAAAAAAPz///9/AAAAAID//38AAAAAAAB4ABzgfzAAAAAAAAAAAAAAAADA/////x8AAAAA8P//BwAAAAAAAAYAAfCPAQAAAAAAAAAAAAAAAPj/////AQAAAAD//38AAAAAAADABQAA/oEAAAAAAAAAAAAAAAAA/////x8AAAAA4P//BwAAAAAAAPgDAOAfAAAAAAAAAAAAAAAAAPD/////AQAAAAD+/38AAAAAAAAAAMUAOAMAAAAAAAAAAAAAAAAA/v///w8AAAAA4P//DwAAAAAAAAAAAgBgAAAAAAAAAAAAAAAAAOD///9/AAAAAAD+//8AAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAA/P///wcAAAAA4P//DwAAAAAAAAAAgA8DAAAAAAAAAAAAAAAAAMD///8/AAAAAAD////AAAAAAAAAAAD8MAAAAAAAAAAAAAAAAAAA+P///wMAAAAA8P//Dw4AAAAAAAAA/AcHAAAAAAAAAAAAAAAAAAD///8/AAAAAAD////4AAAAAAAAAOD/8QAAAAAAAAAAAAAAAAAAwP///wMAAAAA8P//gw8AAAAAAAAA//8PAAAAAAAAAAAAAAAAAAD4//8fAAAAAAD//x94AAAAAAAAAPD//wAAAAAAAAAAAAAAAAAAgP///wEAAAAA4P//gAcAAAAAAADA//8fAAAAAAAAAAAAAAAAAADw//8PAAAAAAD+/wd4AAAAAAAAgP///wOAAAAAAAAAAAAAAAAAgP///wAAAAAAwP//wAMAAAAAAAD+//9/ABAAAAAAAAAAAAAAAAD4//8DAAAAAAD8/w88AAAAAAAA4P///w8AAAAAAAAAAAAAAAAAgP//BwAAAAAAwP9/gAMAAAAAAAD+////AQAAAAAAAAAAAAAAAAD4/z8AAAAAAAD8/wMAAAAAAAAA4P///z8AAAAAAAAAAAAAAAAAgP//AwAAAAAAgP8/AAAAAAAAAAD+////AwAAAAAAAAAAAAAAAAD4/z8AAAAAAAD4/wEAAAAAAAAA4P///z8AAAAAAAAAAAAAAAAAwP//AQAAAAAAAP8fAAAAAAAAAAD8////AwAAAAAAAAAAAAAAAAD8/w8AAAAAAADw/wAAAAAAAAAAwP///z8AAAAAAAAAAAAAAAAAwP9/AAAAAAAAAP4HAAAAAAAAAAD8////AwAAAAAAAAAAAAAAAAD8/wcAAAAAAADgPwAAAAAAAAAAwD/A/x8AAAAAAAAAAAAAAAAAwP8/AAAAAAAAAH4AAAAAAAAAAAD8Afj/AAAAAAAAAAAAAAAAAAD8fwAAAAAAAAAAAAAAAAAAAAAAAAAA/g8AQAAAAAAAAAAAAAAA4P8HAAAAAAAAAAAAAAAAAAAAAAAAAMB/AAAIAAAAAAAAAAAAAAD+fwAAAAAAAAAAAAAAAAAAAAAAAAAA+AcAAAMAAAAAAAAAAAAA4P8BAAAAAAAAAAAAAAAAAAAAAAAAAAAIAAB4AAAAAAAAAAAAAAD+AwAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAgAMAAAAAAAAAAAAA8D8AAAAAAAAAAAAAAAAAAAAAAAAAAAA4AAAeAAAAAAAAAAAAAAD/AQAAAAAAAAAAAAAAAAAAAAAAAAAAgAMAcAAAAAAAAAAAAAAA4A8AAAAAAAAAAAAAAAAAAAAAAAAAAAAQAIADAAAAAAAAAAAAAAD/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAHgAAAAAAAAAAAAAA+AMAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOAAAAAAAAAAAAAAAIB/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA+AcAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAIA/AAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAAAAAAAAAAAA+AEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAIAfEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA8AMAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAB+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAMAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAMAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADAAwAAAAAAAAAAAAAAPgAAgAA8fLD9AAAAAAAAAAAAAAAAAAAAAAwAAAAAAAAAAAAAAP+fA+D///////8PAAAAAAAAAAAAAAAAAADoAQAAAAAAAAAAAAz///+A//////////8AAAAAAAAAAAAAAAAAwD8AAAAAAAAA4w/8////j////////////wAAAAAAAAAAAAAAAAD/BwAAAABg/////////3/8////////////DwAAAAAAAAAA4AEA8H8AAAAAgP////////////////////////8AAAAAAAAABwD//z//BwAAAAD+////////////////////////BwAAAADg/////P///x8AAAAA8P///////////////////////w8AAAAA8P////////8/AAAAAPz///////////////////////9/AAAAwP//////////DwAAAAD//////////////////////////wcAAMD4/////////z8AAOAD////////////////////////////AQAAGMD/////////A4CAPyD+/////////////////////////wEAAAAA/P////////+PD3wA/v////////////////////////8PAAAAAPz////////////A/////////////////////////////wMAAADA////////////////////////////////////////////B/D/AOD/////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////')
  const land = (lat, lon) => {
    const i = Math.min(MH - 1, Math.floor(((90 - lat) / 180) * MH)) * MW + (Math.floor(((lon + 180) / 360) * MW) % MW)
    return (map.charCodeAt(i >> 3) >> (i & 7)) & 1
  }
  const CITIES = [
    ['Los Angeles', 34.1, -118.2, 'America/Los_Angeles'], ['Vancouver', 49.3, -123.1, 'America/Vancouver'], ['Anchorage', 61.2, -149.9, 'America/Anchorage'],
    ['Honolulu', 21.3, -157.9, 'Pacific/Honolulu'], ['Denver', 39.7, -105, 'America/Denver'], ['Mexico City', 19.4, -99.1, 'America/Mexico_City'],
    ['Chicago', 41.9, -87.6, 'America/Chicago'], ['New York', 40.7, -74, 'America/New_York'], ['Toronto', 43.7, -79.4, 'America/Toronto'],
    ['Havana', 23.1, -82.4, 'America/Havana'], ['Bogotá', 4.7, -74.1, 'America/Bogota'], ['Lima', -12, -77, 'America/Lima'],
    ['Santiago', -33.4, -70.7, 'America/Santiago'], ['Buenos Aires', -34.6, -58.4, 'America/Argentina/Buenos_Aires'], ['São Paulo', -23.6, -46.6, 'America/Sao_Paulo'],
    ['Halifax', 44.6, -63.6, 'America/Halifax'], ['Reykjavík', 64.1, -21.9, 'Atlantic/Reykjavik'], ['Dakar', 14.7, -17.5, 'Africa/Dakar'],
    ['Accra', 5.6, -0.2, 'Africa/Accra'], ['Lagos', 6.5, 3.4, 'Africa/Lagos'], ['Casablanca', 33.6, -7.6, 'Africa/Casablanca'],
    ['Lisbon', 38.7, -9.1, 'Europe/Lisbon'], ['London', 51.5, -0.1, 'Europe/London'], ['Madrid', 40.4, -3.7, 'Europe/Madrid'],
    ['Paris', 48.9, 2.3, 'Europe/Paris'], ['Berlin', 52.5, 13.4, 'Europe/Berlin'], ['Oslo', 59.9, 10.8, 'Europe/Oslo'],
    ['Rome', 41.9, 12.5, 'Europe/Rome'], ['Warsaw', 52.2, 21, 'Europe/Warsaw'], ['Athens', 38, 23.7, 'Europe/Athens'],
    ['Kyiv', 50.5, 30.5, 'Europe/Kyiv'], ['Istanbul', 41, 29, 'Europe/Istanbul'], ['Cairo', 30, 31.2, 'Africa/Cairo'],
    ['Nairobi', -1.3, 36.8, 'Africa/Nairobi'], ['Kinshasa', -4.3, 15.3, 'Africa/Kinshasa'], ['Johannesburg', -26.2, 28, 'Africa/Johannesburg'],
    ['Cape Town', -33.9, 18.4, 'Africa/Johannesburg'], ['Antananarivo', -18.9, 47.5, 'Indian/Antananarivo'], ['Dubai', 25.2, 55.3, 'Asia/Dubai'],
    ['Karachi', 24.9, 67, 'Asia/Karachi'], ['Delhi', 28.6, 77.2, 'Asia/Kolkata'], ['Mumbai', 19.1, 72.9, 'Asia/Kolkata'],
    ['Dhaka', 23.8, 90.4, 'Asia/Dhaka'], ['Almaty', 43.2, 76.9, 'Asia/Almaty'], ['Novosibirsk', 55, 82.9, 'Asia/Novosibirsk'],
    ['Bangkok', 13.8, 100.5, 'Asia/Bangkok'], ['Singapore', 1.4, 103.8, 'Asia/Singapore'], ['Jakarta', -6.2, 106.8, 'Asia/Jakarta'],
    ['Manila', 14.6, 121, 'Asia/Manila'], ['Hong Kong', 22.3, 114.2, 'Asia/Hong_Kong'], ['Ulaanbaatar', 47.9, 106.9, 'Asia/Ulaanbaatar'],
    ['Seoul', 37.6, 127, 'Asia/Seoul'], ['Tokyo', 35.7, 139.7, 'Asia/Tokyo'], ['Perth', -31.9, 115.9, 'Australia/Perth'],
    ['Sydney', -33.9, 151.2, 'Australia/Sydney'], ['Auckland', -36.8, 174.8, 'Pacific/Auckland'], ['Suva', -18.1, 178.4, 'Pacific/Fiji'],
  ].map(([name, lat, lon, zone]) => ({ name, lat, lon, zone, at: point(lat, lon) }))

  const RAD = Math.PI / 180
  function point(lat, lon) {
    const [a, b] = [(lat * Math.PI) / 180, (lon * Math.PI) / 180]
    return [Math.cos(a) * Math.sin(b), Math.sin(a), Math.cos(a) * Math.cos(b)]
  }
  const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
  const turnTo = (from, to) => ((((to - from + 180) % 360) + 360) % 360) - 180

  const dots = []
  for (let lat = -84; lat < 84; lat += 1.45) {
    const each = 1.45 / Math.cos(lat * RAD)
    for (let lon = -180; lon < 180; lon += each) if (land(lat, lon)) dots.push(point(lat, lon))
  }

  // The clock says roughly where you are. Nobody else is told.
  const hours = (zone, now) => {
    const p = Object.fromEntries(new Intl.DateTimeFormat('en-GB', { timeZone: zone, weekday: 'short', hour: 'numeric', minute: 'numeric', hourCycle: 'h23' }).formatToParts(now).map((x) => [x.type, x.value]))
    return +p.hour + p.minute / 60
  }
  const canTell = CITIES.filter((c) => {
    try {
      return hours(c.zone, new Date()) >= 0
    } catch {
      return false
    }
  })
  const mine = Intl.DateTimeFormat().resolvedOptions().timeZone
  const you = canTell.find((c) => c.zone === mine) ?? canTell.reduce((best, c) => {
    const now = new Date()
    const own = now.getHours() + now.getMinutes() / 60
    const off = (x) => Math.min(Math.abs(hours(x.zone, now) - own), 24 - Math.abs(hours(x.zone, now) - own))
    return off(c) < off(best) ? c : best
  }, CITIES[22])
  const others = canTell.filter((c) => c !== you)

  const canvas = $('mouth')
  const line = $('apart')
  const inMiles = /-(US|GB|LR|MM)$/.test(navigator.language)
  let them = others[0]
  let started = null
  let chosen = false
  let face = { lon: you.lon + 40, lat: 12 }
  let goal = { ...face }
  let spin = 0
  let grab = null
  let over = null
  let last = 0
  let shape = null
  let seen = []

  /** Rings someone. `picked` says a person asked for it. */
  function call(city, picked) {
    them = city
    started = null
    chosen = picked
    const [a, b] = [you.at, city.at]
    const mid = [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
    const long = Math.hypot(...mid) || 1
    goal = { lon: Math.atan2(mid[0], mid[2]) / RAD, lat: clamp(Math.asin(mid[1] / long) / RAD, -30, 52) }
    spin = 0
    if (calm.matches) face = { ...goal }
    const far = Math.acos(clamp(dot(a, b), -1, 1)) * (inMiles ? 3959 : 6371)
    const now = new Date()
    const clock = now.toLocaleTimeString([], { timeZone: city.zone, hour: 'numeric', minute: '2-digit' })
    const h = hours(city.zone, now)
    const mood = h < 5 ? 'Someone’s always up.' : h < 11 ? 'Good morning.' : h < 17 ? 'Good afternoon.' : h < 22 ? 'Good evening.' : 'Still up.'
    line.setAttribute('aria-live', picked ? 'polite' : 'off')
    line.innerHTML = '<b></b> <span></span>'
    line.firstChild.textContent = `${city.name}, ${(Math.round(far / 10) * 10).toLocaleString()} ${inMiles ? 'miles' : 'km'} away.`
    line.lastChild.textContent = `It’s ${clock} there. ${mood}`
    redraw()
  }
  const anyone = (picked) => {
    const now = new Date()
    const far = others.filter((c) => c !== them && dot(c.at, you.at) < 0.75)
    const up = far.filter((c) => hours(c.zone, now) >= 7 && hours(c.zone, now) < 23)
    const from = up.length ? up : far
    call(from[Math.floor(Math.random() * from.length)], picked)
  }

  const redraw = animate(canvas, (pen, w, h, t) => {
    const still = calm.matches
    const by = still ? 0 : clamp(t - last, 0, 0.05)
    last = t
    started ??= t
    const since = still ? 4 : t - started
    if (!still && !grab && !over && since > (chosen ? 16 : 8.5)) anyone(false)

    const wide = w >= 900
    const R = wide ? Math.min(h * 0.56, w * 0.375) : Math.min(w * 0.5, h * 0.52)
    const cx = wide ? w * 0.735 : w * 0.5
    const cy = wide ? h * 0.67 : h * 0.62
    if (!grab) {
      if (Math.abs(spin) > 0.5) {
        face.lon -= spin * by
        spin *= Math.exp(-by * 2.2)
        if (Math.abs(spin) <= 0.5) goal = { ...face }
      } else if (!over) {
        const go = 1 - Math.exp(-by * 1.9)
        face.lon += turnTo(face.lon, goal.lon + 7 * Math.sin(t * 0.12)) * go
        face.lat += (goal.lat - face.lat) * go
      }
    }
    // Which way is up, right and towards us.
    const [sl, cl, sa, ca] = [Math.sin(face.lon * RAD), Math.cos(face.lon * RAD), Math.sin(face.lat * RAD), Math.cos(face.lat * RAD)]
    const see = (p) => {
      const z = p[0] * sl + p[2] * cl
      return [p[0] * cl - p[2] * sl, p[1] * ca - z * sa, p[1] * sa + z * ca]
    }
    const put = (p, up = 1) => {
      const [x, y, z] = see(p)
      return [cx + x * R * up, cy - y * R * up, z]
    }
    shape = { cx, cy, R }

    // Where the sun is overhead, this minute.
    const now = new Date()
    const day = (Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate()) - Date.UTC(now.getUTCFullYear(), 0, 0)) / 864e5
    const sun = point(-23.44 * Math.cos((2 * Math.PI * (day + 10)) / 365.25), (12 - now.getUTCHours() - now.getUTCMinutes() / 60) * 15)
    const [sx, sy, sz] = see(sun)

    // Stars that don't move, and air that glows on the side the sun is.
    for (let i = 0; i < 90; i++) {
      const a = Math.abs(Math.sin(i * 127.1) * 43758.5) % 1
      const b = Math.abs(Math.sin(i * 311.7) * 24634.6) % 1
      pen.fillStyle = `rgba(244,248,250,${0.12 + 0.3 * ((a * 7) % 1)})`
      pen.fillRect(a * w, b * h, 1.4, 1.4)
    }
    const air = pen.createRadialGradient(cx, cy, R * 0.97, cx, cy, R * 1.22)
    air.addColorStop(0, rgba(ICE, 0.42))
    air.addColorStop(0.25, rgba(ICE, 0.14))
    air.addColorStop(1, rgba(ICE, 0))
    pen.fillStyle = air
    pen.beginPath()
    pen.arc(cx, cy, R * 1.22, 0, 2 * Math.PI)
    pen.fill()
    const flat = Math.hypot(sx, sy) || 1
    const sea = pen.createLinearGradient(cx + (sx / flat) * R, cy - (sy / flat) * R, cx - (sx / flat) * R, cy + (sy / flat) * R)
    const lit = clamp(0.5 + sz * 0.5)
    sea.addColorStop(0, '#1d4258')
    sea.addColorStop(clamp(0.25 + lit * 0.45), '#132a38')
    sea.addColorStop(1, lit > 0.85 ? '#17303f' : '#0a1015')
    pen.fillStyle = sea
    pen.beginPath()
    pen.arc(cx, cy, R, 0, 2 * Math.PI)
    pen.fill()

    // Land: bright where it's day.
    const shades = Array.from({ length: 6 }, () => new Path2D())
    const each = R * 0.0094
    for (const p of dots) {
      const z = p[1] * sa + (p[0] * sl + p[2] * cl) * ca
      if (z < 0.02) continue
      const x = cx + (p[0] * cl - p[2] * sl) * R
      const y = cy - (p[1] * ca - (p[0] * sl + p[2] * cl) * sa) * R
      if (y > h + 4 || x > w + 4) continue
      const s = each * (0.35 + 0.65 * z)
      const light = clamp(dot(p, sun) * 3 + 0.35)
      const shade = shades[Math.round(light * 5)]
      shade.moveTo(x + s, y)
      shade.arc(x, y, s, 0, 2 * Math.PI)
    }
    shades.forEach((path, i) => {
      pen.fillStyle = rgba([mix(70, 214, i / 5), mix(98, 236, i / 5), mix(118, 246, i / 5)].map(Math.round), 0.6 + 0.08 * i)
      pen.fill(path)
    })

    // Cities, with their lights on after dark.
    seen = []
    for (const c of canTell) {
      const [x, y, z] = put(c.at)
      if (z < 0.08) continue
      seen.push([x, y, c])
      const night = clamp(0.5 - dot(c.at, sun) * 3)
      const big = R * 0.0085 * (0.5 + 0.5 * z)
      if (night > 0.05) {
        const glow = pen.createRadialGradient(x, y, 0, x, y, big * 5)
        glow.addColorStop(0, rgba(EMBER, 0.55 * night))
        glow.addColorStop(1, rgba(EMBER, 0))
        pen.fillStyle = glow
        pen.fillRect(x - big * 5, y - big * 5, big * 10, big * 10)
      }
      pen.fillStyle = night > 0.5 ? '#ffd9c4' : '#0c1318'
      pen.beginPath()
      pen.arc(x, y, big, 0, 2 * Math.PI)
      pen.fill()
      if (night <= 0.5) {
        pen.strokeStyle = rgba(EMBER, 1)
        pen.lineWidth = 1.6
        pen.stroke()
      }
    }
    if (over && over !== them && over !== you) {
      const [x, y] = put(over.at)
      pen.strokeStyle = '#fff'
      pen.lineWidth = 2
      pen.beginPath()
      pen.arc(x, y, R * 0.025, 0, 2 * Math.PI)
      pen.stroke()
      tag(pen, over.name, x, y - R * 0.05, 1)
    }

    // The call goes over the top, and comes back answered.
    const far = Math.acos(clamp(dot(you.at, them.at), -0.9999, 0.9999))
    const lift = 0.1 + 0.32 * (far / Math.PI)
    const along = (u) => {
      const [i, j] = [Math.sin((1 - u) * far) / Math.sin(far), Math.sin(u * far) / Math.sin(far)]
      const p = [0, 1, 2].map((k) => you.at[k] * i + them.at[k] * j)
      const up = 1 + lift * Math.sin(Math.PI * u)
      const [x, y, z] = put(p, up)
      return [x, y, z > 0 || Math.hypot(x - cx, y - cy) > R]
    }
    const reach = ease(clamp((since - 0.5) / 1.3))
    const up = ease(clamp((since - 2.3) / 0.5))
    const [mouthA, mouthB] = [up * speech(t, 0), up * speech(t, 1)]
    const path = (from, to) => {
      pen.beginPath()
      let down = false
      for (let i = 0; i <= 60; i++) {
        const [x, y, shown] = along(mix(from, to, i / 60))
        if (shown) pen[down ? 'lineTo' : 'moveTo'](x, y)
        down = shown
      }
    }
    if (reach > 0) {
      const [a, b] = [along(0), along(1)]
      const hue = pen.createLinearGradient(a[0], a[1], b[0] + 0.1, b[1])
      hue.addColorStop(0, rgba(ICE, 1))
      hue.addColorStop(1, rgba(EMBER, 1))
      pen.strokeStyle = hue
      pen.lineCap = 'round'
      path(0, reach)
      pen.globalAlpha = 0.25
      pen.lineWidth = 9
      pen.stroke()
      pen.globalAlpha = 1
      pen.lineWidth = 2.4
      pen.stroke()
      // What each says, on its way to the other.
      for (let k = 0; k < 10 && up; k++) {
        const u = (((t * 0.32 + k / 5) % 1) + 1) % 1
        const back = k > 4
        const loud = speech(t - u * 1.4, back ? 1 : 0) * up
        const [x, y, shown] = along(back ? 1 - u : u)
        if (!shown || loud < 0.06) continue
        pen.fillStyle = back ? rgba(EMBER, 1) : rgba(ICE, 1)
        pen.beginPath()
        pen.arc(x, y, 2.5 + loud * 5, 0, 2 * Math.PI)
        pen.fill()
      }
    }
    for (const [c, hueOf, on] of [[you, ICE, 1], [them, EMBER, clamp((since - 1.6) * 4)]]) {
      const [x, y, z] = put(c.at)
      if (z < 0 || !on) continue
      for (let k = 0; k < 3; k++) {
        const u = still ? (k + 1) / 4 : (t * 0.6 + k / 3) % 1
        pen.strokeStyle = rgba(hueOf, (1 - u) * on)
        pen.lineWidth = 2
        pen.beginPath()
        pen.arc(x, y, R * (0.012 + 0.06 * u), 0, 2 * Math.PI)
        pen.stroke()
      }
    }

    // Two people, far apart. Then not.
    const meet = ease(clamp((since - 3) / 1.1))
    const tw = clamp(R * 0.43, 104, 240)
    const th = tw * 0.68
    const [ax, ay] = put(you.at, 1.02)
    const [bx, by2] = put(them.at, 1.02)
    const midX = clamp((ax + bx) / 2, tw * 1.1 + 12, w - tw * 1.1 - 12)
    const midY = clamp(Math.min(along(0.5)[1], ay, by2) - th * 0.35, th * 0.62 + (wide ? 90 : 10), h - th)
    const left = ax <= bx ? 1 : -1
    const fit = (x, y) => [clamp(x, tw / 2 + 10, w - tw / 2 - 10), clamp(y - th * 0.85, th / 2 + 10, h - th / 2 - 10)]
    const tiles = [
      [you, 'You', ICE, mouthA, fit(ax, ay), [midX - left * tw * 0.52, midY], ease(clamp(since / 0.4))],
      [them, them.name, EMBER, mouthB, fit(bx, by2), [midX + left * tw * 0.52, midY], up],
    ]
    for (const [, label, hueOf, loud, from, to, on] of tiles) {
      if (on < 0.01) continue
      const x = mix(from[0], to[0], meet)
      const y = mix(from[1], to[1], meet) - Math.sin(Math.PI * meet) * th * 0.25
      const s = mix(0.72, 1, meet) * mix(0.6, 1, on)
      pen.save()
      pen.globalAlpha = on
      pen.translate(x, y)
      pen.scale(s, s)
      pen.beginPath()
      pen.roundRect(-tw / 2, -th / 2, tw, th, tw * 0.07)
      pen.fillStyle = '#0c1318'
      pen.shadowColor = rgba(hueOf, 0.25 + 0.6 * loud)
      pen.shadowBlur = 18 + 34 * loud
      pen.fill()
      pen.shadowBlur = 0
      pen.fillStyle = rgba(hueOf, 0.16)
      pen.fill()
      pen.strokeStyle = rgba(hueOf, 0.55 + 0.45 * loud)
      pen.lineWidth = 2 + 2.5 * loud
      pen.stroke()
      pen.clip()
      // Whoever it is: circles inside circles, all touching at one point.
      const big = th * 0.32
      for (let i = 0; i < 7; i++) {
        const q = big * 0.77 ** i * (1 + 0.14 * loud)
        pen.beginPath()
        pen.arc(0, -th * 0.08 + big - q, q, 0, 2 * Math.PI)
        pen.strokeStyle = i % 3 ? 'rgba(244,248,250,0.5)' : rgba(hueOf, 1)
        pen.lineWidth = 1.8
        pen.stroke()
      }
      pen.font = `600 ${Math.max(12, tw * 0.082)}px 'Instrument Sans', system-ui, sans-serif`
      pen.textAlign = 'left'
      pen.textBaseline = 'alphabetic'
      pen.fillStyle = '#f4f8fa'
      pen.fillText(label, -tw / 2 + tw * 0.065, th / 2 - tw * 0.06)
      pen.restore()
    }
  })

  function tag(pen, words, x, y, a) {
    pen.font = "600 15px 'Instrument Sans', system-ui, sans-serif"
    const wide = pen.measureText(words).width + 22
    pen.globalAlpha = a
    pen.fillStyle = '#f4f8fa'
    pen.beginPath()
    pen.roundRect(x - wide / 2, y - 28, wide, 28, 14)
    pen.fill()
    pen.fillStyle = '#0c1318'
    pen.textAlign = 'center'
    pen.textBaseline = 'middle'
    pen.fillText(words, x, y - 13.5)
    pen.globalAlpha = 1
  }

  // Spin it, or press a city.
  const nearest = (e, within) => {
    let best = null
    for (const [x, y, c] of seen) {
      const d = Math.hypot(x - e.offsetX, y - e.offsetY)
      if (c !== you && d < within) [best, within] = [c, d]
    }
    return best
  }
  const onWorld = (e) => shape && Math.hypot(e.offsetX - shape.cx, e.offsetY - shape.cy) < shape.R
  canvas.addEventListener('pointerdown', (e) => {
    if (!onWorld(e)) return
    grab = { x: e.offsetX, y: e.offsetY, moved: 0, at: e.timeStamp }
    spin = 0
    canvas.setPointerCapture(e.pointerId)
  })
  canvas.addEventListener('pointermove', (e) => {
    if (grab) {
      const [dx, dy] = [e.offsetX - grab.x, e.offsetY - grab.y]
      const turn = 57 / shape.R
      face.lon -= dx * turn
      face.lat = clamp(face.lat + dy * turn, -60, 60)
      spin = (dx * turn * 1000) / Math.max(8, e.timeStamp - grab.at)
      grab = { x: e.offsetX, y: e.offsetY, moved: grab.moved + Math.hypot(dx, dy), at: e.timeStamp }
      over = null
      if (calm.matches) redraw()
      return
    }
    const was = over
    over = e.pointerType === 'mouse' ? nearest(e, 26) : null
    canvas.style.cursor = over ? 'pointer' : onWorld(e) ? 'grab' : ''
    if (was !== over && calm.matches) redraw()
  })
  canvas.addEventListener('pointerup', (e) => {
    if (!grab) return
    const pressed = grab.moved < 8 && nearest(e, 40)
    // Held still before letting go: it stays where it was put.
    if (calm.matches || e.timeStamp - grab.at > 90) spin = 0
    grab = null
    goal = { ...face }
    over = null
    if (pressed) call(pressed, true)
  })
  canvas.addEventListener('pointercancel', () => (grab = null))
  canvas.addEventListener('pointerleave', () => (over = null))
  $('someone').addEventListener('click', () => anyone(true))
  anyone(false)
}
