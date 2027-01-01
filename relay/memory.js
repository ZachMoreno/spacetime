// The directory's store, in memory. For its tests, and for trying the app with one
// of your own: `node memory.js 8493`. Given 0, it finds a port and says which.

import { createServer } from 'node:http'
import { fileURLToPath } from 'node:url'
import { directory } from './directory.js'

export class Memory {
  handles = new Map()
  waiting = new Map()
  hits = new Map()
  #live = (d) => (d && !(d.expires <= Date.now()) ? d : null)

  async find(id) {
    return this.#live(this.handles.get(id))
  }
  async ofOwner(owner) {
    return [...this.handles.values()].find((r) => r.owner === owner && this.#live(r)) ?? null
  }
  async claim(id, record) {
    const known = await this.find(id)
    if (known) return known.name === record.name && known.keeper === record.keeper
    this.handles.set(id, record)
    return true
  }
  async change(id, how) {
    const next = how(await this.find(id))
    if (next) this.handles.set(id, next)
    return next !== null
  }
  async count(box) {
    return this.waiting.get(box)?.size ?? 0
  }
  async put(box, id, sealed, expires) {
    if (!this.waiting.has(box)) this.waiting.set(box, new Map())
    this.waiting.get(box).set(id, { sealed, expires })
  }
  async list(box) {
    const all = [...(this.waiting.get(box) ?? [])]
    return all.filter(([, d]) => this.#live(d)).map(([id, { sealed }]) => ({ id, sealed }))
  }
  async drop(box, ids) {
    for (const id of ids) this.waiting.get(box)?.delete(id)
  }
  async hit(what, most) {
    const count = this.hits.get(what) ?? 0
    if (count >= most) return false
    this.hits.set(what, count + 1)
    return true
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const store = new Memory()
  store.hit = async () => true
  const answer = directory(store)
  const server = createServer((req, res) => {
    let text = ''
    req.on('data', (d) => (text += d))
    req.on('end', () => {
      try { req.body = JSON.parse(text) } catch { /* answered as unreadable */ }
      const reply = {
        status: (code) => ((res.statusCode = code), reply),
        json: (v) => res.setHeader('content-type', 'application/json').end(JSON.stringify(v)),
        end: () => res.end(),
      }
      answer(req, reply)
    })
  })
  server.listen(Number(process.argv[2]), '127.0.0.1', () => console.log(server.address().port))
}
