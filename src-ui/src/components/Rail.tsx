import { useState, type ReactNode } from 'react'

/** Buttons at the window's edge. What's behind the one pointed at follows the pointer. */
export function Rail({ label, className = '', children }: { label: string; className?: string; children: ReactNode }) {
  // It fades in where the pointer arrives, and only slides from there on.
  const [spot, setSpot] = useState({ top: 0, shown: false, slides: false })
  const hide = () => setSpot((s) => (s.shown ? { ...s, shown: false } : s))
  return (
    <div
      className={`rail ${className}`}
      role="toolbar"
      aria-orientation="vertical"
      aria-label={label}
      onPointerOver={(e) => {
        const button = (e.target as Element).closest('.rail-btn')
        // A finger leaves nothing to follow.
        if (!button || e.pointerType === 'touch') return hide()
        const rail = e.currentTarget
        const top = button.getBoundingClientRect().top - rail.getBoundingClientRect().top - rail.clientTop
        setSpot((s) => ({ top, shown: true, slides: s.shown }))
      }}
      onPointerLeave={hide}
    >
      <span
        className="rail-spot"
        style={{
          transform: `translateY(${spot.top}px)`,
          opacity: spot.shown ? 1 : 0,
          transitionProperty: spot.slides ? 'transform, opacity' : 'opacity',
        }}
        aria-hidden
      />
      {children}
    </div>
  )
}
