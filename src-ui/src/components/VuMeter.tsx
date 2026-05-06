const SEGMENTS = 12

export function VuMeter({ level }: { level: number }) {
  return (
    <div className="flex items-end gap-px" style={{ height: 24 }}>
      {Array.from({ length: SEGMENTS }, (_, i) => {
        const threshold = (i + 1) / SEGMENTS
        const active = level >= threshold * 0.75
        const color = i < 8 ? '#22c55e' : i < 10 ? '#eab308' : '#ef4444'
        return (
          <div
            key={i}
            className="w-1.5 rounded-sm"
            style={{
              height: `${40 + (i / SEGMENTS) * 60}%`,
              background: color,
              opacity: active ? 1 : 0.2,
              transition: 'opacity 60ms linear',
            }}
          />
        )
      })}
    </div>
  )
}
