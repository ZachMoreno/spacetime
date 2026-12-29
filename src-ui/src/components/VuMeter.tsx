import { loudness } from '../lib/studio'

const SEGMENTS = 14

export function VuMeter({ level }: { level: number }) {
  const loud = loudness(level)
  return (
    <div className="flex items-end gap-px h-5" role="meter" aria-label="Level" aria-valuenow={Math.round(loud * 100)}>
      {Array.from({ length: SEGMENTS }, (_, i) => (
        <div
          key={i}
          className="w-1 rounded-sm transition-opacity duration-75"
          style={{
            height: `${40 + (i / SEGMENTS) * 60}%`,
            background: i < 10 ? '#22c55e' : i < 12 ? '#eab308' : '#ef4444',
            opacity: loud > i / SEGMENTS ? 1 : 0.2,
          }}
        />
      ))}
    </div>
  )
}
