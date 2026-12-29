import { Mic, Pause, Play, X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { PLAYER, studio, type Playback, type RecordedFile } from '../lib/studio'
import { Picture } from './Picture'

function clock(seconds: number) {
  const s = Math.floor(seconds)
  const two = (n: number) => String(n).padStart(2, '0')
  const minutes = `${Math.floor(s / 60) % 60}:${two(s % 60)}`
  return s >= 3600 ? `${Math.floor(s / 3600)}:${minutes.padStart(5, '0')}` : minutes
}

/** Plays one recording over everything else. */
export function Player({ playback, file }: { playback: Playback; file?: RecordedFile }) {
  const { at, seconds, playing, has_video, has_sound, problem } = playback
  const box = useRef<HTMLDivElement>(null)
  // Where the slider is being dragged to, so that it doesn't jump back.
  const [dragged, setDragged] = useState<number | null>(null)
  const what = has_video ? 'Camera' : 'Microphone'

  useEffect(() => {
    const before = document.activeElement
    box.current?.focus()
    return () => {
      if (before instanceof HTMLElement) before.focus()
    }
  }, [])
  useEffect(() => {
    if (dragged === null) return
    const t = setTimeout(() => setDragged(null), 300)
    return () => clearTimeout(t)
  }, [dragged])

  return (
    <div
      ref={box}
      tabIndex={-1}
      role="dialog"
      aria-modal
      aria-label={`${file?.person ?? ''} ${what}`}
      className="fixed inset-0 z-10 flex flex-col bg-[#0b0c10] text-white outline-none"
      onKeyDown={(e) => {
        if (e.key === 'Escape') studio.closePlayer()
        else if (e.key === ' ' && !(e.target instanceof HTMLButtonElement)) {
          e.preventDefault()
          studio.setPlaying(!playing)
        }
      }}
    >
      <div className="flex items-center justify-between gap-3 px-4 h-14" data-tauri-drag-region>
        <span className="truncate font-medium">
          {file?.person} <span className="text-white/60 font-normal">{what}</span>
        </span>
        <button className="p-2 cursor-pointer" aria-label="Close player" onClick={() => studio.closePlayer()}>
          <X size={20} />
        </button>
      </div>
      <div className="relative flex-1 min-h-0 flex items-center justify-center">
        {has_video ? <Picture id={PLAYER} whole /> : <Mic size={72} className="text-white/40" aria-hidden />}
      </div>
      {(problem || (has_video && !has_sound)) && (
        <p className="px-4 pt-2 text-sm text-amber-400">{problem ?? 'This one was recorded without sound.'}</p>
      )}
      <div className="flex items-center gap-3 px-4 py-4">
        <button
          className="p-2 cursor-pointer"
          aria-label={playing ? 'Pause' : 'Play'}
          onClick={() => studio.setPlaying(!playing)}
        >
          {playing ? <Pause size={22} /> : <Play size={22} />}
        </button>
        <span className="text-sm tabular-nums">{clock(dragged ?? at)}</span>
        <input
          type="range"
          className="flex-1 min-w-0 accent-white"
          aria-label="Position"
          min={0}
          max={seconds}
          step={0.05}
          value={dragged ?? at}
          onChange={(e) => {
            const to = Number(e.target.value)
            setDragged(to)
            studio.seek(to)
          }}
        />
        <span className="text-sm tabular-nums">{clock(seconds)}</span>
      </div>
    </div>
  )
}
