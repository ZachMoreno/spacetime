import { MicOff } from 'lucide-react'
import { initials, loudness } from '../lib/studio'
import { Picture } from './Picture'
import { VoiceBars } from './VoiceBars'

/** Someone in a small circle: their camera, or how loud they are. */
export function Avatar({
  name,
  picture,
  level,
  muted = false,
  away = false,
  mirrored = false,
}: {
  name: string
  /** Id of what to show. Without one, there are bars. */
  picture: string | null
  level: number
  muted?: boolean
  /** There is nothing to see or hear of them. */
  away?: boolean
  mirrored?: boolean
}) {
  const talking = !muted && !away && loudness(level) > 0.4
  return (
    <span className="relative block w-10 h-10" title={name}>
      <span className={`avatar ${talking ? 'avatar-talking' : ''}`}>
        {away ? (
          <span className="text-xs font-semibold text-white/70" aria-hidden>
            {initials(name)}
          </span>
        ) : picture ? (
          <Picture id={picture} mirrored={mirrored} />
        ) : (
          <span className="relative block w-6 h-5">
            <VoiceBars level={muted ? 0 : level} small />
          </span>
        )}
      </span>
      {muted && (
        <span className="absolute -right-0.5 -bottom-0.5 p-0.5 rounded-full bg-(--bg) text-red-500">
          <MicOff size={11} aria-label="Muted" />
        </span>
      )}
      <span className="sr-only">{name}</span>
    </span>
  )
}
