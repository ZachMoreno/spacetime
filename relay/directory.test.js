import assert from 'node:assert/strict'
import { createDecipheriv, createPublicKey, diffieHellman, generateKeyPairSync, createHash, sign } from 'node:crypto'
import { test } from 'node:test'
import { directory, hash, network } from './directory.js'
import { isReserved, looks, parse } from './handles.js'
import { Memory } from './memory.js'

const x = (k) => k.publicKey.export({ format: 'jwk' }).x
const signer = () => generateKeyPairSync('ed25519')
const sealer = () => generateKeyPairSync('x25519')

// Also against Firestore's emulator, which needs Java:
// npx firebase-tools emulators:exec --project demo-spacetime --only firestore 'node --test directory.test.js'
let fresh = async () => new Memory()
if (process.env.FIRESTORE_EMULATOR_HOST) {
  const { initializeApp } = await import('firebase-admin/app')
  const { getFirestore } = await import('firebase-admin/firestore')
  const { Store } = await import('./store.js')
  let n = 0
  fresh = async () => new Store(getFirestore(initializeApp({ projectId: `demo-${process.pid}-${++n}` }, `app${n}`)))
}

const post = (store, from = '1.2.3.4') => async (body) => {
  const res = { status(c) { this.code = c; return this }, json(v) { this.body = v }, end() {} }
  await directory(store)({ method: 'POST', body, headers: { 'x-forwarded-for': `9.9.9.9, ${from}` } }, res)
  return res
}
const said = (k, body, ...parts) => {
  const at = Date.now()
  const text = ['spacetime directory v1', body.do, at, ...parts].join('\n')
  return { ...body, at, signature: sign(null, Buffer.from(text), k.privateKey).toString('base64url') }
}
const someone = () => ({ master: signer(), keeper: signer(), inbox: sealer() })
const claim = (who, name) => {
  const [owner, keeper, inbox] = [hash('owner', x(who.master)), x(who.keeper), x(who.inbox)]
  return said(who.keeper, { do: 'claim', name, owner, keeper, inbox }, parse(name), owner, keeper, inbox)
}
const collect = (who, name, done = []) =>
  said(who.keeper, { do: 'collect', name, keeper: x(who.keeper), done }, name, done.join(','))
function open(k, sealed) {
  const all = Buffer.from(sealed, 'base64url')
  const [once, body] = [all.subarray(0, 32), all.subarray(32)]
  const publicKey = createPublicKey({ key: { kty: 'OKP', crv: 'X25519', x: once.toString('base64url') }, format: 'jwk' })
  const shared = diffieHellman({ privateKey: k.privateKey, publicKey })
  const secret = createHash('sha256').update('spacetime sealed v1\n').update(shared).update(once).update(x(k), 'base64url').digest()
  const d = createDecipheriv('chacha20-poly1305', secret, Buffer.alloc(12), { authTagLength: 16 })
  d.setAuthTag(body.subarray(-16))
  return Buffer.concat([d.update(body.subarray(0, -16)), d.final()]).toString()
}

test('what a handle can be', () => {
  assert.equal(parse(' @Zach '), 'zach')
  for (const bad of ['', 'ab', '1abc', '_abc', 'a b c', 'zäch', 'a'.repeat(21), 'a-b', null, 5, {}]) assert.equal(parse(bad), null)
  assert.equal(looks('paul'), looks('pau1'))
  assert.equal(looks('z_ach'), looks('zach'))
  assert.notEqual(looks('zach'), looks('zack'))
  assert.ok(isReserved('spacet1me') && isReserved('adm1n') && !isReserved('zach'))
})

test('a handle is had once, and by whoever claimed it', async () => {
  const store = await fresh()
  const [a, b] = [someone(), someone()]
  const ask = post(store)
  assert.equal((await ask(claim(a, 'Paul'))).code, 200)
  assert.equal((await ask(claim(a, 'paul'))).code, 200, 'said twice')
  const answers = []
  for (const name of ['paul', 'pau1', 'admin']) answers.push(await post(store, '5.5.5.5')(claim(b, name)))
  for (const { code, body } of answers) assert.deepEqual([code, body], [409, { why: 'unavailable' }])
  const forged = { ...claim(b, 'maya'), name: 'ben' }
  assert.equal((await post(store, '6.6.6.6')(forged)).code, 403)
  const old = claim(b, 'maya')
  assert.equal((await post(store, '6.6.6.6')({ ...old, at: old.at - 600_000 })).code, 403)
})

test('asking says nothing about who exists', async () => {
  const store = await fresh()
  const a = someone()
  await post(store)(claim(a, 'zach'))
  const ask = post(store, '7.7.7.7')
  const [there, not] = [await ask({ do: 'ask', name: 'zach', card: 'Y2FyZA' }), await ask({ do: 'ask', name: 'nope', card: 'Y2FyZA' })]
  assert.deepEqual([there.code, there.body], [not.code, not.body])
  const alike = await ask({ do: 'ask', name: 'z_ach', card: 'Y2FyZA' })
  assert.equal(alike.code, 200)

  const { asks } = (await post(store)(collect(a, 'zach'))).body
  assert.equal(asks.length, 1, 'only the one that was meant for it')
  assert.equal(open(a.inbox, asks[0].sealed), 'Y2FyZA')
  assert.throws(() => open(sealer(), asks[0].sealed))
  assert.equal((await post(store)(collect(a, 'zach'))).body.asks.length, 1, 'until it says they are kept')
  assert.equal((await post(store)(collect(a, 'zach', [asks[0].id]))).body.asks.length, 0)
  assert.equal((await post(store)(collect(someone(), 'zach'))).code, 403)
})

