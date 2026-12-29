import { Check, Copy, Crown, Files, Mic, MicOff, PhoneOff, Settings } from 'lucide-react'
import { useEffect, useState } from 'react'
import type { Devices } from '../hooks/useDevices'
import { loudness, ME, studio, type Person, type RecordedFile, type Session, type Snapshot } from '../lib/studio'
import { DevicePicker } from './DevicePicker'
import { FileList } from './FileList'
import { Picture } from './Picture'
import { SaveStatus } from './SaveStatus'
import { VuMeter } from './VuMeter'

function InviteCode({ code, prominent = false }: { code: string; prominent?: boolean }) {
  const [copied, setCopied] = useState(false)
  useEffect(() => {
    if (!copied) return
    const t = setTimeout(() => setCopied(false), 1500)
    return () => clearTimeout(t)
  }, [copied])
  return (
    <div className="flex items-center gap-2 min-w-0">
      <code className={`truncate select-all ${prominent ? 'max-w-48 sm:max-w-md' : 'max-w-40 hidden sm:block'}`} title={code}>
        {code}
      </code>
      <button
        className={`btn ${prominent ? 'btn-primary' : ''}`}
        onClick={() => navigator.clipboard.writeText(code).then(() => setCopied(true))}
      >
        {copied ? <Check size={16} /> : <Copy size={16} />}
        {copied ? 'Copied' : 'Copy code'}
      </button>
    </div>
  )
}

function initials(name: string) {
  const words = name.trim().split(/\s+/)
  return words
    .slice(0, 2)
    .map((w) => [...w][0] ?? '')
    .join('')
    .toUpperCase()
}

/** Bars out of three, and the numbers behind them. */
function LinkBars({ person }: { person: Person }) {
  const { rtt_ms, loss, relayed } = person
  const bars = rtt_ms > 350 || loss > 0.1 ? 1 : rtt_ms > 150 || loss > 0.03 ? 2 : 3
  const title = `${rtt_ms} ms, ${(loss * 100).toFixed(1)}% lost, ${relayed ? 'via relay' : 'direct'}`
  return (
    <span className="flex items-end gap-px" title={title} aria-label={`Connection: ${title}`}>
      {[1, 2, 3].map((i) => (
        <span
          key={i}
          className="w-1 rounded-sm"
          style={{ height: 2 + i * 3, background: i <= bars ? (bars > 1 ? '#22c55e' : '#f59e0b') : '#ffffff40' }}
        />
      ))}
    </span>
  )
}

interface TileProps {
  id: string
  name: string
  level: number
  muted: boolean
  cameraOn: boolean
  recording: boolean
  mirrored?: boolean
  person?: Person
  className?: string
}

function Tile({ id, name, level, muted, cameraOn, recording, mirrored, person, className = '' }: TileProps) {
  const away = person !== undefined && !person.connected
  const talking = !muted && loudness(level) > 0.4
  const mic = person?.devices.find((d) => d.kind === 'audio')?.name
  return (
    <div className={`tile tile-cell ${talking ? 'tile-talking' : ''} ${className}`}>
      {cameraOn && !away ? (
        <Picture id={id} mirrored={mirrored} />
      ) : (
        <div className="w-20 h-20 rounded-full flex items-center justify-center text-2xl font-semibold bg-(--accent-bg) text-(--accent)">
          {initials(name)}
        </div>
      )}
      {away && (
        <div className="absolute inset-0 flex items-end justify-center pb-16 text-sm text-white/80">
          Reconnecting…
        </div>
      )}
      {recording && (
        <div className="badge left-3 top-3 text-xs font-medium">
          <span className="w-2 h-2 rounded-full bg-red-500 animate-pulse" /> Recording
        </div>
      )}
      <div className="badge left-3 bottom-3 text-sm" title={mic}>
        {muted && <MicOff size={14} className="text-red-400" aria-label="Muted" />}
        {person?.is_host && <Crown size={14} aria-label="Host" />}
        <span className="truncate max-w-48">{person ? name : `${name} (you)`}</span>
        {person && !away && <LinkBars person={person} />}
      </div>
      <div className="badge right-3 bottom-3">
        <VuMeter level={muted ? 0 : level} />
      </div>
    </div>
  )
}

function Elapsed() {
  const [start] = useState(() => Date.now())
  const [now, setNow] = useState(start)
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 500)
    return () => clearInterval(t)
  }, [])
  const s = Math.floor((now - start) / 1000)
  const two = (n: number) => String(n).padStart(2, '0')
  return (
    <span className="tabular-nums">
      {two(Math.floor(s / 3600))}:{two(Math.floor(s / 60) % 60)}:{two(s % 60)}
    </span>
  )
}

/** Guests whose recording hasn't fully reached this host. */
function unfinished(files: RecordedFile[]): string[] {
  return [...new Set(files.filter((f) => !f.mine && f.state !== 'done').map((f) => f.person))]
}

