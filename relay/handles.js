// What a handle may be. The app checks the same things first, in `handle.rs`.

const SHAPE = /^[a-z][a-z0-9_]{2,19}$/

/** Names that would pass for us, or for someone who can tell you what to do. */
const RESERVED = [
  'spacetime', 'spacetimeapp', 'spacetimehelp', 'spacetimesupport', 'admin', 'administrator', 'root', 'system',
  'support', 'help', 'helpdesk', 'security', 'official', 'verified', 'moderator', 'mod', 'staff', 'team', 'billing',
  'payments', 'abuse', 'legal', 'privacy', 'press', 'info', 'contact', 'noreply', 'postmaster', 'webmaster',
  'everyone', 'here', 'all', 'me', 'you', 'null', 'undefined', 'nobody', 'anonymous', 'unknown', 'deleted',
]

/** What someone typed, as a handle, or null if it can't be one. */
export function parse(typed) {
  if (typeof typed !== 'string' || typed.length > 64) return null
  const name = typed.trim().replace(/^@/, '').toLowerCase()
  return SHAPE.test(name) ? name : null
}

/** Alike for names that look alike, so that only one of them can be had. */
export const looks = (name) =>
  name.replaceAll('_', '').replaceAll('0', 'o').replace(/[1i]/g, 'l').replaceAll('5', 's').replaceAll('rn', 'm').replaceAll('vv', 'w')

const reserved = new Set(RESERVED.map(looks))
export const isReserved = (name) => reserved.has(looks(name))
