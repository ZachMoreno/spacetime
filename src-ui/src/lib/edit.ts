import type { Clip, Edit, Lane } from './studio'

// Everything that can be done to an edit. Each gives a new one, or the same one
// if there is nothing to do. Times are in seconds.

/** The shortest a clip can be made. */
const SHORTEST = 0.1

export const endOf = (clip: Clip) => clip.at + clip.to - clip.from

export const lengthOf = (edit: Edit) => edit.clips.reduce((end, c) => Math.max(end, endOf(c)), 0)

/**
 * Where to begin looking. Guests start a moment after the host, so at 0 most of
 * them aren't there yet.
 */
export function opening(edit: Edit) {
  const first = new Map<string, number>()
  for (const c of edit.clips) first.set(c.lane, Math.min(c.at, first.get(c.lane) ?? Infinity))
  const soon = [...first.values()].filter((at) => at < 1)
  return soon.length ? Math.max(...soon) + 0.01 : 0
}

/** Whose clip plays at `time`, if any. */
export const clipAt = (edit: Edit, lane: string, time: number) =>
  edit.clips.find((c) => c.lane === lane && c.at <= time && time < endOf(c))

/** Where a clip can go without passing over its neighbours. */
function room(clips: Clip[], clip: Clip, moving: Set<number>) {
  const others = clips.filter((c) => c.lane === clip.lane && c.id !== clip.id && !moving.has(c.id))
  const before = others.filter((c) => c.at < clip.at).map(endOf)
  const after = others.filter((c) => c.at > clip.at).map((c) => c.at)
  return { from: Math.max(0, ...before), to: Math.min(Infinity, ...after) }
}

const clamp = (n: number, low: number, high: number) => Math.min(Math.max(n, low), high)

/** Cut the chosen clips at `time`, or everyone's if none are chosen. */
export function split(edit: Edit, time: number, chosen: Set<number>): Edit {
  let next = Math.max(0, ...edit.clips.map((c) => c.id)) + 1
  const clips = edit.clips.flatMap((c) => {
    const inside = c.at + SHORTEST <= time && time <= endOf(c) - SHORTEST
    if (!inside || (chosen.size > 0 && !chosen.has(c.id))) return [c]
    const cut = c.from + time - c.at
    return [
      { ...c, to: cut },
      { ...c, id: next++, at: time, from: cut },
    ]
  })
  return clips.length === edit.clips.length ? edit : { ...edit, clips }
}

export function remove(edit: Edit, chosen: Set<number>): Edit {
  const clips = edit.clips.filter((c) => !chosen.has(c.id))
  return clips.length === edit.clips.length ? edit : { ...edit, clips }
}

/** Move the chosen clips together, as far as there's room for all of them. */
export function move(edit: Edit, chosen: Set<number>, by: number): Edit {
  const moving = edit.clips.filter((c) => chosen.has(c.id))
  let [least, most] = [-Infinity, Infinity]
  for (const clip of moving) {
    const free = room(edit.clips, clip, chosen)
    least = Math.max(least, free.from - clip.at)
    most = Math.min(most, free.to - endOf(clip))
  }
  const go = clamp(by, Math.min(least, 0), Math.max(most, 0))
  if (!moving.length || go === 0) return edit
  return { ...edit, clips: edit.clips.map((c) => (chosen.has(c.id) ? { ...c, at: c.at + go } : c)) }
}

/** Drag one end of a clip. There's never more of it than was recorded. */
export function trim(edit: Edit, lanes: Lane[], id: number, side: 'start' | 'end', by: number): Edit {
  const clip = edit.clips.find((c) => c.id === id)
  const lane = lanes.find((l) => l.id === clip?.lane)
  if (!clip || !lane) return edit
  const free = room(edit.clips, clip, new Set())
  const shorter = clip.to - clip.from - SHORTEST
  const changed = { ...clip }
  if (side === 'start') {
    const go = clamp(by, Math.min(0, Math.max(lane.starts - clip.from, free.from - clip.at)), Math.max(0, shorter))
    changed.at += go
    changed.from += go
  } else {
    changed.to += clamp(by, Math.min(0, -shorter), Math.max(0, Math.min(lane.ends - clip.to, free.to - endOf(clip))))
  }
  if (changed.from === clip.from && changed.to === clip.to) return edit
  return { ...edit, clips: edit.clips.map((c) => (c.id === id ? changed : c)) }
}

export function toggleMute(edit: Edit, lane: string): Edit {
  const muted = edit.muted.includes(lane) ? edit.muted.filter((l) => l !== lane) : [...edit.muted, lane]
  return { ...edit, muted }
}

/** `by`, or whatever nearby amount brings one of `edges` to one of `marks`. */
export function snap(by: number, edges: number[], marks: number[], reach: number) {
  let best = by
  let near = reach
  for (const edge of edges) {
    for (const mark of marks) {
      const off = Math.abs(edge + by - mark)
      if (off < near) [near, best] = [off, mark - edge]
    }
  }
  return best
}