export function Room({
  snapshot,
  session,
  devices,
}: {
  snapshot: Snapshot
  session: Session
  devices: Devices
}) {
  const [settings, setSettings] = useState(false)
  const [showFiles, setShowFiles] = useState(true)
  const [confirming, setConfirming] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const { hosting, people, muted } = session
  const { recording } = snapshot
  const waitingFor = hosting ? unfinished(snapshot.files) : []
  const hasFiles = snapshot.files.length > 0

  const act = async (action: Promise<void>) => {
    setBusy(true)
    setError(null)
    try {
      await action
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }
  const leave = () => {
    // Ending it now would cut off files still on their way.
    if (hosting && (recording || waitingFor.length > 0) && !confirming) setConfirming(true)
    else act(studio.leave())
  }

  const count = people.length + 1
  const columns =
    count === 1
      ? ''
      : count === 2
        ? 'landscape:grid-cols-2'
        : count <= 4
          ? 'grid-cols-2'
          : 'grid-cols-2 lg:grid-cols-3'
  // The last tile takes whatever is left of its row.
  const last =
    count < 3
      ? ''
      : `${count % 2 ? 'col-span-2' : ''} ${
          count <= 4 ? '' : ['lg:col-span-1', 'lg:col-span-3', 'lg:col-span-2'][count % 3]
        }`
  return (
    <>
      <header
        className="flex items-center justify-between gap-3 px-3 sm:px-5 h-14 border-b border-(--border)"
        data-tauri-drag-region
      >
        <span className="font-medium text-(--text-h) truncate">
          {hosting ? 'Your session' : `${people.find((p) => p.is_host)?.name ?? 'Session'}`}
        </span>
        {recording && (
          <span className="flex items-center gap-2 text-red-500 font-medium">
            <span className="w-2.5 h-2.5 rounded-full bg-red-500 animate-pulse" /> <Elapsed />
          </span>
        )}
        {count > 1 ? <InviteCode code={session.code} /> : <span />}
      </header>

      <div className="flex-1 min-h-0 flex flex-col lg:flex-row">
        <main className="flex-1 min-w-0 min-h-0 flex flex-col items-center gap-3 p-3 overflow-auto">
          {session.over && (
            <p className="text-(--text-h)">The host ended the session.</p>
          )}
          <div
            className={`grid auto-rows-fr flex-1 gap-3 w-full ${columns}`}
          >
            {people.map((p) => (
              <Tile
                key={p.id}
                id={p.id}
                name={p.name}
                level={p.level}
                muted={p.muted}
                cameraOn={p.camera_on}
                recording={p.recording}
                person={p}
              />
            ))}
            <Tile
              id={ME}
              name={session.name}
              level={snapshot.level}
              muted={muted}
              cameraOn={snapshot.camera_on}
              recording={recording}
              mirrored={devices.facingMe}
              className={last}
            />
          </div>
          {count === 1 && !session.over && (
            <div className="flex flex-col items-center gap-3">
              <p>{hosting ? 'Send this code to your guests.' : 'Connecting to the host…'}</p>
              {hosting && <InviteCode code={session.code} prominent />}
            </div>
          )}
          {settings && (
            <div className="w-full max-w-3xl">
              <DevicePicker devices={devices} snapshot={snapshot} />
            </div>
          )}
        </main>
        {hasFiles && showFiles && (
          <aside
            className="shrink-0 overflow-auto p-4 max-h-[45%] border-t lg:max-h-none lg:w-80 lg:border-t-0 lg:border-l border-(--border)"
            aria-label="Files"
          >
            <FileList snapshot={snapshot} hosting={hosting} onError={setError} />
          </aside>
        )}
      </div>

      <footer className="flex flex-col md:grid md:grid-cols-[1fr_auto_1fr] items-center gap-3 px-3 sm:px-5 py-3 border-t border-(--border)">
        <div>
          <SaveStatus snapshot={snapshot} />
          {!recording && waitingFor.length > 0 && (
            <p className="text-sm text-amber-500 text-left">
              Still receiving files from {waitingFor.join(', ')}.
            </p>
          )}
          {error && <p className="text-sm text-red-500 text-left">{error}</p>}
        </div>
        <div className="flex flex-wrap justify-center items-center gap-2">
          <button
            className={`btn ${muted ? 'btn-danger' : ''}`}
            onClick={() => act(studio.mute(!muted))}
            title="Mutes you on the call. Recording isn't affected."
          >
            {muted ? <MicOff size={18} /> : <Mic size={18} />}
            {muted ? 'Unmute' : 'Mute'}
          </button>
          {hosting ? (
            <button
              className={`btn ${recording ? 'btn-danger' : 'btn-primary'}`}
              disabled={busy}
              onClick={() => act(studio.record(!recording))}
            >
              <span className={`w-3 h-3 bg-current ${recording ? 'rounded-xs' : 'rounded-full'}`} />
              {recording ? 'Stop recording' : 'Record everyone'}
            </button>
          ) : (
            recording &&
            // With the host gone, nobody else can stop it.
            !people.some((p) => p.is_host && p.connected) && (
              <button className="btn btn-danger" disabled={busy} onClick={() => act(studio.record(false))}>
                Stop recording
              </button>
            )
          )}
          {hasFiles && (
            <button className="btn" aria-pressed={showFiles} onClick={() => setShowFiles(!showFiles)}>
              <Files size={18} /> Files
            </button>
          )}
          <button
            className="btn"
            aria-label="Devices"
            aria-pressed={settings}
            onClick={() => setSettings(!settings)}
          >
            <Settings size={18} />
          </button>
        </div>
        <div className="flex flex-wrap items-center justify-center md:justify-end gap-2">
          {confirming && (
            <>
              <span className="text-sm text-(--text)">
                {recording
                  ? 'This stops the recording before guests finish sending.'
                  : `Files from ${waitingFor.join(', ')} are incomplete.`}
              </span>
              <button className="btn" onClick={() => setConfirming(false)}>
                Stay
              </button>
            </>
          )}
          <button className="btn btn-danger" disabled={busy} onClick={leave}>
            <PhoneOff size={18} />
            {confirming ? 'End anyway' : hosting ? 'End session' : 'Leave'}
          </button>
        </div>
      </footer>
    </>
  )
}
