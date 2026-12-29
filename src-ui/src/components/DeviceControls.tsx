import { Check, ChevronDown, Mic, MicOff, Video, VideoOff } from 'lucide-react'
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import type { Devices } from '../hooks/useDevices'
import { studio, type Snapshot } from '../lib/studio'

interface Section {
  title: string
  value: string
  options: { value: string; label: string }[]
  problem?: string
  /** Why it can't be changed now. */
  locked?: string
  onChoose: (value: string) => void
}

const WIDTH = 288
const MARGIN = 8

/** Opens above `anchor`, over everything. */
function Menu({ anchor, label, sections, onClose }: {
  anchor: HTMLElement
  label: string
  sections: Section[]
  onClose: () => void
}) {
  const menu = useRef<HTMLDivElement>(null)
  const [box] = useState(() => anchor.getBoundingClientRect())

  useEffect(() => {
    const items = () => [...(menu.current?.querySelectorAll<HTMLElement>('[role=menuitemradio]:enabled') ?? [])]
    const chosen = items().find((i) => i.ariaChecked === 'true') ?? items()[0]
    ;(chosen ?? menu.current)?.focus()
    const press = (e: PointerEvent) => {
      const at = e.target as Node
      if (!menu.current?.contains(at) && !anchor.contains(at)) onClose()
    }
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape' || e.key === 'Tab') {
        e.preventDefault()
        onClose()
        anchor.focus()
      } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault()
        const all = items()
        const step = e.key === 'ArrowDown' ? 1 : -1
        all[(all.indexOf(document.activeElement as HTMLElement) + step + all.length) % all.length]?.focus()
      }
    }
    document.addEventListener('pointerdown', press)
    document.addEventListener('keydown', key)
    window.addEventListener('resize', onClose)
    return () => {
      document.removeEventListener('pointerdown', press)
      document.removeEventListener('keydown', key)
      window.removeEventListener('resize', onClose)
    }
  }, [anchor, onClose])

  return createPortal(
    <div
      ref={menu}
      role="menu"
      aria-label={label}
      tabIndex={-1}
      className="fixed z-50 overflow-auto rounded-xl border border-(--border) bg-(--bg) p-1.5 text-sm text-left shadow-(--shadow) outline-none"
      style={{
        width: `min(${WIDTH}px, 100vw - ${2 * MARGIN}px)`,
        left: Math.max(MARGIN, Math.min(box.left, window.innerWidth - WIDTH - MARGIN)),
        bottom: window.innerHeight - box.top + MARGIN,
        maxHeight: box.top - 2 * MARGIN,
      }}
    >
      {sections.map(({ title, value, options, problem, locked, onChoose }) => (
        <div key={title} role="group" aria-label={title} className="not-first:mt-1.5 not-first:border-t border-(--border) not-first:pt-1.5">
          <p className="px-2 py-1 text-xs">{title}</p>
          {options.map((o) => (
            <button
              key={o.value}
              type="button"
              role="menuitemradio"
              aria-checked={o.value === value}
              disabled={!!locked}
              className="flex w-full items-center gap-2 rounded-lg px-2 py-2 text-left text-(--text-h) enabled:cursor-pointer enabled:hover:bg-(--accent-bg) focus-visible:bg-(--accent-bg) outline-none disabled:opacity-45"
              onClick={() => {
                onChoose(o.value)
                onClose()
                anchor.focus()
              }}
            >
              <Check size={16} className={`shrink-0 ${o.value === value ? '' : 'invisible'}`} aria-hidden />
              <span className="truncate" title={o.label}>{o.label}</span>
            </button>
          ))}
          {locked && <p className="px-2 py-1 text-xs">{locked}</p>}
          {problem && <p className="px-2 py-1 text-xs text-red-500 break-words">{problem}</p>}
        </div>
      ))}
    </div>,
    document.body,
  )
}

