import { ListVideo, X } from 'lucide-react'
import { useState } from 'react'
import type { Session, Snapshot } from '../lib/studio'
import { FileList } from './FileList'
import { Invite } from './Invite'
import { Leave } from './Leave'

/** The rail at the window's edge, and the recordings it opens. */
export function Sidebar({ snapshot, session }: { snapshot: Snapshot; session: Session }) {
  const { files, hosted, saved } = snapshot
  const [open, setOpen] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const recording = files.some((f) => f.state === 'recording')
  const sending = files.some((f) => f.state === 'sending')
  const busy = recording ? 'Recording' : sending ? 'Sending' : null

  return (
    <>
      {!open && (
        <div className="flex flex-col justify-center shrink-0 pr-3" data-tauri-drag-region>
          <div className="rail" role="toolbar" aria-orientation="vertical" aria-label="Session">
            <Invite
              code={session.code}
              prominent={session.hosting && session.people.length === 0}
            />
            <button
              className="btn relative w-10 h-10 p-0!"
              aria-label="Recordings"
              aria-expanded={false}
              title={busy ? `Recordings (${busy.toLowerCase()})` : 'Recordings'}
              onClick={() => setOpen(true)}
            >
              <ListVideo size={18} />
              {busy && (
                <span
                  className={`absolute right-0 top-0 w-2.5 h-2.5 rounded-full animate-pulse ${recording ? 'bg-red-500' : 'bg-green-500'}`}
                  aria-hidden
                />
              )}
            </button>
            <Leave snapshot={snapshot} session={session} />
          </div>
        </div>
      )}
      {open && (
        <aside
          className="shrink-0 w-80 max-w-1/2 flex flex-col border-l border-(--border)"
          aria-label="Recordings"
        >
          <h2 className="flex items-center justify-between shrink-0 h-14 pl-4 pr-2 m-0! text-base!" data-tauri-drag-region>
            Recordings
            <button className="p-2 cursor-pointer" aria-label="Close the list" onClick={() => setOpen(false)}>
              <X size={18} />
            </button>
          </h2>
          <div className="flex-1 min-h-0 overflow-auto p-4 flex flex-col gap-3 text-left">
            {error && <p className="text-sm text-red-500">{error}</p>}
            {files.length === 0 && (
              <p className="text-sm">What you record in a session shows up here.</p>
            )}
            <FileList
              snapshot={snapshot}
              hosting={hosted}
              onError={setError}
              onPlay={() => setError(null)}
            />
          </div>
          {saved && saved.tracks > 0 && (
            <p className="shrink-0 px-4 py-3 text-xs text-left">
              Saved in <span className="font-mono break-all select-text">{saved.folder}</span>
            </p>
          )}
        </aside>
      )}
    </>
  )
}
