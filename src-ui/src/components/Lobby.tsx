import { useState } from 'react'
import { useDevicePreview } from '../hooks/useDevicePreview'
import { VuMeter } from './VuMeter'

interface LobbyProps {
  onConnect: (url: string, token: string) => void
  error: string | null
  connecting: boolean
}

interface SelectProps {
  label: string
  value: string
  options: { deviceId: string; label: string }[]
  onChange: (id: string) => void
}

function DeviceSelect({ label, value, options, onChange }: SelectProps) {
  return (
    <label className="flex flex-col gap-1 flex-1 min-w-0">
      <span className="text-xs font-medium uppercase tracking-wide" style={{ color: 'var(--text)' }}>
        {label}
      </span>
      <select
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="px-2 py-1.5 rounded-md border text-sm outline-none truncate"
        style={{
          background: 'var(--code-bg)',
          borderColor: 'var(--border)',
          color: 'var(--text-h)',
        }}
      >
        {options.map((o) => (
          <option key={o.deviceId} value={o.deviceId}>
            {o.label}
          </option>
        ))}
      </select>
    </label>
  )
}

export function Lobby({ onConnect, error, connecting }: LobbyProps) {
  const [url, setUrl] = useState('ws://localhost:7880')
  const [token, setToken] = useState('')

  const {
    cameras, microphones, speakers,
    selectedCamera, selectedMic, selectedSpeaker,
    setSelectedCamera, setSelectedMic, setSelectedSpeaker,
    videoRef, audioLevel, permissionError,
  } = useDevicePreview()

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault()
    if (url && token) onConnect(url, token)
  }

  return (
    <div className="flex items-center justify-center min-h-screen px-6 py-10">
      <div className="flex flex-col lg:flex-row gap-8 w-full max-w-4xl">

        {/* Preview panel */}
        <div className="flex flex-col gap-3 flex-1">
          <div
            className="relative w-full rounded-xl overflow-hidden"
            style={{
              background: '#000',
              border: '1px solid var(--border)',
              aspectRatio: '16/9',
            }}
          >
            {permissionError ? (
              <div className="absolute inset-0 flex items-center justify-center">
                <p className="text-sm text-red-400 px-4 text-center">{permissionError}</p>
              </div>
            ) : cameras.length === 0 ? (
              <div className="absolute inset-0 flex flex-col items-center justify-center gap-2">
                <svg width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" style={{ color: 'var(--border)' }}>
                  <path d="M23 7l-7 5 7 5V7z" /><rect x="1" y="5" width="15" height="14" rx="2" ry="2" />
                  <line x1="1" y1="1" x2="23" y2="23" />
                </svg>
                <p className="text-xs" style={{ color: 'var(--text)' }}>No camera detected</p>
              </div>
            ) : (
              <video
                ref={videoRef}
                autoPlay
                playsInline
                muted
                className="w-full h-full object-cover"
              />
            )}

            {/* VU meter overlay */}
            <div
              className="absolute bottom-3 right-3 px-2 py-1.5 rounded-lg"
              style={{ background: 'rgba(0,0,0,0.55)', backdropFilter: 'blur(4px)' }}
            >
              <VuMeter level={audioLevel} />
            </div>
          </div>

          {/* Device selectors — only render selects for available devices */}
          {(cameras.length > 0 || microphones.length > 0 || speakers.length > 0) && (
            <div className="flex gap-2">
              {cameras.length > 0 && (
                <DeviceSelect
                  label="Camera"
                  value={selectedCamera}
                  options={cameras}
                  onChange={setSelectedCamera}
                />
              )}
              {microphones.length > 0 && (
                <DeviceSelect
                  label="Microphone"
                  value={selectedMic}
                  options={microphones}
                  onChange={setSelectedMic}
                />
              )}
              {speakers.length > 0 && (
                <DeviceSelect
                  label="Headphones"
                  value={selectedSpeaker}
                  options={speakers}
                  onChange={setSelectedSpeaker}
                />
              )}
            </div>
          )}
        </div>

        {/* Connection form */}
        <form
          onSubmit={handleSubmit}
          className="flex flex-col gap-4 w-full lg:w-72 justify-center"
        >
          <h1 className="text-2xl font-semibold tracking-tight m-0" style={{ color: 'var(--text-h)' }}>
            Join Room
          </h1>

          <div className="flex flex-col gap-1">
            <label className="text-xs font-medium uppercase tracking-wide" style={{ color: 'var(--text)' }}>
              Server URL
            </label>
            <input
              type="text"
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              placeholder="ws://localhost:7880"
              required
              className="px-3 py-2 rounded-md border text-sm outline-none"
              style={{
                background: 'var(--code-bg)',
                borderColor: 'var(--border)',
                color: 'var(--text-h)',
              }}
            />
          </div>

          <div className="flex flex-col gap-1">
            <label className="text-xs font-medium uppercase tracking-wide" style={{ color: 'var(--text)' }}>
              Token
            </label>
            <textarea
              value={token}
              onChange={(e) => setToken(e.target.value)}
              placeholder="Paste your LiveKit JWT token"
              required
              rows={4}
              className="px-3 py-2 rounded-md border text-sm outline-none resize-none font-mono"
              style={{
                background: 'var(--code-bg)',
                borderColor: 'var(--border)',
                color: 'var(--text-h)',
              }}
            />
          </div>

          {(error || permissionError) && (
            <p className="text-sm text-red-500">{error ?? permissionError}</p>
          )}

          <button
            type="submit"
            disabled={connecting || !url || !token}
            className="py-2 px-4 rounded-md text-sm font-medium disabled:opacity-50 transition-opacity hover:opacity-90"
            style={{ background: 'var(--accent)', color: '#fff' }}
          >
            {connecting ? 'Connecting…' : 'Connect'}
          </button>
        </form>
      </div>
    </div>
  )
}
