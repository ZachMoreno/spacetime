import assert from 'node:assert/strict'
import { test } from 'node:test'
import { messageFor, relay } from './ring.js'

const good = () => ({ to: { by: 'google', token: 'abc:123' }, ring: 'A'.repeat(236) })

async function ask(send, req) {
  const res = { code: null, status(c) { this.code = c; return this }, end() {} }
  await relay(send)(req, res)
  return res.code
}

test('a ring is passed on, and only as long as it is of use', () => {
  const message = messageFor(good())
  assert.equal(message.token, 'abc:123')
  assert.deepEqual(Object.keys(message.data), ['ring'])
  assert.deepEqual(message.android, { priority: 'high', ttl: 45_000 })
})

test('nothing else can be sent with it', () => {
  const wrong = [
    undefined, null, 'x', {}, { ...good(), to: null }, { ...good(), to: { by: 'apple', token: 'a' } },
    { ...good(), to: { by: 'google', token: 'a b' } }, { ...good(), to: { by: 'google', token: ['a'] } },
    { ...good(), ring: 'A'.repeat(235) }, { ...good(), ring: `${'A'.repeat(235)}!` }, { ...good(), ring: 5 },
  ]
  for (const body of wrong) assert.equal(messageFor(body), null)
  const extra = messageFor({ ...good(), notification: { title: 'Buy' } })
  assert.equal(extra.notification, undefined)
})

test('it does not say whether there is such a phone', async () => {
  const sent = []
  assert.equal(await ask(async (m) => sent.push(m), { method: 'POST', body: good() }), 204)
  const gone = async () => { throw Object.assign(new Error('abc:123 is gone'), { code: 'gone' }) }
  assert.equal(await ask(gone, { method: 'POST', body: good() }), 204)
  assert.equal(await ask(gone, { method: 'POST', body: {} }), 400)
  assert.equal(await ask(gone, { method: 'GET' }), 405)
  assert.equal(sent.length, 1)
})
