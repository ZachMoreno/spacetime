import { Crown, MicOff } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import type { Devices } from '../hooks/useDevices'
import { clock, initials, isPlaying, ME, studio, unfinished, type Link, type Person, type Session, type Snapshot } from '../lib/studio'
import { Avatar } from './Avatar'
import { DeviceControls, DeviceProblems } from './DeviceControls'
import { Leave } from './Leave'
import { Picture } from './Picture'
import { Player } from './Player'
import { SaveStatus } from './SaveStatus'
import { VoiceBars } from './VoiceBars'
import { VuMeter } from './VuMeter'

/** Bars out of three, and the numbers behind them. */
function LinkBars({ link, mine = false }: { link: Link; mine?: boolean }) {
  const { rtt_ms, loss, relayed } = link
  const bars = rtt_ms > 350 || loss > 0.1 ? 1 : rtt_ms > 150 || loss > 0.03 ? 2 : 3
  const title = `${rtt_ms} ms, ${(loss * 100).toFixed(1)}% ${mine ? 'of what you send ' : ''}lost, ${relayed ? 'via relay' : 'direct'}`
  return (
    <span className="flex items-end gap-0.5" title={title} aria-label={`${mine ? 'Your connection' : 'Connection'}: ${title}`}>
      {[1, 2, 3].map((i) => (
        <span
          key={i}
          className="w-[3.3px] rounded-full"
          style={{ height: 2 + i * 3, background: i <= bars ? (bars > 1 ? '#dfe9ee' : '#f59e0b') : '#ffffff40' }}
        />
      ))}
    </span>
  )
}

/** Click to change it. */
function OwnName({ name }: { name: string }) {
  const [draft, setDraft] = useState<string | null>(null)
  const save = () => {
    const next = draft?.trim()
    setDraft(null)
    if (!next || next === name) return
    studio.rename(next).then(
      () => localStorage.setItem('name', next),
      (e) => console.error('renaming', e),
    )
  }
  if (draft === null) {
    return (
      <button
        className="truncate max-w-48 cursor-pointer"
        aria-label="Change your name"
        title="Change your name"
        onClick={() => setDraft(name)}
      >
        {name}
      </button>
    )
  }
  return (
    <input
      autoFocus
      className="min-w-0 bg-transparent outline-none"
      aria-label="Your name"
      value={draft}
      size={Math.max(6, draft.length)}
      maxLength={48}
      onFocus={(e) => e.target.select()}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={save}
      onKeyDown={(e) => {
        if (e.key === 'Enter') save()
        else if (e.key === 'Escape') setDraft(null)
      }}
    />
  )
}

interface TileProps {
  id: string
  name: string
  level: number
  muted: boolean
  cameraOn: boolean
  recording: boolean
  /** Show how long it has been recording. */
  timed?: boolean
  mirrored?: boolean
  person?: Person
  /** Your own connection, on your own tile. */
  link?: Link | null
  className?: string
}

function Tile({ id, name, level, muted, cameraOn, recording, timed, mirrored, person, link, className = '' }: TileProps) {
  const away = person !== undefined && !person.connected
  const mic = person?.devices.find((d) => d.kind === 'audio')?.name
  return (
    <div
      className={`tile tile-cell ${className}`}
      style={{ viewTransitionName: `person-${id}` }}
    >
      {away ? (
        <div className="w-20 h-20 rounded-full flex items-center justify-center text-2xl font-semibold bg-(--accent-bg) text-(--accent)">
          {initials(name)}
        </div>
      ) : cameraOn ? (
        <Picture id={id} mirrored={mirrored} />
      ) : (
        <VoiceBars level={muted ? 0 : level} />
      )}
      {away && (
        <div className="absolute inset-0 flex items-end justify-center pb-16 text-sm text-white/80">
          Reconnecting…
        </div>
      )}
      <div className="hud-frame" aria-hidden />
      {/* At the top, as the controls are over the bottom and the right. */}
      <div className="hud absolute left-3 top-3 max-w-[calc(100%-24px)] flex flex-wrap gap-1.5">
        <div className="hud-tag" title={mic}>
          <span className="min-w-0 font-sans text-sm tracking-normal">
            {muted && <MicOff size={13} className="shrink-0 text-red-400" aria-label="Muted" />}
            {person?.is_host && <Crown size={13} className="shrink-0" aria-label="Host" />}
            {person ? <span className="truncate max-w-48">{name}</span> : <OwnName name={name} />}
          </span>
          {person && !away && <span><LinkBars link={person} /></span>}
          {!person && link && <span><LinkBars link={link} mine /></span>}
          {(cameraOn || away) && (
            // A narrow tile only has room for the name.
            <span className="hidden! @3xs:flex!">
              <VuMeter level={muted ? 0 : level} />
            </span>
          )}
        </div>
        {recording && (
          <div className="hud-tag" data-live>
            <span aria-label="Recording">
              <span className="size-2 rounded-full bg-red-500 animate-pulse" />
              REC
              {timed && <Elapsed />}
            </span>
          </div>
        )}
      </div>
    </div>
  )
}

