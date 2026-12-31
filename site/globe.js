// At the foot of every page: the Earth as it is right now, and somebody to call.
// Coastlines are from Natural Earth, which is in the public domain.
'use strict'

{
  // One bit for every 0.9 degrees: land, or sea.
  const [MW, MH] = [400, 200]
  const map = atob('AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAIAAAAAA8f8fAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD///8HgPH///8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA+P////z///////8DAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOD//////////////wAAAABABgAA8AAAAAAAgD8AAAAAAAAAAAAAAAAAAAAAAAAAAAAA4P///8H///////8PAAAA8P8/AAAAAAAAAACAfwAAAAAAAAAAAAAAAAAAAAAAAAAAEPgY//8P/v///////wcAAADw/wAAAAAAAAAAAAD8HwAAAAAAAAAAAAAAAAAAAAAAAAA4gDnA/4f/////////BwAAAICfBwAAAAAAAAAAAIAfAAAAAAAAAAAAAAAAAAAAAAAAfAAA4OD/Af7///////8HAAAAAAcAAAAAAAAIAAAAAH4AAAAAAAAAAAAAAAAAAAAAAADPx8DPD38A+P///////wMAAAAAAAAAAAAA+A8AAAD3/38AAAA+AAAAAAAAAAAAAAAAAMD/A+f+fwAAgP//////AwAAAAAAAAAAAMA/AAAA/v//fwAAAP55AAAAAAAAAAAAAADADwwAwOQ3AAAA/v////8DAAAAAAAAAAAA4AMAAAD///8PAAAAAAAAAAAAAAAAAAAAAMD/AA7v5/wDAAD8/////wEAAAAAAAAAAADwAAAA/P////8PPgBwAAAAAAAAAAAAAAAA4P9/h9/x/w8AAPj///9/AAAAAAAAAAAAADwA4An+//////9/APgHAAAAAAEAAAAAAADg9/8P3vD/PwAA/P///38AAAAAAAAAAAAAPgD4/f/////////I/P8AAAAAAwDAfwAAAADg/x/g4///BwDw/////wAAAAAAAPgDAABwAPz9//////////////8BAIAAAPj//wfgL8H///wH/v4fAPj///8/AAAAAADg/w8AAAAY+P3//////////////wPgDwEA//////////9/vD8++B8AgP///w8AAAAAAPj//wMAAPjz/f//////////////////DwD/////////oz/8Pz/YfwDg//9/AAAAAAAA/v//Hw7////7//////////////////8/APz/////////////P4j/A/D//wcAAAAAAID///8/5v////3///////////////////+H//////////////8HwP8H4P//AcDsAAAAwP//f////////////////////////////cP//////////////wf8HwPg/w8AwP8BAADg//F/8P/////////////////////////AAP////////////9/H/7/AMD/BwCA/wAAAPj//P/+////////////////////////fwAE8P///////////w93AP8AgP8HAAAeAAAA/j////////////////////////////9/AAD+////////////AxgA/AAA/wEAAAAAAID/D/////////////////////////////8AAP////////////8BgP4AAAD+AQAAAAAAwP8P/////////////////////////9//BwAA/////////////wAA/AcAAPwBAAAAAADA/w////////////////////////8/5P8AAID+/wf///////9/AAD8BwEAwAAAAAAAAMD/H57//////////////////////w/4AwAAAPA/AOD///////8AAP6PAwAAAAAAAAAAwPcP/P////////////////////8QDx4AAAAAAD4AAP///////wEA/P8HAAAAAAAAAByA4Qf4////////////////////HwAAHwAAAAAAdwAA8P//////DwD4/w8AAAAAAAAAPgDsB/v///////////////////8HAMA/AAAAAMABAADg//////9/APj/DwAAAAAAAAA+AM6D/////////////////////wMA4B8AAAAAeAAAAMD///////8D/v8/AAAAAAAAADwA9oD/////////////////////AADgDwAAAAAEAAAAgP///////x////8BAAAAAADA+wAu/P////////////////////8AAOAPAAAAAAAAAAAw////////H////wMAAAAAAODzgP///////////////////////18A4AMAAAAAAAAAACD+//////8f/v//AwAAAAAAwPnj////////////////////////fwDgAQAAAAAAAAAAAPz//////z////8DAAAAAADg+PP///////////////////////9/AMAAAAAAAAAAAAAA/P//////////fwMAAAAAAAD4/////////////////////////98AAAAAAAAAAAAAAAD8/////////38fAwAAAAAAAAT+////////////////////////zwAAAAAAAAAAAAAAAPD//////////4QfAAAAAAAAwP/////////////////////////PAQAAAAAAAAAAAAAA4P//////////wB8AAAAAAAD4/////////////////////////08AAAAAAAAAAAAAAADA//////////8APAAAAAAAAOD/////////////////////////RwAAAAAAAAAAAAAAAMD//////////xMAAAAAAAAAwP///////H/4//////////////9DAAAAAAAAAAAAAAAAwP//////////HwAAAAAAAACA//////P8H/j//////////////wEAAAAAAAAAAAAAAADA/////////78DAAAAAAAAAMD/P/7/YfwP/v//////////////YAAAAAAAAAAAAAAAAMD/////////hwAAAAAAAACAwP95/v8A8B/+/////////////3/gAwAAAAAAAAAAAAAAwP////////8DAAAAAAAAAMD/D/D4fwDgH/z/////////////H/ABAAAAAAAAAAAAAADA/////////wMAAAAAAAAAwP8H5ON/8MA/+P////////////8BGAAAAAAAAAAAAAAAAMD/////////AAAAAAAAAADA/wOE5////3/w/////////////wAQAAAAAAAAAAAAAAAAwP///////z8AAAAAAAAAAMD/AQbO5///f/j//////////79/ADgAAAAAAAAAAAAAAADA////////HwAAAAAAAAAAwP8ABoTj//9/+P//////////jzgAOAAAAAAAAAAAAAAAAID///////8fAAAAAAAAAADA/wAAguf//z/w//////////8HeAAYAAAAAAAAAAAAAAAAAP///////w8AAAAAAAAAAMB/AMABw///f/D////////////wABwAAAAAAAAAAAAAAAAA////////DwAAAAAAAAAAAB7+DwCC////////////////f/CAHwAAAAAAAAAAAAAAAAD+//////8PAAAAAAAAAAAAxv8PAAAg//////////////8/8PAPAAAAAAAAAAAAAAAAAPz//////wcAAAAAAAAAAAD+/w8AADD//////////////x9g/AcAAAAAAAAAAAAAAAAA8P//////AQAAAAAAAAAAAP//DwAAgP//////////////PwD+AAAAAAAAAAAAAAAAAADA//////8AAAAAAAAAAADA//9/AACA//////////////9/AA8AAAAAAAAAAAAAAAAAAMD/////fwAAAAAAAAAAAOD////BB4D//////////////38AAgAAAAAAAAAAAAAAAAAAgP3///8/AAAAAAAAAAAA4P///8f//v///////////////wACAAAAAAAAAAAAAAAAAACA+f///z8AAAAAAAAAAADg//////////////////////9/AAAAAAAAAAAAAAAAAAAAAAD7/38cOAAAAAAAAAAAAOD/////////P/////////////8AAAAAAAAAAAAAAAAAAAAAAPb/PwBwAAAAAAAAAAAA+P////////8//v///////////wAAAAAAAAAAAAAAAAAAAAAA5v8PAHAAAAAAAAAAAAD+//////+//3/8//////////8/AAAAAAAAAAAAAAAAAAAAAADM/w8AYAIAAAAAAAAAAP7//////z///7D//////////z8AAAAAAAAAAAAAAAAAAAAAAJj/DwBgAAAAAAAAAAAA////////P/7/Qf//////////HwAAAAAAAAAAAAAAAAAAAAAAGP8PAAACAAAAAAAAAID///////9//v9jAPz////////PAAAAAAAAAAAAAAAAAAAAAAAg/g8AAAAAAAAAAAAAwP/////////8//8A+P///////0cAAAAAAAAAAAAAAAAAAAAAAAD8DwBwAAAAAAAAAADA//////////j//wPg////////QwAAAAAAAAAAAAAAAAAAAAAAAPgPAOwDAAAAAAAAAOD/////////+f//B+D//9///38AAAAAAAAAAAAAAAAAAAAAAAAA+A/wAA8AAAAAAAAA4P/////////x//8DwP//wf//DAAAAAAAAAAAAAAAAAAAAAAAAAD4H3gAHAAAAAAAAADA//////////H//wEA/v+B/38EAAAAAAAAAAAAAAAACAAAAAAAAPgfeACABwAAAAAAAMD/////////4///AAD+fwD/PwYAAAAAAAAAAAAAAAAAAAAAAAAA4H9/AMBPAAAAAAAAwP/////////D/38AAP4/AP8/BgAAAAAAAAAAAAAAAAAAAAAAAACA/z8ABAAAAAAAAADA/////////4f/PwAA/h8A/n8AwAAAAAAAAAAAAAAAAAAAAAAAAAD+PwAAAAAAAAAAAMD/////////j/8PAAD+DwD+/wDAAAAAAAAAAAAAAAAAAAAAAAAAALD/BwAAAAAAAAAA4P////////+P/wMAAPwDAPb/AeAAAAAAAAAAAAAAAAAAAAAAAAAAAP4PAAAAAAAAAADg/////////x//AQAA/AEA4P8BYAAAAAAAAAAAAAAAAAAAAAAAAAAA/A8AAAAAAAAAAOD/////////fz8AAAD4AQDg/wPAAQAAAAAAAAAAAAAAAAAAAAAAAADgDwAAAAAAAAAA4P//////////BwAAAPgBAOD/A0ACAAAAAAAAAAAAAAAAAAAAAAAAAIAHAAEAAAAAAADA//////////8AAAAA+AEAYPwDAAwAAAAAAAAAAAAAAAAAAAAAAAAAAAfADwAAAAAAAMD//////////+ABAADwAQBA/AEADQAAAAAAAAAAAAAAAAAAAAAAAAAADvB/DwAAAAAAAP///////////wEAAPABAGD4ABADAAAAAAAAAAAAAAAAAAAAAAAAAACc8f8PAAAAAAAA/v//////////AQAA4AIAYGAACAEAAAAAAAAAAAAAAAAAAAAAAAAAAPj//x8AAAAAAAD+//////////8AAABgBgDgAAAAHAAAAAAAAAAAAAAAAAAAAAAAAAAAYP7/fwAAAAAAAPz//////////wAAAAAGAMAAAAAfAAAAAAAAAAAAAAAAAAAAAAAAAAAA/P//AAAAAAAA+P////////9/AAAAAAYAgAEAABwAAAAAAAAAAAAAAAAAAAAAAAAAAAD8//8PAAAAAADw/+P//////38AAAAAAACAAwAGDAAAAAAAAAAAAAAAAAAAAAAAAAAAAPz//z8AAAAAAMB/wP//////PwAAAAAAAJwHgA8AAAAAAAAAAAAAAAAAAAAAAAAAAAAA/P//fwAAAAAAAACA/P////8fAAAAAAAAOAeADwAAAAAAAAAAAAAAAAAAAAAAAAAAAAD8////AAAAAAAAAAD4/////w8AAAAAAABwB+AHAAAAAAAAAAAAAAAAAAAAAAAAAAAAAP7///8AAAAAAAAAAPj/////BwAAAAAAAOAO8AcAAAAAAAAAAAAAAAAAAAAAAAAAAAAA/////wEAAAAAAAAA/P////8DAAAAAAAAwA/+D0AAAAAAAAAAAAAAAAAAAAAAAAAAAID/////AAAAAAAAAAD8/////wEAAAAAAADAB/7nRwAAAAAAAAAAAAAAAAAAAAAAAAAAgP////8DAAAAAAAAAPz/////AAAAAAAAAIAH/icACAAAAAAAAAAAAAAAAAAAAAAAAADA/////z8AAAAAAAAA/P///38AAAAAAAAAAA/84wEeAAAAAAAAAAAAAAAAAAAAAAAAAMD/////fwAAAAAAAAD8////PwAAAAAAAAAAH/zzADgHAAAAAAAAAAAAAAAAAAAAAAAAgP//////DwAAAAAAAPj///8fAAAAAAAAAAA++POA+T8AAQAAAAAAAAAAAAAAAAAAAADA//////8/AAAAAAAA8P///w8AAAAAAAAAADyAoQHw/wECAAAAAAAAAAAAAAAAAAAAAMD//////38AAAAAAADg////DwAAAAAAAAAAOACgAQD/AwMAAAAAAAAAAAAAAAAAAAAAwP///////wEAAAAAAOD///8HAAAAAAAAAAAwAAAAAP7vEQAAAAAAAAAAAAAAAAAAAADA////////AQAAAAAAwP///w8AAAAAAAAAAOAZAAAA/A8AAAAAAAAAAAAAAAAAAAAAAID///////8DAAAAAADA////DwAAAAAAAAAAgH8AAAD+DwAAAAAAAAAAAAAAAAAAAAAAAP///////wEAAAAAAID///8PAAAAAAAAAAAA8MwYAPIcAAAAAAAAAAAAAAAAAAAAAAAA/v//////AQAAAAAAwP///w8AAAAAAAAAAAAAIAwAQDgABAAAAAAAAAAAAAAAAAAAAAD+//////8AAAAAAACA////HwAAAAAAAAAAAAAAAAAAYAAAAAAAAAAAAAAAAAAAAAAAAPz/////fwAAAAAAAID///8fAAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAAAAAAAA/P////8/AAAAAAAAgP///x8AAAAAAAAAAAAAAAD4QAAAAAAAAAAAAAAAAAAAAAAAAAD4/////z8AAAAAAADA////H8AAAAAAAAAAAAAAAP7gAAAAAAAAAAAAAAAAAAAAAAAAAPj/////HwAAAAAAAMD///8f4AAAAAAAAAAAAAAAf+AAAAAAAAAAAAAAAAAAAAAAAAAA8P////8fAAAAAAAA4P///x/gAAAAAAAAAAAAAPh/4AEAAAAAAAAAAAAAAAAAAAAAAADg/////x8AAAAAAADg////H/gAAAAAAAAAAAAA/P/gAwAAAAAAAAAAAAAAAAAAAAAAAID/////HwAAAAAAAOD///8P/gAAAAAAAAAAAAD+/+MDAAAAgAAAAAAAAAAAAAAAAAAAAP////8fAAAAAAAA4P///wN+AAAAAAAAAAAAAP///wcAAABgAAAAAAAAAAAAAAAAAAAA/v///w8AAAAAAADg////AX4AAAAAAAAAAACA////BwAAAAAAAAAAAAAAAAAAAAAAAAD8////DwAAAAAAAMD///8AfgAAAAAAAAAAAID///8PAAAAAAAAAAAAAAAAAAAAAAAAAPz///8PAAAAAAAAwP//fwA+AAAAAAAAAAAA8P///x8AAAAAAAAAAAAAAAAAAAAAAAAA/P///wcAAAAAAACA//9/AD4AAAAAAAAAAAD+////PwCAAQAAAAAAAAAAAAAAAAAAAAD8////BwAAAAAAAAD///8APwAAAAAAAAAAgP////9/AAADAAAAAAAAAAAAAAAAAAAAAPz///8DAAAAAAAAAP///wAfAAAAAAAAAADA//////8AAAAAAAAAAAAAAAAAAAAAAAAA/P//PwAAAAAAAAAA////AB8AAAAAAAAAAMD//////wAAAAAAAAAAAAAAAAAAAAAAAAD8//8PAAAAAAAAAAD//38AHgAAAAAAAAAAwP//////AwAAAAAAAAAAAAAAAAAAAAAAAP7//wcAAAAAAAAAAP//HwAEAAAAAAAAAADA//////8DAAAAAAAAAAAAAAAAAAAAAAAA/v//AwAAAAAAAAAA/v8fAAAAAAAAAAAAAMD//////wMAAAAAAAAAAAAAAAAAAAAAAAD+//8DAAAAAAAAAAD+/x8AAAAAAAAAAAAAgP//////BwAAAAAAAAAAAAAAAAAAAAAAAP7//wMAAAAAAAAAAPz/DwAAAAAAAAAAAACA//////8HAAAAAAAAAAAAAAAAAAAAAAAA/v//AQAAAAAAAAAA/P8PAAAAAAAAAAAAAAD//////wcAAAAAAAAAAAAAAAAAAAAAAAD+//8BAAAAAAAAAAD4/wcAAAAAAAAAAAAAAP//////AwAAAAAAAAAAAAAAAAAAAAAAAP///wAAAAAAAAAAAPD/AwAAAAAAAAAAAAAA//////8DAAAAAAAAAAAAAAAAAAAAAAAA//9/AAAAAAAAAAAA8P8BAAAAAAAAAAAAAAD+//z//wMAAAAAAAAAAAAAAAAAAAAAAAD//z8AAAAAAAAAAADw/wAAAAAAAAAAAAAAAP4H4P//AQAAAAAAAAAAAAAAAAAAAAAAAP//HwAAAAAAAAAAAPA/AAAAAAAAAAAAAAAA/wPA//8BAAAAAAAAAAAAAAAAAAAAAAAA//8PAAAAAAAAAAAAYAAAAAAAAAAAAAAAAAAfAMD+/wAAAAAAAAAAAAAAAAAAAAAAAID//wEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPz/AAAAAwAAAAAAAAAAAAAAAAAAgP//AQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA+H8AAAAGAAAAAAAAAAAAAAAAAADA//8BAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADwfwAAAAwAAAAAAAAAAAAAAAAAAMD//wAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPAfAAAAPAAAAAAAAAAAAAAAAAAAwP8PAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA+AAAAAAAAAAAAAAAAAADA/wcAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABwAAAAAAAAAAAAAAAAAAMD/BwAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAaAACADQAAAAAAAAAAAAAAAAAAwP8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAB4AAIADAAAAAAAAAAAAAAAAAADA/wEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAHAAAwAEAAAAAAAAAAAAAAAAAAID/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAMAADwAAAAAAAAAAAAAAAAAAAA4P8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAHwAAAAAAAAAAAAAAAAAAADgPwAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPgAAAAAAAAAAAAAAAAAAAPAfAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAcAAAAAAAAAAAAAAAAAAAA4H8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADwfwAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPA/AAAAAAAAAAAAAAAAAAAAAAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA8B8AAAAAAAAAAAAAAAAAAAAAAAAgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADwDwAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOAP8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA4A8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADAHwAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAIB/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAHwAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAACAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAIAHAAAAAAAAAAAAAAAAAAAAfAAAAAAAAA5wAABgAAAAAAAAAAAAAAAAAAAAAAAAAAAA4AEAAAAAAAAAAAAAAAAAAAD/AQAAAAaA//+H////AwAAAAAAAAAAAAAAAAAAAAAAAADgAAAAAAAAAAAAAAAAAAAA/P//DwD8//////////8PAAAAAAAAAAAAAAAAAAAAAAAAAOABAAAAAAAAAAAAAAAAYMD///8/gP////////////8fAAAAAAAAAAAAAAAAAAAAAAAA9wcAAAAAAAAAAAAAAAD8/////x/4//////////////8BAAAAAAAAAAAAAAAAAAAAAAD/BwAAAAAAAAAAwO//////////H/7//////////////w8AAAAAAAAAAAAAAAAAAAAA4O8PAAAAAAAAcP////////////8P/////////////////z8AAAAAAAAAAAAAAIAfAADg7w8AAAAAAAD8////////////////////////////////PwAAAAAAAAAAAAAA4I//gYD/HwAAAAAAwP////////////////////////////////8fAAAAAAAAAAAw/wfA//////8PAAAAAADA/////////////////////////////////wMAAAAAAAD8/////3///////wEAAAAAAPD/////////////////////////////////AAAAAAAA4P////////////8/AAAAAACA/////////////////////////////////z8AAAAAAAD8////////////PwAAAAAAgP//////////////////////////////////PwAAAAAA//////////////8/AAAAEAD4//////////////////////////////////9/AAAAADj8/////////////wMAAAD+AP////////////////////////////////////8BAAAAcAD8////////////BwAAgP8Ahv//////////////////////////////////DwAAAAAAAPD/////////////gD/wfwCA//////////////////////////////////8HAAAAAADw////////////////AQAA/P///////////////////////////////////wcAAAAAAMD///////////////8/8P//////////////////////////////////////PwAAAAAAwP//////////////////////////////////////////////////////////BwAQHwAA////////////////////////////////////////////////////////////CP//DwDA/////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////w==')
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
  for (let lat = -84; lat < 84; lat += 0.98) {
    const each = 0.98 / Math.cos(lat * RAD)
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
    const each = R * 0.0058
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
