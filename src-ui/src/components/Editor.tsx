import {
  FileOutput,
  Maximize2,
  Pause,
  Play,
  Redo2,
  Scissors,
  Trash2,
  Undo2,
  Volume2,
  VolumeX,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react'
import {
  memo,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from 'react'
import { clipAt, endOf, lengthOf, move, opening, remove, snap, split, toggleMute, trim } from '../lib/edit'
import { clock, levelOf, studio, type Clip, type Edit, type EditorState, type Lane, type Playback } from '../lib/studio'
import { Avatar } from './Avatar'
import { Picture } from './Picture'
import { VoiceBars } from './VoiceBars'

/** Width of the column of names, and height of a lane, in pixels. */
const NAMES = 112
const LANE = 68
/** Shape of the pictures in a filmstrip, and how many there are. */
const CELL = 80 / 96
const CELLS = 8
/** Measurements a second in `studio.loudness`. */
const DETAIL = 20
/** Pixels a second, at most. */
const CLOSEST = 400
/** How near a dragged edge gets before it jumps to line up, in pixels. */
const REACH = 8
/** How long the first and last pictures stay, as in `edit.rs`. */
const HOLD = 1

/** One for each person, in order. */
const COLOURS = ['#3f6f8f', '#a85a34', '#5b6bb0', '#3d7d5f', '#8a5a9c', '#a8506a', '#7a7337', '#3a7f86']

/** What a lane looks like, once loaded. */
interface Look {
  /** As `studio.loudness` gives it. */
  loud: Uint8Array | null
  /** Address of a filmstrip. */
  strip: string | null
}

function useLook(lane: Lane): Look {
  const [look, setLook] = useState<Look>({ loud: null, strip: null })
  const { sound, video } = lane
  useEffect(() => {
    let stopped = false
    let url: string | null = null
    const failed = (e: unknown) => console.error('previewing', e)
    if (sound) {
      studio
        .loudness(sound.file)
        .then((b) => !stopped && setLook((l) => ({ ...l, loud: new Uint8Array(b) })), failed)
    }
    if (video) {
      studio.filmstrip(video.file).then((jpeg) => {
        if (stopped || !jpeg.byteLength) return
        const made = (url = URL.createObjectURL(new Blob([jpeg], { type: 'image/jpeg' })))
        setLook((l) => ({ ...l, strip: made }))
      }, failed)
    }
    return () => {
      stopped = true
      if (url) URL.revokeObjectURL(url)
    }
    // Neither changes once recorded.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sound?.file, video?.file])
  return look
}

/** How loud a lane was at `time` in the recording. */
function heard(lane: Lane, look: Look, time: number) {
  if (!lane.sound || !look.loud) return 0
  return levelOf(look.loud[Math.floor((time - lane.sound.starts) * DETAIL)] ?? 0)
}

/** Whether there's a picture of someone at `time` in the recording. */
const filmed = ({ video }: Lane, time: number) =>
  video !== null && time >= video.starts - HOLD && time <= video.starts + video.seconds + HOLD

/** The part of the timeline in view, in pixels. */
interface View {
  left: number
  width: number
}

/** What's in a clip. However long it is, only the part in view is drawn. */
const ClipLook = memo(function ClipLook({ clip, lane, look, px, left, width }: {
  clip: Clip
  lane: Lane
  look: Look
  px: number
  /** Of what's in view, from the clip's own left. */
  left: number
  width: number
}) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const { loud, strip } = look
  const { from } = clip
  const starts = lane.sound?.starts ?? 0
  useEffect(() => {
    const c = canvas.current
    const pen = c?.getContext('2d')
    if (!c || !pen || !loud) return
    const scale = window.devicePixelRatio || 1
    c.width = Math.max(1, Math.round(width * scale))
    c.height = Math.round(c.clientHeight * scale)
    pen.scale(scale, scale)
    pen.fillStyle = 'rgb(255 255 255 / 0.85)'
    const height = c.clientHeight
    // As tall as they get, unless it's all but silent.
    let top = 85
    for (const b of loud) top = Math.max(top, b)
    const pitch = 4
    for (let n = Math.floor(left / pitch); n * pitch < left + width; n++) {
      const at = (from + (n * pitch) / px - starts) * DETAIL
      const until = Math.max(at + 1, at + (pitch / px) * DETAIL)
      let most = 0
      for (let i = Math.max(0, Math.floor(at)); i < until && i < loud.length; i++) most = Math.max(most, loud[i])
      const tall = Math.max(0, 1 + ((most - top) * 54) / 255 / 42) * (height - 2)
      const h = Math.max(1.5, tall)
      pen.beginPath()
      pen.roundRect(n * pitch - left + 1, (height - h) / 2, 2, h, 1)
      pen.fill()
    }
  }, [loud, from, starts, px, left, width])

  const film = lane.video
  const tall = lane.sound ? 28 : LANE - 8
  const wide = tall * CELL
  const pictures: ReactNode[] = []
  if (strip && film) {
    for (let n = Math.floor(left / wide); n * wide < left + width; n++) {
      const time = (from + ((n + 0.5) * wide) / px - film.starts) / film.seconds
      if (time < 0 || time > 1) continue
      const cell = Math.min(CELLS - 1, Math.floor(time * CELLS))
      pictures.push(
        <span
          key={n}
          className="absolute top-0"
          style={{
            left: n * wide,
            width: wide + 0.5,
            height: tall,
            background: `url(${strip}) ${-cell * wide}px 0 / ${CELLS * wide}px ${tall}px`,
          }}
        />,
      )
    }
  }
  return (
    <span className="absolute inset-0 pointer-events-none" aria-hidden>
      {pictures}
      {lane.sound && (
        <canvas ref={canvas} className="absolute bottom-1" style={{ left, width, top: film ? tall + 2 : 4, height: film ? LANE - 8 - tall - 5 : LANE - 16 }} />
      )}
    </span>
  )
})

/** Moves by itself between updates, so that it glides. */
function Playhead({ at, playing, px, end }: { at: number; playing: boolean; px: number; end: number }) {
  const line = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const began = performance.now()
    let frame = 0
    const draw = () => {
      const now = playing ? Math.min(end, at + (performance.now() - began) / 1000) : at
      if (line.current) line.current.style.transform = `translateX(${now * px}px)`
      if (playing) frame = requestAnimationFrame(draw)
    }
    draw()
    return () => cancelAnimationFrame(frame)
  }, [at, playing, px, end])
  return (
    <div ref={line} className="absolute inset-y-0 -ml-px w-0.5 bg-red-500 pointer-events-none z-10" style={{ left: NAMES }}>
      <span className="absolute -left-[4px] top-0 w-2.5 h-2.5 rounded-full bg-red-500" />
    </div>
  )
}

/** Seconds between marks on the ruler, so that they're neither crowded nor far apart. */
const stepFor = (px: number) => [0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800].find((s) => s * px >= 72) ?? 3600

function Ruler({ px, view }: { px: number; view: View }) {
  const step = stepFor(px)
  const marks = []
  for (let n = Math.floor(view.left / px / step); n * step * px < view.left + view.width; n++) {
    const time = n * step
    marks.push(
      <span key={n} className="absolute top-0 h-full pl-1 border-l border-(--border) text-[11px] leading-7 tabular-nums" style={{ left: time * px }}>
        {clock(time)}
        {step < 1 && (time % 1 ? '.5' : '.0')}
      </span>,
    )
  }
  return marks
}

/** Everyone who was recorded, as they are at `time` in the edit. */
function Stage({ lanes, looks, edit, time }: { lanes: Lane[]; looks: Look[]; edit: Edit; time: number }) {
  const columns = lanes.length === 1 ? '' : lanes.length <= 4 ? 'grid-cols-2' : 'grid-cols-3'
  return (
    <div className={`flex-1 min-h-32 grid auto-rows-fr gap-2 p-3 ${columns}`} aria-label="Preview" role="group">
      {lanes.map((lane, i) => {
        const clip = clipAt(edit, lane.id, time)
        const then = clip ? clip.from + time - clip.at : 0
        const seen = clip && filmed(lane, then)
        return (
          <div key={lane.id} className="tile tile-cell min-h-0! aspect-auto!" data-lane={lane.person}>
            {/* Kept while hidden, so that it's there at once when wanted. */}
            {lane.video && (
              <div className={`absolute inset-0 ${seen ? '' : 'invisible'}`}>
                <Picture id={lane.picture} whole />
              </div>
            )}
            {!seen && clip && <VoiceBars level={edit.muted.includes(lane.id) ? 0 : heard(lane, looks[i], then)} />}
            {!clip && <span className="text-sm text-white/40">{lane.person}</span>}
            {clip && <span className="badge left-2 bottom-2 px-2.5! py-1! rounded-(--round)! text-xs">{lane.person}</span>}
          </div>
        )
      })}
    </div>
  )
}

/** Hands each lane's look up, so that hooks can be used per lane. */
function Loader({ lane, onLook }: { lane: Lane; onLook: (id: string, look: Look) => void }) {
  const look = useLook(lane)
  useEffect(() => onLook(lane.id, look), [lane.id, look, onLook])
  return null
}

const NOTHING: Look = { loud: null, strip: null }

interface History {
  past: Edit[]
  edit: Edit
  future: Edit[]
}

function Desk({ opened, playback, onClose }: { opened: EditorState; playback: Playback | null; onClose: () => void }) {
  const { take, lanes } = opened
  const [{ past, edit: kept, future }, setHistory] = useState<History>({ past: [], edit: opened.edit, future: [] })
  /** What it would be, while something is dragged. */
  const [draft, setDraft] = useState<Edit | null>(null)
  const [chosen, setChosen] = useState<Set<number>>(new Set())
  const [looks, setLooks] = useState<Record<string, Look>>({})
  const [zoom, setZoom] = useState<number | null>(null)
  const [view, setView] = useState<View>({ left: 0, width: 600 })
  /** Where playback has been told to go, until it says it's there. */
  const [sought, setSought] = useState<number | null>(() => opening(opened.edit))
  const [problem, setProblem] = useState<string | null>(null)
  const [exported, setExported] = useState<string | 'busy' | null>(null)
  const [onLook] = useState(() => (id: string, look: Look) => setLooks((l) => ({ ...l, [id]: look })))

  const edit = draft ?? kept
  const mine = playback?.edit === take ? playback : null
  const playing = mine?.playing ?? false
  const length = lengthOf(kept)
  const head = Math.min(sought ?? mine?.at ?? 0, length)

  // All the way out, there's room to move things later.
  const span = Math.max(1, length, ...lanes.map((l) => l.ends)) * 1.04
  const fit = view.width / span
  const px = Math.min(Math.max(zoom ?? fit, fit), Math.max(CLOSEST, fit))

  // For what happens outside of rendering.
  const now = useRef({ head, playing, px })
  useEffect(() => {
    now.current = { head, playing, px }
  })

  // Only the latest edit matters to playback, and opening one takes a moment.
  const sending = useRef<{ busy: boolean; next: Edit | null; save: boolean }>({ busy: false, next: null, save: false })
  const send = async (next: Edit, save: boolean) => {
    const queue = sending.current
    queue.next = next
    queue.save ||= save
    if (queue.busy) return
    queue.busy = true
    const resume = now.current.playing
    try {
      while (queue.next) {
        const [sent, saving] = [queue.next, queue.save]
        ;[queue.next, queue.save] = [null, false]
        const at = Math.min(now.current.head, lengthOf(sent))
        setSought(at)
        if (saving) await studio.saveEdit(take, sent)
        await studio.playEdit(take, sent, at, resume)
      }
      setProblem(null)
    } catch (e) {
      setProblem(String(e))
    } finally {
      queue.busy = false
      settle()
    }
  }
  const seeks = useRef(0)
  /** Believe what playback says again, once it has had time to say it. */
  const settle = () => {
    const mark = ++seeks.current
    setTimeout(() => mark === seeks.current && setSought(null), 150)
  }
  const seek = (time: number) => {
    const at = Math.min(Math.max(0, time), length)
    seeks.current++
    setSought(at)
    studio.seek(at).then(settle, (e) => setProblem(String(e)))
  }

  useEffect(() => {
    send(opened.edit, false)
    return () => {
      studio.closePlayer()
    }
    // Once, on opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const commit = (next: Edit) => {
    setDraft(null)
    if (next === kept) return
    setHistory({ past: [...past, kept], edit: next, future: [] })
    setExported(null)
    send(next, true)
  }
  const step = (back: boolean) => {
    const from = back ? past : future
    const next = from.at(-1)
    if (!next) return
    const rest = from.slice(0, -1)
    setHistory(back ? { past: rest, edit: next, future: [...future, kept] } : { past: [...past, kept], edit: next, future: rest })
    setExported(null)
    send(next, true)
  }
  const cut = split(kept, head, chosen)
  const removeChosen = () => {
    commit(remove(kept, chosen))
    setChosen(new Set())
  }
  const togglePlaying = () => studio.setPlaying(!playing).catch((e) => setProblem(String(e)))

  const scroller = useRef<HTMLDivElement>(null)
  /** What to keep in place while zooming: a time, and where it is on screen. */
  const anchor = useRef<{ time: number; x: number } | null>(null)
  const zoomBy = (factor: number, x?: number) => {
    const el = scroller.current
    if (!el) return
    const { px, head } = now.current
    const headX = head * px - el.scrollLeft
    const at = x ?? (headX >= 0 && headX <= view.width ? headX : view.width / 2)
    anchor.current = { time: (el.scrollLeft + at) / px, x: at }
    setZoom(Math.min(CLOSEST, px * factor))
  }
  useLayoutEffect(() => {
    if (anchor.current && scroller.current) scroller.current.scrollLeft = anchor.current.time * px - anchor.current.x
    anchor.current = null
  }, [px])

  useEffect(() => {
    const el = scroller.current
    if (!el) return
    const look = () => setView({ left: el.scrollLeft, width: Math.max(1, el.clientWidth - NAMES) })
    const watch = new ResizeObserver(look)
    watch.observe(el)
    el.addEventListener('scroll', look, { passive: true })
    return () => {
      watch.disconnect()
      el.removeEventListener('scroll', look)
    }
  }, [])

  // These see the latest of everything by being replaced each time.
  useEffect(() => {
    const el = scroller.current
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return
      e.preventDefault()
      const x = e.clientX - (el?.getBoundingClientRect().left ?? 0) - NAMES
      zoomBy(Math.exp(-e.deltaY / 200), Math.max(0, x))
    }
    const key = (e: KeyboardEvent) => {
      const on = e.target as HTMLElement
      if (on.closest('input, textarea, select, [contenteditable], [role=tablist]') || e.altKey) return
      const command = e.ctrlKey || e.metaKey
      const k = e.key.toLowerCase()
      const nudge = e.shiftKey ? 1 : 0.1
      if (command && k === 'z') step(!e.shiftKey)
      else if (command && k === 'y') step(false)
      else if (command && k === 'a') setChosen(new Set(kept.clips.map((c) => c.id)))
      else if (command) return
      else if (k === ' ' && !on.closest('button')) togglePlaying()
      else if (k === 's') commit(cut)
      else if (k === 'delete' || k === 'backspace') removeChosen()
      else if (k === 'arrowleft') seek(head - nudge)
      else if (k === 'arrowright') seek(head + nudge)
      else if (k === 'home') seek(0)
      else if (k === 'end') seek(length)
      else if (k === 'escape' && chosen.size) setChosen(new Set())
      else return
      e.preventDefault()
    }
    el?.addEventListener('wheel', wheel, { passive: false })
    window.addEventListener('keydown', key)
    return () => {
      el?.removeEventListener('wheel', wheel)
      window.removeEventListener('keydown', key)
    }
  })

  // Keep up with playback.
  useEffect(() => {
    const el = scroller.current
    const x = head * px
    if (el && playing && (x > el.scrollLeft + view.width - 24 || x < el.scrollLeft)) el.scrollLeft = x - 40
  }, [head, playing, px, view.width])

  /** Follow the pointer until it's let go. */
  const drag = (e: ReactPointerEvent, during: (by: number, x: number) => void, after?: () => void) => {
    if (e.button !== 0) return
    const begun = e.clientX
    const stop = new AbortController()
    const { signal } = stop
    window.addEventListener('pointermove', (m) => m.pointerId === e.pointerId && during(m.clientX - begun, m.clientX), { signal })
    window.addEventListener('pointerup', () => (stop.abort(), after?.()), { signal })
    window.addEventListener('pointercancel', () => (stop.abort(), setDraft(null)), { signal })
  }
  const timeAt = (clientX: number) => {
    const el = scroller.current
    return el ? (clientX - el.getBoundingClientRect().left - NAMES + el.scrollLeft) / px : 0
  }
  const scrub = (e: ReactPointerEvent) => {
    seek(timeAt(e.clientX))
    drag(e, (_, x) => seek(timeAt(x)))
  }
  const grab = (e: ReactPointerEvent, clip: Clip, part: 'all' | 'start' | 'end') => {
    if (e.button !== 0) return
    e.stopPropagation()
    let moving = chosen
    if (part !== 'all') moving = new Set([clip.id])
    else if (e.shiftKey || e.ctrlKey || e.metaKey) {
      moving = new Set(chosen)
      if (!moving.delete(clip.id)) moving.add(clip.id)
    } else if (!chosen.has(clip.id)) moving = new Set([clip.id])
    setChosen(moving)
    if (!moving.has(clip.id)) return

    const others = kept.clips.filter((c) => !moving.has(c.id))
    const marks = [0, head, ...others.flatMap((c) => [c.at, endOf(c)])]
    const moved = kept.clips.filter((c) => moving.has(c.id))
    const edges = part === 'start' ? [clip.at] : part === 'end' ? [endOf(clip)] : moved.flatMap((c) => [c.at, endOf(c)])
    let next = kept
    const during = (by: number) => {
      if (next === kept && Math.abs(by) < 3) return
      // Back in line with everyone else is somewhere to stop, too.
      const home = part === 'all' ? [clip.from] : []
      let go = snap(by / px, edges, marks, REACH / px)
      if (go === by / px) go = snap(go, [clip.at], home, REACH / px)
      next = part === 'all' ? move(kept, moving, go) : trim(kept, lanes, clip.id, part, go)
      setDraft(next)
    }
    drag(e, during, () => commit(next))
  }

  const save = async () => {
    setExported('busy')
    try {
      setExported(await studio.exportEdit(take, kept))
    } catch (e) {
      setExported(null)
      setProblem(String(e))
    }
  }
  // Keeps the keyboard with the timeline after a click.
  const calm = { onMouseDown: (e: React.MouseEvent) => e.preventDefault() }
  const none = lanes.length > 0 && !kept.clips.length

  return (
    <>
      {lanes.map((lane) => (
        <Loader key={lane.id} lane={lane} onLook={onLook} />
      ))}
      <Stage lanes={lanes} looks={lanes.map((l) => looks[l.id] ?? NOTHING)} edit={edit} time={head} />

      <div className="shrink-0 flex flex-wrap items-center gap-x-1 gap-y-0.5 px-3 pb-1" role="toolbar" aria-label="Editing" {...calm}>
        <button className="tool" aria-label={playing ? 'Pause' : 'Play'} title="Play or pause (Space)" onClick={togglePlaying}>
          {playing ? <Pause size={18} /> : <Play size={18} />}
        </button>
        <span className="px-1 text-sm tabular-nums text-(--text-h)">
          {clock(head)} <span className="text-(--text)">/ {clock(length)}</span>
        </span>
        <span className="w-px h-5 mx-1 bg-(--border)" />
        <button
          className="tool"
          disabled={cut === kept}
          title={chosen.size ? 'Split what is selected at the red line (S)' : 'Split everyone at the red line (S)'}
          onClick={() => commit(cut)}
        >
          <Scissors size={16} aria-hidden /> Split
        </button>
        <button className="tool" disabled={!chosen.size} title="Delete what is selected (Delete)" onClick={removeChosen}>
          <Trash2 size={16} aria-hidden /> Delete
        </button>
        <button className="tool" aria-label="Undo" title="Undo (Ctrl+Z)" disabled={!past.length} onClick={() => step(true)}>
          <Undo2 size={16} />
        </button>
        <button className="tool" aria-label="Redo" title="Redo (Ctrl+Shift+Z)" disabled={!future.length} onClick={() => step(false)}>
          <Redo2 size={16} />
        </button>
        <span className="w-px h-5 mx-1 bg-(--border)" />
        <button className="tool" aria-label="Zoom out" title="Zoom out" disabled={px <= fit} onClick={() => zoomBy(1 / 1.6)}>
          <ZoomOut size={16} />
        </button>
        <button className="tool" aria-label="Zoom in" title="Zoom in (Ctrl and scroll)" disabled={px >= CLOSEST} onClick={() => zoomBy(1.6)}>
          <ZoomIn size={16} />
        </button>
        <button className="tool" aria-label="See all of it" title="See all of it" disabled={px <= fit} onClick={() => setZoom(null)}>
          <Maximize2 size={15} />
        </button>
        <span className="flex-1" />
        <button className="tool" disabled={exported === 'busy' || none} title="Mix the sound down to a new WAV file" onClick={save}>
          <FileOutput size={16} aria-hidden /> {exported === 'busy' ? 'Exporting…' : 'Export sound'}
        </button>
        <button className="tool" title="Your edit is saved" onClick={onClose}>
          <X size={16} aria-hidden /> Done
        </button>
      </div>
      {problem && <p className="px-4 pb-1 text-sm text-red-500" role="alert">{problem}</p>}
      {exported && exported !== 'busy' && (
        <p className="px-4 pb-1 text-xs" role="status">
          Exported to <span className="font-mono break-all select-text">{exported}</span>
        </p>
      )}

      <div
        ref={scroller}
        className="relative shrink-0 max-h-[45%] mx-3 mb-3 overflow-auto rounded-xl border border-(--border) bg-(--code-bg)"
        aria-label={`Timeline of recording ${take}`}
        role="group"
      >
        <div className="relative" style={{ width: NAMES + Math.max(view.width, span * px) }}>
          <div className="sticky top-0 z-20 flex h-7 bg-(--code-bg) border-b border-(--border)">
            <span className="sticky left-0 z-20 shrink-0 bg-(--code-bg) border-r border-(--border)" style={{ width: NAMES }} />
            <div className="relative flex-1 cursor-pointer touch-none select-none" data-ruler onPointerDown={scrub}>
              <Ruler px={px} view={view} />
            </div>
          </div>
          {lanes.map((lane, i) => {
            const muted = edit.muted.includes(lane.id)
            const look = looks[lane.id] ?? NOTHING
            const playingNow = clipAt(edit, lane.id, head)
            const then = playingNow ? playingNow.from + head - playingNow.at : 0
            const level = playingNow && playing ? heard(lane, look, then) : 0
            return (
              <div key={lane.id} className="flex border-b last:border-b-0 border-(--border)" style={{ height: LANE }}>
                <div
                  className="sticky left-0 z-20 shrink-0 flex flex-col justify-center gap-1 px-2 bg-(--code-bg) border-r border-(--border)"
                  style={{ width: NAMES }}
                >
                  <div className="flex items-center gap-1">
                    <Avatar name={lane.person} picture={playingNow && filmed(lane, then) ? lane.picture : null} level={level} muted={muted} />
                    <span className="flex-1" />
                    <button
                      className="tool px-0! min-w-8! h-8!"
                      disabled={!lane.sound}
                      aria-label={`${muted ? 'Unmute' : 'Mute'} ${lane.person}`}
                      aria-pressed={muted}
                      title={muted ? 'Unmute' : 'Mute'}
                      onClick={() => commit(toggleMute(kept, lane.id))}
                      {...calm}
                    >
                      {muted ? <VolumeX size={15} className="text-red-500" /> : <Volume2 size={15} />}
                    </button>
                  </div>
                  <span className="text-[11px] leading-3 truncate text-(--text-h)" aria-hidden>
                    {lane.person}
                  </span>
                </div>
                <div className="relative flex-1 overflow-hidden" onPointerDown={(e) => (setChosen(new Set()), scrub(e))}>
                  {edit.clips
                    .filter((c) => c.lane === lane.id)
                    .map((clip) => {
                      const [x, width] = [clip.at * px, (clip.to - clip.from) * px]
                      const left = Math.max(0, view.left - x)
                      const shown = Math.min(width, view.left + view.width - x) - left
                      if (shown <= 0) return null
                      return (
                        <div
                          key={clip.id}
                          className={`clip ${muted ? 'opacity-45' : ''}`}
                          style={{ left: x, width: Math.max(2, width - 1), '--clip': COLOURS[i % COLOURS.length] } as CSSProperties}
                          role="button"
                          tabIndex={0}
                          aria-pressed={chosen.has(clip.id)}
                          aria-label={`${lane.person}, ${clock(clip.at)} to ${clock(endOf(clip))}`}
                          onPointerDown={(e) => grab(e, clip, 'all')}
                          onKeyDown={(e) => e.key === 'Enter' && setChosen(new Set([clip.id]))}
                        >
                          <ClipLook clip={clip} lane={lane} look={look} px={px} left={left} width={shown} />
                          <span className="clip-end left-0" onPointerDown={(e) => grab(e, clip, 'start')} />
                          <span className="clip-end right-0" onPointerDown={(e) => grab(e, clip, 'end')} />
                        </div>
                      )
                    })}
                </div>
              </div>
            )
          })}
          <Playhead at={head} playing={playing && sought === null} px={px} end={length} />
        </div>
      </div>
      {none && <p className="-mt-1 px-4 pb-3 text-sm">There's nothing left. Undo brings it back.</p>}
    </>
  )
}

/** Cut and rearrange a recording of everyone. The recordings never change. */
export function Editor({ take, playback, onClose }: { take: number; playback: Playback | null; onClose: () => void }) {
  const [opened, setOpened] = useState<EditorState | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  useEffect(() => {
    let stopped = false
    studio.openEdit(take).then(
      (o) => !stopped && setOpened(o),
      (e) => !stopped && setProblem(String(e)),
    )
    return () => {
      stopped = true
    }
  }, [take])
  return (
    <section className="flex-1 min-h-0 flex flex-col text-left" aria-label={`Editing recording ${take}`}>
      {opened ? (
        <Desk opened={opened} playback={playback} onClose={onClose} />
      ) : (
        <div className="m-auto flex flex-col items-center gap-3 p-4">
          <p className={problem ? 'text-red-500' : ''}>{problem ?? 'Opening…'}</p>
          {problem && (
            <button className="btn" onClick={onClose}>
              Close
            </button>
          )}
        </div>
      )}
    </section>
  )
}
