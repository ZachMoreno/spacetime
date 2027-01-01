import { useEffect, useState } from 'react'
import { Calls } from './components/Calls'
import { Editor } from './components/Editor'
import { FileList } from './components/FileList'
import { Mark } from './components/Mark'
import { Lobby } from './components/Lobby'
import { Room } from './components/Room'
import { Sidebar } from './components/Sidebar'
import { UploadBanner } from './components/SaveStatus'
import { UpdateToast } from './components/UpdateToast'
import { useAccount } from './hooks/useAccount'
import { useDevices } from './hooks/useDevices'
import { useStudio } from './hooks/useStudio'
import { useUpdates } from './hooks/useUpdates'
import { smoothly } from './lib/smoothly'
import { isPlaying, type Snapshot } from './lib/studio'

/** Long enough to see the logo move as the app opens, however soon the studio is up. */
function useGreeted() {
  const [greeted, setGreeted] = useState(() => matchMedia('(prefers-reduced-motion: reduce)').matches)
  useEffect(() => {
    if (greeted) return
    const timer = setTimeout(() => {
      setGreeted(true)
      // Not `smoothly`, which would wait for as long as the window is out of sight.
      document.getElementById('root')?.animate([{ opacity: 0 }, { opacity: 1 }], 300)
    }, 1600)
    return () => clearTimeout(timer)
  }, [greeted])
  return greeted
}

/** What there is of a session that's over, beside the editor. */
function Shelf({ snapshot, editing, onEdit }: {
  snapshot: Snapshot
  editing: number | null
  onEdit: (take: number) => void
}) {
  const [error, setError] = useState<string | null>(null)
  return (
    <aside
      className="shrink-0 w-80 max-w-1/2 overflow-auto border-l border-(--border) p-4 flex flex-col gap-3 text-left max-sm:hidden"
      aria-label="Recordings"
    >
      {error && <p className="text-sm text-red-500">{error}</p>}
      <FileList
        snapshot={snapshot}
        hosting
        onError={setError}
        onPlay={() => setError(null)}
        editing={editing}
        onEdit={onEdit}
      />
    </aside>
  )
}

/** On a phone, where the shelf doesn't fit, which recording to edit. */
function Takes({ snapshot, editing, onEdit }: {
  snapshot: Snapshot
  editing: number | null
  onEdit: (take: number) => void
}) {
  const takes = [...new Set(snapshot.files.map((f) => f.take))].sort((a, b) => a - b)
  if (takes.length < 2) return null
  return (
    <nav className="sm:hidden shrink-0 flex gap-1 overflow-auto px-3 pt-3" aria-label="Recordings">
      {takes.map((take) => (
        <button
          key={take}
          className={`tool ${take === editing ? 'bg-(--accent-bg)' : ''}`}
          aria-current={take === editing}
          onClick={() => onEdit(take)}
        >
          Recording {take}
        </button>
      ))}
    </nav>
  )
}

export default function App() {
  const snapshot = useStudio()
  const account = useAccount()
  const updates = useUpdates()
  const devices = useDevices(snapshot !== null)
  const [editing, setEditing] = useState<number | null>(null)
  /** The panels beside the call, which take the place of its rail. */
  const [aside, setAside] = useState(false)
  const greeted = useGreeted()
  if (!snapshot || !greeted) return (
    <main className="flex-1 min-h-0 flex flex-col items-center justify-center gap-2 p-6" role="status">
      <Mark className="size-64 mb-2 text-(--text-h)" />
      <p className="text-lg font-semibold text-(--text-h)">Spacetime</p>
    </main>
  )
  // Until they're let in, guests stay in the green room.
  const inside = snapshot.session?.entry.at === 'inside'
  const session = inside ? snapshot.session : null
  if (!session && aside) setAside(false)
  // Recording would pick up what's played, and there's nothing to edit in a
  // session that has only just begun.
  const open = !snapshot.recording && snapshot.hosted && snapshot.files.some((f) => f.take === editing)
  const edit = (take: number | null) => smoothly(() => setEditing(take))
  const editor = editing !== null && open && (
    <Editor key={editing} take={editing} playback={snapshot.playback} onClose={() => edit(null)} />
  )
  return (
    <>
      {account && <Calls view={account} busy={snapshot.session !== null} />}
      <UploadBanner snapshot={snapshot} />
      <div className="relative flex-1 min-h-0 flex">
        <div className="@container relative flex-1 min-w-0 flex flex-col">
          {session ? (
            <Room snapshot={snapshot} session={session} devices={devices} editor={editor} aside={aside} />
          ) : (
            (editor && (
              <>
                <Takes snapshot={snapshot} editing={editing} onEdit={edit} />
                {editor}
              </>
            )) || <Lobby snapshot={snapshot} account={account} updates={updates} waiting={snapshot.session} devices={devices} onReopened={() => edit(1)} />
          )}
        </div>
        {!session && editor && <Shelf snapshot={snapshot} editing={editing} onEdit={edit} />}
        {session && <Sidebar snapshot={snapshot} account={account} session={session} editing={open ? editing : null} over={!editor && !isPlaying(snapshot.playback)} open={aside} onOpen={setAside} onEdit={edit} />}
      </div>
      {updates && !snapshot.session && !snapshot.uploading && !editor && <UpdateToast view={updates} />}
    </>
  )
}
