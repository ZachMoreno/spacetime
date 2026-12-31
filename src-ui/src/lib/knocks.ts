import type { Friend } from './account'
import type { Knock } from './studio'

/** Letters that pass for others, once small. */
const LOOKALIKES: Record<string, string> = Object.fromEntries(
  ['aаα', 'bв', 'cсϲ', 'dԁ', 'eеε', 'gɡ', 'hһн', 'iіι1lӏı|', 'jј', 'kкκ', 'mм', 'nпη', 'oоο0', 'pрρ', 'qԛ', 'sѕ', 'tтτ', 'uυ', 'vνѵ', 'wԝω', 'xхχ', 'yуγү'].flatMap(
    ([plain, ...others]) => others.map((other) => [other, plain]),
  ),
)

/** The words of a name, the same for all names that look alike. */
function words(name: string): string[] {
  const plain = name.normalize('NFKD').replace(/[\u0300-\u036f]/g, '').toLowerCase()
  const same = Array.from(plain, (c) => LOOKALIKES[c] ?? c).join('')
  return same.split(/[\s\p{P}]+/u).map((w) => w.replace(/[^\p{L}\p{M}\p{N}]/gu, '')).filter(Boolean)
}

/** Whether someone could take one name for the other: “Priya” and “Priya Shah”. */
export function alike(a: string, b: string): boolean {
  const [short, long] = [words(a), words(b)].sort((x, y) => x.length - y.length)
  if (!short.length) return false
  return short.every((w, i) => w === long[i]) || short.join('') === long.join('')
}

export interface Knocker {
  /** What to call them: a friend's as we know it, or whatever they typed. */
  name: string
  /** They've proven to be a friend. */
  friend: boolean
  /** What a friend calls themself this time, if that's something else. */
  alias: string | null
  /** A friend whose name this is, or nearly. If they've proven to be a friend, it's another one. */
  like: string | null
}

export function whoKnocks({ name, friend }: Knock, friends: Friend[]): Knocker {
  const known = friends.find((f) => f.person === friend)
  if (known) {
    const alias = name && known.name && name !== known.name ? name : null
    // Friends choose their own names, and could choose each other's.
    const like = friends.find((f) => f !== known && alike(f.name, known.name))?.name ?? null
    return { name: known.name || name || 'Someone', friend: true, alias, like }
  }
  const like = friends.find((f) => alike(f.name, name))?.name ?? null
  return { name: name || 'Someone', friend: false, alias: null, like }
}

/** For reading out loud. */
export function describe({ name, friend, like }: Knocker): string {
  if (friend) return like ? `Your friend ${name} (not your other friend ${like})` : `Your friend ${name}`
  return like ? `${name} (not confirmed as your friend)` : name
}
