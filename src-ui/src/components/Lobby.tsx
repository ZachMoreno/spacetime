import { useState } from 'react'
import type { Devices } from '../hooks/useDevices'
import { ME, studio, type Snapshot } from '../lib/studio'
import { DevicePicker } from './DevicePicker'
import { FileList } from './FileList'
import { Picture } from './Picture'
import { SaveStatus } from './SaveStatus'
import { VuMeter } from './VuMeter'

export function Lobby({ snapshot, devices }: { snapshot: Snapshot; devices: Devices }) {
  const [name, setName] = useState(() => localStorage.getItem('name') ?? '')
  const [code, setCode] = useState('')
  const [busy, setBusy] = useState<'host' | 'join' | null>(null)
  const [error, setError] = useState<string | null>(null)

  const enter = async (how: 'host' | 'join') => {
    setBusy(how)
    setError(null)
    localStorage.setItem('name', name.trim())
    try {
      if (how === 'host') await studio.host(name)
      else await studio.join(name, code)
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(null)
    }
  }

  return (
    <main className="flex-1 min-h-0 overflow-auto flex p-4 sm:p-8" data-tauri-drag-region>
      <div className="flex flex-col lg:flex-row gap-6 lg:gap-10 w-full max-w-5xl items-center m-auto">
        <section className="flex flex-col gap-4 w-full lg:flex-1 min-w-0">
          <div className="tile">
            {snapshot.camera_on ? (
              <Picture id={ME} mirrored={devices.facingMe} />
            ) : (
              <span className="text-sm text-white/60">Camera off</span>
            )}
            <div className="badge right-3 bottom-3">
              <VuMeter level={snapshot.level} />
            </div>
          </div>
          <DevicePicker devices={devices} snapshot={snapshot} />
        </section>

        <form
          className="flex flex-col gap-4 w-full lg:w-80 text-left"
          onSubmit={(e) => {
            e.preventDefault()
            enter(code.trim() ? 'join' : 'host')
          }}
        >
          <label className="flex flex-col gap-1">
            <span className="text-xs text-(--text)">Your name</span>
            <input
              className="field"
              value={name}
              maxLength={48}
              onChange={(e) => setName(e.target.value)}
            />
          </label>
          <button
            type="button"
            className="btn btn-primary"
            disabled={!name.trim() || busy !== null}
            onClick={() => enter('host')}
          >
            {busy === 'host' ? 'Starting…' : 'Start a session'}
          </button>
          <div className="flex items-center gap-3 text-xs text-(--text)">
            <hr className="flex-1 border-(--border)" />
            or join one
            <hr className="flex-1 border-(--border)" />
          </div>
          <label className="flex flex-col gap-1">
            <span className="text-xs text-(--text)">Session code</span>
            <input
              className="field font-mono"
              value={code}
              placeholder="Paste the code from your host"
              spellCheck={false}
              onChange={(e) => setCode(e.target.value)}
            />
          </label>
          <button className="btn" disabled={!name.trim() || !code.trim() || busy !== null}>
            {busy === 'join' ? 'Joining…' : 'Join'}
          </button>
          <p className="text-xs text-(--text)">
            When the host records, your microphone and camera are recorded on this computer and sent
            to them.
          </p>
          {error && <p className="text-sm text-red-500">{error}</p>}
          <SaveStatus snapshot={snapshot} />
          {snapshot.files.length > 0 && (
            <div className="border-t border-(--border) pt-4">
              <h2 className="text-base!">Last session</h2>
              <FileList
                snapshot={snapshot}
                hosting={snapshot.hosted}
                onError={setError}
              />
            </div>
          )}
        </form>
      </div>
    </main>
  )
}
