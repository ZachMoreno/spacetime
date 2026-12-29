import { Pause, Play, X } from 'lucide-react'
import { clock, PLAYER, studio, type Playback, type RecordedFile } from '../lib/studio'
import { Picture } from './Picture'

/** The picture of the recording being played. Its timeline is in the list. */
export function Player({
  playback,
  file,
  className,
}: {
  playback: Playback
  file?: RecordedFile
  className: string
}) {
  const { at, seconds, playing, has_sound } = playback
  return (
    <section
      aria-label={`Playing ${file?.person ?? ''}`}
      className={`flex flex-col overflow-hidden bg-[#0b0c10] text-white ${className}`}
      onKeyDown={(e) => {
        if (e.key === 'Escape') studio.closePlayer()
      }}
    >
      <div className="relative flex-1 min-h-0">
        <Picture id={PLAYER} whole />
      </div>
      <div className="flex items-center gap-3 px-3 py-2 text-sm">
        <button
          type="button"
          className="p-1 cursor-pointer"
          aria-label={playing ? 'Pause' : 'Play'}
          onClick={() => studio.setPlaying(!playing)}
        >
          {playing ? <Pause size={20} /> : <Play size={20} />}
        </button>
        <span className="tabular-nums">
          {clock(at)} / {clock(seconds)}
        </span>
        <span className="flex-1 truncate text-white/70">
          {file?.person}
          {!has_sound && ' (no sound was recorded)'}
        </span>
        <button
          type="button"
          className="p-1 cursor-pointer"
          aria-label="Close player"
          onClick={() => studio.closePlayer()}
        >
          <X size={20} />
        </button>
      </div>
    </section>
  )
}
