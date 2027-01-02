// Who has which handle, and friend requests on their way to them.
//
// It never says whether a handle exists, other than to whoever tries to claim it.
// It isn't told who anyone is: a record holds keys made for the handle alone. A
// request is sealed as it comes in, so that what's kept can only be read by the
// devices it's for.

import {
  createCipheriv, createHash, createPublicKey, diffieHellman, generateKeyPairSync, randomBytes, verify,
} from 'node:crypto'
import { isReserved, looks, parse } from './handles.js'

const DAY = 24 * 60 * 60 * 1000
/** How long a request or its answer waits, and a handle that was given up. */
export const KEPT = 30 * DAY
/** Clocks differ, in milliseconds. */
const RECENT = 5 * 60 * 1000
/** Claiming is the one way to learn that a handle is taken, so it's slow. */
const CLAIMS = 5
const ASKS = 20
/** Of everything, which is only roughly counted. A household may have many devices. */
const CALLS = 5000
const WAITING = 30
const LONGEST = 96 * 1024
const KEY = /^[A-Za-z0-9_-]{43}$/
const SEALED = /^[A-Za-z0-9_-]+$/

const text = (v, shape, most) => typeof v === 'string' && v.length <= most && shape.test(v)
const key = (v) => text(v, KEY, 43)
const hash = (...parts) => createHash('sha256').update(parts.join('\n')).digest('base64url')
const open = (crv, x) => createPublicKey({ key: { kty: 'OKP', crv, x }, format: 'jwk' })

/** Whether `by` signed this, just now. Every part is free of line breaks. */
const signed = (body, by, ...parts) => Date.now() - body.at < RECENT && signedOnce(body, by, ...parts)

/** The same, however long ago. */
function signedOnce(body, by, ...parts) {
  if (!Number.isSafeInteger(body.at) || body.at - Date.now() > RECENT) return false
  if (!key(by) || !text(body.signature, SEALED, 86)) return false
  const said = ['spacetime directory v1', body.do, body.at, ...parts].join('\n')
  try {
    return verify(null, Buffer.from(said), open('Ed25519', by), Buffer.from(body.signature, 'base64url'))
  } catch {
    return false
  }
}

/** Only whoever has the other half of `to` can open it. See `open` in `handle.rs`. */
export function seal(to, plain) {
  const once = generateKeyPairSync('x25519')
  const mine = Buffer.from(once.publicKey.export({ format: 'jwk' }).x, 'base64url')
  const shared = diffieHellman({ privateKey: once.privateKey, publicKey: open('X25519', to) })
  const secret = createHash('sha256').update('spacetime sealed v1\n').update(shared).update(mine).update(to, 'base64url').digest()
  const cipher = createCipheriv('chacha20-poly1305', secret, Buffer.alloc(12), { authTagLength: 16 })
  const body = Buffer.concat([cipher.update(plain), cipher.final(), cipher.getAuthTag()])
  return Buffer.concat([mine, body]).toString('base64url')
}

const nobody = () => generateKeyPairSync('x25519').publicKey.export({ format: 'jwk' }).x
const box = (inbox) => hash('inbox', inbox)
const replyBox = (id) => hash('reply', id)

class Refused extends Error {
  constructor(status, why) {
    super(why)
    this.status = status
  }
}
const insist = (yes, status, why) => {
  if (!yes) throw new Refused(status, why)
}