test('a full box answers like any other', async () => {
  const store = await fresh()
  const a = someone()
  await post(store)(claim(a, 'zach'))
  for (let i = 0; i < 33; i++) {
    assert.equal((await post(store, `8.8.${i}.8`)({ do: 'ask', name: 'zach', card: 'Y2FyZA' })).code, 200)
  }
  assert.equal((await post(store)(collect(a, 'zach'))).body.asks.length, 30)
})

test('a yes reaches whoever asked', async () => {
  const store = await fresh()
  const ask = post(store)
  const to = 'A'.repeat(43)
  assert.deepEqual((await ask({ do: 'replies', to: [to] })).body, { replies: {} })
  assert.equal((await ask({ do: 'reply', to, card: 'eWVz' })).code, 200)
  assert.deepEqual((await ask({ do: 'replies', to: [to, 'B'.repeat(43)] })).body, { replies: { [to]: 'eWVz' } })
  assert.deepEqual((await ask({ do: 'replies', to: [to], done: [to] })).body, { replies: {} })
})

test('a thief is shut out, and the recovery words win', async () => {
  const store = await fresh()
  const ask = post(store)
  const [me, thief, mine] = [someone(), someone(), someone()]
  await ask(claim(me, 'zach'))
  const renew = (by, to) => {
    const [next, inbox] = [x(to.keeper), x(to.inbox)]
    return said(by.keeper, { do: 'renew', name: 'zach', keeper: x(by.keeper), next, inbox }, 'zach', next, inbox)
  }
  const again = renew(me, thief)
  assert.equal((await ask(again)).code, 200)
  assert.equal((await ask(again)).code, 200, 'its first answer may be lost')
  assert.equal((await ask(renew(me, mine))).code, 403)
  const recover = (who) => {
    const [master, keeper, inbox] = [x(who), x(mine.keeper), x(mine.inbox)]
    return said(who, { do: 'recover', master, keeper, inbox }, keeper, inbox)
  }
  assert.deepEqual((await ask(recover(signer()))).body, { name: null })
  assert.deepEqual((await ask(recover(me.master))).body, { name: 'zach' })
  assert.equal((await ask(collect(thief, 'zach'))).code, 403)
  assert.equal((await ask(collect(mine, 'zach'))).code, 200)
  const before = recover(me.master)
  await new Promise((r) => setTimeout(r, 5))
  await ask(recover(me.master))
  assert.deepEqual((await ask(before)).body, { name: null }, 'an old one is no use')
})

test('a handle that was given up stays empty for a while', async () => {
  const store = await fresh()
  const ask = post(store)
  const me = someone()
  await ask(claim(me, 'zach'))
  const release = (who) => said(who.keeper, { do: 'release', name: 'zach', keeper: x(who.keeper) }, 'zach')
  assert.equal((await ask(release(someone()))).code, 403)
  assert.equal((await ask(release(me))).code, 200)
  assert.equal((await ask(claim(someone(), 'zach'))).code, 409)
  assert.equal((await ask(collect(me, 'zach'))).code, 403)
})

test('claiming is no quick way to find out who exists', async () => {
  const store = await fresh()
  const codes = []
  for (let i = 0; i < 7; i++) codes.push((await post(store)(claim(someone(), `name_${'abcdefg'[i]}x`))).code)
  assert.deepEqual(codes, [200, 200, 200, 200, 200, 429, 429])
  assert.equal((await post(store, '2.2.2.2')(claim(someone(), 'other'))).code, 200)
})

test('nobody gets to ask forever', async () => {
  const ask = post(await fresh())
  const codes = []
  for (let i = 0; i < 21; i++) codes.push((await ask({ do: 'ask', name: `name${i}`, card: 'Y2FyZA' })).code)
  assert.deepEqual([codes[19], codes[20]], [200, 429])
})

test('whose limit it is', () => {
  const of = (v) => network({ headers: { 'x-forwarded-for': v } })
  assert.equal(of('6.6.6.6, 1.2.3.4'), '1.2.3.4')
  assert.equal(of('2001:db8:1:2:3:4:5:6'), of('2001:db8:1:2::9'))
  assert.notEqual(of('2001:db8:1:2::9'), of('2001:db8:1:3::9'))
})

test('nonsense is turned away', async () => {
  const ask = post(await fresh())
  for (const body of [undefined, 'x', {}, { do: 'constructor' }, { do: 'ask' }, { do: 'ask', name: 'zach', card: 'a b' },
    { do: 'claim', name: 'zach' }, { do: 'collect', name: 'zach', done: 5 }, { do: 'replies', to: ['x'] },
    { do: 'replies' }, { do: 'reply', to: 'x' }, { do: 'recover' }, { do: 'release' }, { do: 'renew', name: {} }]) {
    const { code } = await ask(body)
    assert.ok(code === 400 || code === 403, `${JSON.stringify(body)} ${code}`)
  }
})
