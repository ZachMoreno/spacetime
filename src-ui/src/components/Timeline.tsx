import { useEffect, useState } from 'react'
import { studio, type RecordedFile } from '../lib/studio'

/**
 * What `load` gives, asked for again every `every` ms while the file grows and
 * once more when it's finished.
 */
function useFresh<T>(load: () => Promise<T>, file: string, growing: boolean, every: number) {
  const [value, setValue] = useState<T | null>(null)
  useEffect(() => {
    let stopped = false
    let again: ReturnType<typeof setTimeout>
    const next = async () => {
      // Worth another try, not worth a message: the file is fine.
      const got = await load().catch(() => null)
      if (stopped) return
      if (got !== null) setValue(got)
      if (growing) again = setTimeout(next, every)
    }
    next()
    return () => {
      stopped = true
      clearTimeout(again)
    }
    // `load` only depends on `file`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [file, growing, every])
  return value
}

function Waveform({ file, growing }: { file: string; growing: boolean }) {
  const bars = useFresh(() => studio.waveform(file), file, growing, 1000)
  if (!bars?.length) return null
  const lines = bars.map((bar, i) => {
    const half = (bar / 255) * 41
    return `M${i + 0.5} ${50 - half}V${50 + half}`
  })
  return (
    <div className="@container w-full h-full">
      <svg
        className="block w-full h-full text-(--accent)"
        viewBox={`0 0 ${bars.length} 100`}
        preserveAspectRatio="none"
        aria-hidden
      >
        {/* Drawn as strokes that ignore the stretching, so that the ends stay round. */}
        <path
          d={lines.join('')}
          fill="none"
          stroke="currentColor"
          className="[stroke-width:2] @3xs:[stroke-width:3.5]"
          strokeLinecap="round"
          vectorEffect="non-scaling-stroke"
        />
      </svg>
    </div>
  )
}

/** Pictures in what `studio.filmstrip` gives, side by side. */
const CELLS = 8

/** `room` is the part of a full row there is to fill, from 0 to 1. */
function Filmstrip({ file, growing, room }: { file: string; growing: boolean; room: number }) {
  const jpeg = useFresh(() => studio.filmstrip(file), file, growing, 3000)
  const [url, setUrl] = useState<string | null>(null)
  useEffect(() => {
    if (!jpeg?.byteLength) return
    const made = URL.createObjectURL(new Blob([jpeg], { type: 'image/jpeg' }))
    // Shown only once decoded, so refreshing it doesn't flicker.
    const image = new Image()
    image.src = made
    let stopped = false
    image.decode().then(
      () => !stopped && setUrl(made),
      () => {},
    )
    return () => {
      stopped = true
      // Leave time for the next one to take its place.
      setTimeout(() => URL.revokeObjectURL(made), 5000)
    }
  }, [jpeg])
  if (!url) return null
  // With less room there are fewer pictures, spread over the same time, and
  // their sides are cut off to fit. Squeezing them all in would distort them.
  const count = Math.min(CELLS, Math.max(1, Math.ceil(CELLS * room)))
  return (
    <span className="flex w-full h-full">
      {Array.from({ length: count }, (_, i) => {
        const cell = Math.floor(((i + 0.5) * CELLS) / count)
        return (
          <span key={i} className="relative flex-1 min-w-0 overflow-hidden">
            <img
              src={url}
              alt=""
              draggable={false}
              className="absolute left-1/2 h-full w-auto max-w-none"
              style={{ transform: `translateX(${(-100 * (cell + 0.5)) / CELLS}%)` }}
            />
          </span>
        )
      })}
    </span>
  )
}

/**
 * A recording from start to end. `reached` is how much of it the host has, from
 * 0 to 1. The host can only draw that much; whoever recorded it has it all, and
 * sees the rest dimmed.
 */
export function Timeline({
  file,
  reached,
  whole,
}: {
  file: RecordedFile
  reached: number
  whole: boolean
}) {
  const growing = file.state === 'recording' || file.state === 'sending'
  const percent = `${100 * reached}%`
  return (
    <span className="relative block h-11 rounded-md overflow-hidden bg-(--code-bg)">
      <span
        className="absolute inset-y-0 left-0 transition-[width] duration-200"
        style={{ width: whole ? '100%' : percent }}
      >
        {file.kind === 'video' ? (
          <Filmstrip file={file.file} growing={growing} room={whole ? 1 : reached} />
        ) : (
          <Waveform file={file.file} growing={growing} />
        )}
      </span>
      {whole && reached < 1 && (
        <span
          className="absolute inset-y-0 right-0 bg-(--bg) opacity-70 transition-[left] duration-200"
          style={{ left: percent }}
        />
      )}
    </span>
  )
}