const actions = {
  async claim(store, body, from) {
    const { owner, keeper, inbox } = body
    const name = parse(body.name)
    insist(name && key(owner) && key(inbox), 400, 'unreadable')
    insist(signed(body, keeper, name, owner, keeper, inbox), 403, 'unsigned')
    insist(await store.hit(`claim ${from}`, CLAIMS, DAY), 429, 'later')
    // Taken, reserved, or given up not long ago: all the same.
    const mine = !isReserved(name) && (await store.claim(looks(name), { name, owner, keeper, inbox }))
    insist(mine, 409, 'unavailable')
    return {}
  },

  /** With new keys, such as once a device that had them was removed. */
  async renew(store, body) {
    const { keeper, next, inbox } = body
    const name = parse(body.name)
    insist(name && key(next) && key(inbox), 400, 'unreadable')
    insist(signed(body, keeper, name, next, inbox), 403, 'unsigned')
    const done = await store.change(looks(name), (r) => {
      if (r?.name !== name) return null
      // Said twice, as the first answer may have been lost.
      if (r.keeper === next && r.inbox === inbox) return r
      return r.keeper === keeper ? { ...r, keeper: next, inbox } : null
    })
    insist(done, 403, 'not yours')
    return {}
  },

  /**
   * With the recovery words, which beat whatever a thief did. The app forgets the
   * words, so it may have signed this a while before it could say it: only an
   * older one than the last is refused.
   */
  async recover(store, body) {
    const { master, keeper, inbox } = body
    insist(key(keeper) && key(inbox), 400, 'unreadable')
    insist(signedOnce(body, master, keeper, inbox), 403, 'unsigned')
    const found = await store.ofOwner(hash('owner', master))
    if (!found) return { name: null }
    const kept = await store.change(looks(found.name), (r) =>
      r?.owner === found.owner && body.at >= (r.recovered ?? 0) ? { ...r, keeper, inbox, recovered: body.at } : null)
    return { name: kept ? found.name : null }
  },

  async release(store, body) {
    const name = parse(body.name)
    insist(name, 400, 'unreadable')
    insist(signed(body, body.keeper, name), 403, 'unsigned')
    // Nobody else can have it for a while, and be taken for who did.
    const gone = (r) => (r?.name === name && r.keeper === body.keeper ? { name, expires: Date.now() + KEPT } : null)
    insist(await store.change(looks(name), gone), 403, 'not yours')
    return {}
  },

  /** Answers alike, having done as much, whether or not there's such a handle. */
  async ask(store, body, from) {
    const name = parse(body.name)
    insist(name && text(body.card, SEALED, LONGEST), 400, 'unreadable')
    insist(await store.hit(`ask ${from}`, ASKS, DAY), 429, 'later')
    const record = await store.find(looks(name))
    const found = record?.name === name && record.inbox
    const other = nobody()
    const inbox = found || other
    const sealed = seal(inbox, body.card)
    const full = (await store.count(box(inbox))) >= WAITING
    await store.put(box(full ? other : inbox), randomBytes(16).toString('hex'), sealed, Date.now() + KEPT)
    return {}
  },

  /** Requests to a handle. `done` are those that were kept, and can go. */
  async collect(store, body) {
    const { keeper, done = [] } = body
    const name = parse(body.name)
    insist(name && Array.isArray(done) && done.length <= WAITING, 400, 'unreadable')
    insist(done.every((id) => text(id, /^[0-9a-f]{32}$/, 32)), 400, 'unreadable')
    insist(signed(body, keeper, name, done.join(',')), 403, 'unsigned')
    const record = await store.find(looks(name))
    insist(record?.name === name && record.keeper === keeper, 403, 'not yours')
    if (done.length) await store.drop(box(record.inbox), done)
    return { asks: await store.list(box(record.inbox)) }
  },

  /** A yes, sealed by whoever says it. `to` is a secret of whoever asked. */
  async reply(store, body) {
    insist(key(body.to) && text(body.card, SEALED, LONGEST), 400, 'unreadable')
    await store.put(replyBox(body.to), 'yes', body.card, Date.now() + KEPT)
    return {}
  },

  async replies(store, body) {
    const { to, done = [] } = body
    const fine = (ids) => Array.isArray(ids) && ids.length <= WAITING && ids.every(key)
    insist(fine(to) && fine(done), 400, 'unreadable')
    await Promise.all(done.map((id) => store.drop(replyBox(id), ['yes'])))
    const found = await Promise.all(to.map(async (id) => [id, (await store.list(replyBox(id)))[0]?.sealed]))
    return { replies: Object.fromEntries(found.filter(([, sealed]) => sealed)) }
  },
}

/** Who is asking, as far as limits go. The last is the one Google adds itself. */
export function network(req) {
  const last = String(req.headers?.['x-forwarded-for'] ?? '').split(',').at(-1).trim() || req.ip || 'unknown'
  if (!last.includes(':') || last.includes('.')) return last.split(':').at(-1)
  // One household has as many of these as it likes, all alike up to here.
  const [head, tail = ''] = last.split('::')
  const parts = head.split(':').filter(Boolean)
  const after = tail.split(':').filter(Boolean)
  const whole = last.includes('::') ? [...parts, ...Array(Math.max(0, 8 - parts.length - after.length)).fill('0'), ...after] : parts
  return whole.slice(0, 4).map((p) => p.padStart(4, '0').toLowerCase()).join(':')
}

/** Counts in memory, so that most calls needn't write anything down. */
function counter(most) {
  let [day, seen] = [0, new Map()]
  return (from) => {
    const today = Math.floor(Date.now() / DAY)
    if (today !== day || seen.size > 100_000) [day, seen] = [today, new Map()]
    seen.set(from, (seen.get(from) ?? 0) + 1)
    return seen.get(from) <= most
  }
}

export const directory = (store, within = counter(CALLS)) => async (req, res) => {
  if (req.method !== 'POST') return void res.status(405).end()
  const body = req.body ?? {}
  const act = Object.hasOwn(actions, body.do) ? actions[body.do] : null
  if (!act) return void res.status(400).json({ why: 'unreadable' })
  try {
    const from = network(req)
    insist(within(from), 429, 'later')
    res.status(200).json(await act(store, body, from))
  } catch (e) {
    if (e instanceof Refused) return void res.status(e.status).json({ why: e.message })
    // Only the kind of problem, as the rest may name someone.
    console.warn('directory', body.do, e?.code ?? 'unknown')
    res.status(503).json({ why: 'later' })
  }
}

export { hash }
