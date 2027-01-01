import { VoiceBars } from './VoiceBars'

/** The voice bars, small enough for the corner of a picture. */
export function VuMeter({ level }: { level: number }) {
  return (
    <div className="relative w-[69px] h-3.5">
      <VoiceBars level={level} small />
    </div>
  )
}
