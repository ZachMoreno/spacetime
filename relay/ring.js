// Passes a ring on to whoever can wake the phone it's for. It can't read it, and
// keeps nothing: not the ring, the address, or who asked.

/** A sealed ring is always this long. */
const RING = /^[A-Za-z0-9_-]{236}$/
const TOKEN = /^[\x21-\x7e]{1,2048}$/
/** How long a call rings, in milliseconds. Later is no use. */
const RINGS = 45_000

/** What to send, or null for anything we didn't ask to be sent. */
export function messageFor(body) {
  const { to, ring } = body ?? {}
  if (to?.by !== 'google' || typeof to.token !== 'string' || !TOKEN.test(to.token)) return null
  if (typeof ring !== 'string' || !RING.test(ring)) return null
  return { token: to.token, data: { ring }, android: { priority: 'high', ttl: RINGS } }
}

/** Answers alike whether or not there's such a phone. */
export const relay = (send) => async (req, res) => {
  if (req.method !== 'POST') return void res.status(405).end()
  const message = messageFor(req.body)
  if (!message) return void res.status(400).end()
  try {
    await send(message)
  } catch (e) {
    // Only the kind of problem, as the rest may name the phone.
    console.warn('not passed on', e?.code ?? 'unknown')
  }
  res.status(204).end()
}
