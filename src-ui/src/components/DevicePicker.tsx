import type { Devices } from '../hooks/useDevices'
import type { Snapshot } from '../lib/studio'

function Select({
  label,
  value,
  options,
  problem,
  disabled,
  onChange,
}: {
  label: string
  value: string
  options: { value: string; label: string }[]
  problem?: string
  disabled?: boolean
  onChange: (value: string) => void
}) {
  // A remembered device that's unplugged must still show as the choice.
  const known = options.some((o) => o.value === value)
  return (
    <label className="flex flex-col gap-1 min-w-36 flex-1 text-left">
      <span className="text-xs text-(--text)">{label}</span>
      <select
        className="field truncate"
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
      >
        {!known && <option value={value}>{value} (missing)</option>}
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
      {problem && <span className="text-xs text-red-500 break-words">{problem}</span>}
    </label>
  )
}

const named = (names: string[]) => [
  { value: '', label: 'System default' },
  ...names.map((n) => ({ value: n, label: n })),
]

export function DevicePicker({ devices, snapshot }: { devices: Devices; snapshot: Snapshot }) {
  const { available, choice, choose, error } = devices
  const problems = snapshot.device_problems
  const camera = typeof choice.camera === 'object' ? String(choice.camera.index) : choice.camera
  const cameras = [
    { value: 'auto', label: 'Automatic' },
    ...(available?.cameras ?? []).map((c) => ({ value: String(c.index), label: c.name })),
    { value: 'off', label: 'Off' },
  ]
  return (
    <div className="flex flex-col gap-2" onPointerEnter={devices.refresh}>
      <div className="flex flex-wrap gap-3">
        <Select
          label="Microphone"
          value={choice.microphone ?? ''}
          options={named(available?.microphones ?? [])}
          problem={problems.microphone}
          disabled={snapshot.recording}
          onChange={(v) => choose({ microphone: v || null })}
        />
        <Select
          label="Camera"
          value={camera}
          options={cameras}
          problem={problems.camera}
          disabled={snapshot.recording}
          onChange={(v) => choose({ camera: v === 'auto' || v === 'off' ? v : { index: Number(v) } })}
        />
        <Select
          label="Headphones or speakers"
          value={choice.speaker ?? ''}
          options={named(available?.speakers ?? [])}
          problem={problems.speaker}
          onChange={(v) => choose({ speaker: v || null })}
        />
      </div>
      {error && <p className="text-sm text-red-500 text-left">{error}</p>}
    </div>
  )
}
