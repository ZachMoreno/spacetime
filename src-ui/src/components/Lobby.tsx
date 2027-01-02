import { Settings as SettingsIcon } from 'lucide-react'
import { useState } from 'react'
import type { Account } from '../lib/account'
import type { Updates } from '../lib/updates'
import type { Devices } from '../hooks/useDevices'
import { ME, studio, type Session, type Snapshot } from '../lib/studio'
import { DeviceControls, DeviceProblems } from './DeviceControls'
import { Devices as YourDevices } from './Devices'
import { Friends } from './Friends'
import { PastSessions } from './PastSessions'
import { Picture } from './Picture'
import { SaveStatus } from './SaveStatus'
import { Settings } from './Settings'
import { VoiceBars } from './VoiceBars'
import { VuMeter } from './VuMeter'
import { Waiting } from './Waiting'
import { YourPage } from './YourPage'

function Or({ children }: { children: string }) {
  return (
    <div className="flex items-center gap-3 text-xs text-(--text)">
      <hr className="flex-1 border-(--border)" />
      {children}
      <hr className="flex-1 border-(--border)" />
    </div>
  )
}

export function Lobby({ snapshot, account, updates, waiting, devices, onReopened }: {
  snapshot: Snapshot
  account: Account | null
  updates: Updates | null
  /** The session we've asked to join. */
  waiting: Session | null
  devices: Devices
  /** A past session's files are in the snapshot now. */
  onReopened: () => void
}) {
  const [name, setName] = useState(() => localStorage.getItem('name') ?? '')
  const [code, setCode] = useState('')
  const [busy, setBusy] = useState<'host' | 'join' | null>(null)
  const [error, setError] = useState<string | null>(null)

  const [panel, setPanel] = useState<'devices' | 'friends' | 'page' | null>(null)
  const [settings, setSettings] = useState(false)
  const online = account?.friends.filter((f) => f.online).length ?? 0

  const level = snapshot.muted ? 0 : snapshot.level

  const enter = async (how: 'host' | 'join') => {
    setBusy(how)
    setError(null)
    try {
      if (how === 'host') await studio.host(name)
      else await studio.join(name, code)
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(null)
    }
  }

  if (panel === 'page' && account?.current && !waiting) return (
    <YourPage account={account} name={name} onClose={() => setPanel('friends')} />
  )

  return (
    <main className="flex-1 min-h-0 overflow-auto p-3" data-tauri-drag-region>
      <div className="flex flex-col lg:flex-row gap-6 min-h-full lg:h-full">
        <section className="flex flex-col gap-3 flex-1 min-w-0">
          <div className="tile tile-cell tile-preview">
            {snapshot.camera_on ? (
              <Picture id={ME} mirrored={devices.facingMe} />
            ) : (
              <VoiceBars level={level} />
            )}
            {snapshot.camera_on && (
              <div className="badge right-3 bottom-3 px-3! rounded-(--round)!">
                <VuMeter level={level} />
              </div>
            )}
          </div>
          <div className="controls self-center" role="toolbar" aria-label="Devices">
            <DeviceControls devices={devices} snapshot={snapshot} />
          </div>
          <DeviceProblems devices={devices} snapshot={snapshot} />
        </section>

        {waiting ? <Waiting session={waiting} /> : panel === 'devices' && account ? (
          <YourDevices view={account} cameraOn={snapshot.camera_on} onClose={() => setPanel(null)} />
        ) : panel === 'friends' && account ? (
          <Friends
            view={account}
            name={name}
            cameraOn={snapshot.camera_on}
            onDevices={() => setPanel('devices')}
            onPage={() => setPanel('page')}
            onClose={() => setPanel(null)}
          />
        ) : <form
          className="flex flex-col gap-4 w-full max-w-md mx-auto pb-3 lg:w-80 lg:shrink-0 lg:my-auto lg:px-3 text-left"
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
              onChange={(e) => {
                setName(e.target.value)
                localStorage.setItem('name', e.target.value.trim())
              }}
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
          <Or>or join one</Or>
          <label className="flex flex-col gap-1">
            <span className="text-xs text-(--text)">Invite code</span>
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
            When the host records, your microphone and camera are recorded on this device and sent
            to them.
          </p>
          {error && <p className="text-sm text-red-500">{error}</p>}
          <div className="flex flex-col gap-1" aria-live="polite">
            <SaveStatus snapshot={snapshot} />
          </div>
          <Or>or edit a past one</Or>
          <PastSessions onReopened={onReopened} />
          <div className="flex gap-2">
            <button type="button" className="btn flex-1" disabled={!account} onClick={() => setPanel('friends')}>
              Friends
              {account && account.asks.length > 0 ? (
                <span className="font-normal tabular-nums text-(--accent)">
                  {account.asks.length} {account.asks.length === 1 ? 'request' : 'requests'}
                </span>
              ) : online > 0 && <span className="font-normal tabular-nums text-(--text)">{online} online</span>}
            </button>
            <button type="button" className="btn flex-1" disabled={!account} onClick={() => setPanel('devices')}>
              Your devices
              {account?.current && <span className="font-normal tabular-nums text-(--text)">{account.devices.length}</span>}
            </button>
          </div>
          <div className="flex items-center justify-between text-xs">
            <span>{updates && `Spacetime ${updates.current}`}</span>
            <button type="button" className="tool -mr-2 flex items-center gap-1.5" onClick={() => setSettings(true)}>
              <SettingsIcon size={14} aria-hidden />
              Settings
            </button>
          </div>
        </form>}
      </div>
      {settings && <Settings view={updates} onClose={() => setSettings(false)} />}
    </main>
  )
}