/** Time since this appeared. */
function Elapsed() {
  const [start] = useState(() => Date.now())
  const [now, setNow] = useState(start)
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 500)
    return () => clearInterval(t)
  }, [])
  return <span className="tabular-nums">{clock((now - start) / 1000)}</span>
}

/** Everyone on the call, small and out of the way. */
function Crew({ snapshot, session, mirrored }: { snapshot: Snapshot; session: Session; mirrored: boolean }) {
  const { people, name } = session
  return (
    <ul className="flex -space-x-2" aria-label="On the call">
      {people.map((p) => (
        <li key={p.id} style={{ viewTransitionName: `person-${p.id}` }}>
          <Avatar
            name={p.name}
            picture={p.camera_on && p.connected ? p.id : null}
            level={p.level}
            muted={p.muted}
            away={!p.connected}
          />
        </li>
      ))}
      <li style={{ viewTransitionName: `person-${ME}` }}>
        <Avatar
          name={name}
          picture={snapshot.camera_on ? ME : null}
          mirrored={mirrored}
          level={snapshot.level}
          muted={snapshot.muted}
        />
      </li>
    </ul>
  )
}

export function Room({
  snapshot,
  session,
  devices,
  editor,
  aside,
}: {
  snapshot: Snapshot
  session: Session
  devices: Devices
  /** Takes the place of the call, which goes on in a row of avatars. */
  editor: ReactNode
  /** The panels are open, so there's no rail to leave below. */
  aside: boolean
}) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const { hosting, people } = session
  const { muted, recording, playback } = snapshot
  const playing = isPlaying(playback)
  /** The controls are on top of everyone, rather than below. */
  const over = !playing && !editor
  const waitingFor = hosting ? unfinished(snapshot.files) : []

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
      <div className="flex-1 min-h-0 flex">
        {editor && (
          <div className="flex-1 min-w-0 min-h-0 flex flex-col">
            <div className="shrink-0 flex justify-center pt-3" data-tauri-drag-region>
              <Crew snapshot={snapshot} session={session} mirrored={devices.facingMe} />
            </div>
            {editor}
          </div>
        )}
        {playing && (
          <Player
            playback={playback}
            file={snapshot.files.find((f) => f.file === playback.file)}
            className="flex-1 min-w-0 min-h-0"
          />
        )}
        <main className={`${playing || editor ? 'hidden' : 'flex'} flex-1 min-w-0 min-h-0 flex-col items-center gap-3 p-3 overflow-auto`} data-tauri-drag-region>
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
              // The host's is on the stop button.
              timed={!hosting}
              mirrored={devices.facingMe}
              link={session.link}
              className={last}
            />
          </div>
        </main>
      </div>

      <footer
        className={`flex flex-col items-center gap-2 ${over ? 'hud absolute inset-x-6 bottom-6 z-20 pointer-events-none *:pointer-events-auto' : 'shrink-0 px-3 pb-3'}`}
        data-tauri-drag-region={over ? undefined : true}
      >
        <div className={`flex flex-col items-center gap-2 ${over ? 'max-w-full has-[p]:px-4 has-[p]:py-2.5 rounded-(--corner-lg) bg-(--bg) shadow-(--shadow) *:text-white!' : ''}`} aria-live="polite">
          <DeviceProblems devices={devices} snapshot={snapshot} />
          <SaveStatus snapshot={snapshot} />
          {!recording && waitingFor.length > 0 && (
            <p className="text-sm text-amber-500">Still receiving files from {waitingFor.join(', ')}.</p>
          )}
          {error && <p className="text-sm text-red-500">{error}</p>}
        </div>
        {/* In the middle, whatever is beside it. */}
        <div className="grid grid-cols-[1fr_minmax(0,auto)_1fr] items-end gap-2 w-full pointer-events-none! *:pointer-events-auto">
          <span />
          <div className="controls" role="toolbar" aria-label="Call controls">
            <div className={`joined ${over ? 'over-pictures' : ''}`}>
              <DeviceControls devices={devices} snapshot={snapshot} />
            </div>
            {hosting ? (
              <button
                className={`btn h-10 ${recording ? 'btn-danger' : 'btn-rec'}`}
                aria-label={recording ? 'Stop recording' : 'Record everyone'}
                title={recording ? 'Stop recording' : 'Record everyone'}
                disabled={busy}
                onClick={() => act(studio.record(!recording))}
              >
                <span className={`w-3 h-3 ${recording ? 'rounded-xs bg-current' : 'rounded-full bg-red-600'}`} />
                {recording ? 'Stop' : 'Rec'}
                {recording && <Elapsed />}
              </button>
            ) : (
              recording &&
              // With the host gone, nobody else can stop it.
              !people.some((p) => p.is_host && p.connected) && (
                <button className="btn btn-danger h-10" aria-label="Stop recording" disabled={busy} onClick={() => act(studio.record(false))}>
                  Stop
                </button>
              )
            )}
          </div>
          {aside && (
            // On a phone the panels cover this, and have their own.
            <div className={`controls justify-self-end max-sm:hidden ${over ? 'over-pictures' : ''}`}>
              <Leave snapshot={snapshot} session={session} place="row" />
            </div>
          )}
        </div>
      </footer>
    </>
  )
}
