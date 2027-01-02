// Where the directory keeps things: three collections in Firestore, which only
// this can reach. What has an `expires` is deleted by Firestore within a day or so
// of it, and not to be believed from then on.

import { createHmac, randomBytes } from 'node:crypto'
import { Timestamp } from 'firebase-admin/firestore'

const ended = (d) => d?.expires && d.expires.toMillis() <= Date.now()
const live = (snap) => (snap.exists && !ended(snap.data()) ? snap.data() : null)
const dated = ({ expires, ...rest }) => (expires ? { ...rest, expires: Timestamp.fromMillis(expires) } : rest)

export class Store {
  #salt = null
  constructor(db) {
    this.db = db
    this.handles = db.collection('handles')
    this.waiting = db.collection('waiting')
    this.limits = db.collection('limits')
  }

  async find(id) {
    return live(await this.handles.doc(id).get())
  }

  async ofOwner(owner) {
    const found = await this.handles.where('owner', '==', owner).limit(1).get()
    return found.empty ? null : live(found.docs[0])
  }

  /** True if it's theirs now, or already was. */
  claim(id, record) {
    return this.db.runTransaction(async (t) => {
      const known = live(await t.get(this.handles.doc(id)))
      if (known) return known.name === record.name && known.keeper === record.keeper
      t.set(this.handles.doc(id), record)
      return true
    })
  }

  /** Whether `how` made something of what's there. */
  change(id, how) {
    return this.db.runTransaction(async (t) => {
      const next = how(live(await t.get(this.handles.doc(id))))
      if (next) t.set(this.handles.doc(id), dated(next))
      return next !== null
    })
  }

  async count(box) {
    return (await this.waiting.where('box', '==', box).count().get()).data().count
  }

  async put(box, id, sealed, expires) {
    await this.waiting.doc(`${box}-${id}`).set(dated({ box, sealed, expires }))
  }

  async list(box) {
    const found = await this.waiting.where('box', '==', box).limit(100).get()
    const kept = found.docs.filter((d) => live(d))
    return kept.map((d) => ({ id: d.id.slice(box.length + 1), sealed: d.data().sealed }))
  }

  async drop(box, ids) {
    const batch = this.db.batch()
    for (const id of ids) batch.delete(this.waiting.doc(`${box}-${id}`))
    await batch.commit()
  }

  /** Network addresses aren't kept: only a hash, with a secret that's new each day. */
  async #secret(day) {
    if (this.#salt?.day === day) return this.#salt.secret
    const doc = this.limits.doc(`salt-${day}`)
    const secret = await this.db.runTransaction(async (t) => {
      const known = await t.get(doc)
      if (known.exists) return known.data().secret
      const fresh = randomBytes(32).toString('hex')
      t.set(doc, dated({ secret: fresh, expires: Date.now() + 2 * 86_400_000 }))
      return fresh
    })
    this.#salt = { day, secret }
    return secret
  }

  /** Counts one more of `what`, and says whether that's still within `most`. */
  async hit(what, most, lasts) {
    const day = Math.floor(Date.now() / lasts)
    const id = createHmac('sha256', await this.#secret(day)).update(what).digest('hex')
    const doc = this.limits.doc(id)
    return this.db.runTransaction(async (t) => {
      const count = (await t.get(doc)).data()?.count ?? 0
      if (count >= most) return false
      t.set(doc, dated({ count: count + 1, expires: (day + 2) * lasts }))
      return true
    })
  }
}