/** An on/off button, with a chevron beside it for choosing the device. */
function Toggle({ on, name, title, disabled, onToggle, onOpen, sections, children }: {
  on: boolean
  name: string
  title: string
  disabled?: boolean
  onToggle: () => void
  onOpen: () => void
  sections: Section[]
  children: ReactNode
}) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null)
  const problem = sections.map((s) => s.problem).find(Boolean)
  const look = on ? '' : 'btn-danger'
  return (
    <div className="flex">
      <button
        type="button"
        className={`btn h-10 w-11 p-0! rounded-r-none! ${look}`}
        aria-label={`Turn ${name} ${on ? 'off' : 'on'}`}
        title={title}
        disabled={disabled}
        onClick={onToggle}
      >
        {children}
      </button>
      <button
        type="button"
        className="btn relative h-10 w-7 p-0! rounded-l-none! border-l-0!"
        aria-label={`Choose ${name}`}
        aria-haspopup="menu"
        aria-expanded={anchor !== null}
        title={problem ?? `Choose ${name}`}
        onClick={(e) => {
          onOpen()
          setAnchor(anchor ? null : e.currentTarget)
        }}
      >
        <ChevronDown size={14} className={anchor ? 'rotate-180' : ''} />
        {problem && <span className="absolute -right-1 -top-1 w-2.5 h-2.5 rounded-full bg-amber-500" aria-hidden />}
      </button>
      {anchor && (
        <Menu anchor={anchor} label={`Choose ${name}`} sections={sections} onClose={() => setAnchor(null)} />
      )}
    </div>
  )
}

/** The choices, including a remembered one that's unplugged. */
function choices(value: string, options: Section['options']) {
  return options.some((o) => o.value === value) ? options : [...options, { value, label: `${value} (missing)` }]
}

const named = (value: string, names: string[] = []) =>
  choices(value, [{ value: '', label: 'System default' }, ...names.map((n) => ({ value: n, label: n }))])

export function DeviceControls({ devices, snapshot }: { devices: Devices; snapshot: Snapshot }) {
  const { available, choice, choose, camera, refresh } = devices
  const { muted, recording, device_problems: problems } = snapshot
  const locked = recording ? 'Stop recording to change this.' : undefined
  const cameraOn = choice.camera !== 'off'
  const chosenCamera = typeof camera === 'object' ? String(camera.index) : 'auto'
  return (
    <>
      <Toggle
        on={!muted}
        name="microphone"
        title={`${muted ? 'Unmute' : 'Mute'} yourself on the call. Recording isn't affected.`}
        onToggle={() => studio.mute(!muted)}
        onOpen={refresh}
        sections={[
          {
            title: 'Microphone',
            value: choice.microphone ?? '',
            options: named(choice.microphone ?? '', available?.microphones),
            problem: problems.microphone,
            locked,
            onChoose: (v) => choose({ microphone: v || null }),
          },
          {
            title: 'Headphones or speakers',
            value: choice.speaker ?? '',
            options: named(choice.speaker ?? '', available?.speakers),
            problem: problems.speaker,
            onChoose: (v) => choose({ speaker: v || null }),
          },
        ]}
      >
        {muted ? <MicOff size={18} /> : <Mic size={18} />}
      </Toggle>
      <Toggle
        on={cameraOn}
        name="camera"
        title={locked ?? `Turn your camera ${cameraOn ? 'off' : 'on'}`}
        disabled={recording}
        onToggle={() => choose({ camera: cameraOn ? 'off' : camera })}
        onOpen={refresh}
        sections={[
          {
            title: 'Camera',
            value: chosenCamera,
            options: choices(chosenCamera, [
              { value: 'auto', label: 'Automatic' },
              ...(available?.cameras ?? []).map((c) => ({ value: String(c.index), label: c.name })),
            ]),
            problem: problems.camera,
            locked,
            // Choosing one also turns it on.
            onChoose: (v) => choose({ camera: v === 'auto' ? v : { index: Number(v) } }),
          },
        ]}
      >
        {cameraOn ? <Video size={18} /> : <VideoOff size={18} />}
      </Toggle>
    </>
  )
}

/** What's wrong with the devices, if anything. */
export function DeviceProblems({ devices, snapshot }: { devices: Devices; snapshot: Snapshot }) {
  const problems = [devices.error, ...Object.values(snapshot.device_problems)].filter(Boolean)
  return problems.map((p) => (
    <p key={p} className="text-sm text-red-500 text-left break-words">
      {p}
    </p>
  ))
}
