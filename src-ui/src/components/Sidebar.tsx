import { ListVideo, MessageCircle, X } from 'lucide-react'
import { useState } from 'react'
import { useChat } from '../hooks/useChat'
import type { Session, Snapshot } from '../lib/studio'
import { Chat } from './Chat'
import { FileList } from './FileList'
import { Invite } from './Invite'
import { Leave } from './Leave'
import { PillTabs } from './PillTabs'
import { Rail } from './Rail'

type Panel = 'recordings' | 'chat'

/** Where focusing a text field brings up a keyboard. */
const onTouch = () => window.matchMedia('(hover: none)').matches

/** The rail at the window's edge, and the recordings and chat it opens. */
export function Sidebar({
  snapshot,
  session,
  editing,
  onEdit,
}: {
  snapshot: Snapshot
  session: Session
  /** Which recording is open in the editor. */
  editing: number | null
  onEdit: (take: number) => void
}) {
  const { files, hosted, saved } = snapshot
  const [open, setOpen] = useState(false)
  const [panel, setPanel] = useState<Panel>('recordings')
  const [error, setError] = useState<string | null>(null)
  const recording = files.some((f) => f.state === 'recording')
  const sending = files.some((f) => f.state === 'sending')
  const busy = recording ? 'Recording' : sending ? 'Sending' : null

  const messages = useChat(session.chat_revision)
  const heard = messages.filter((m) => !m.mine).length
  const [read, setRead] = useState(0)
  if (open && panel === 'chat' && read !== heard) setRead(heard)
  const unread = Math.max(0, heard - read)

  const show = (which: Panel) => {
    setPanel(which)
    setOpen(true)
  }
  const count = unread > 0 && (
    <span className="unread">
      {unread > 99 ? '99+' : unread}
      <span className="sr-only"> unread</span>
    </span>
  )
  const dot = busy && (
    <span
      className={`shrink-0 w-2 h-2 rounded-full animate-pulse ${recording ? 'bg-red-500' : 'bg-green-500'}`}
      title={busy}
      aria-hidden
    />
  )

  if (!open) {
    return (
      <div className="flex flex-col justify-center shrink-0 pr-3" data-tauri-drag-region>
        <Rail label="Session">
          <Invite code={session.code} />
          <button
            className="rail-btn"
            aria-label="Recordings"
            aria-expanded={false}
            title={busy ? `Recordings (${busy.toLowerCase()})` : 'Recordings'}
            onClick={() => show('recordings')}
          >
            <ListVideo size={18} />
            {dot && <span className="absolute right-1.5 top-1.5 flex">{dot}</span>}
          </button>
          <button
            className="rail-btn"
            aria-label={unread ? `Chat, ${unread} unread` : 'Chat'}
            aria-expanded={false}
            title="Chat"
            onClick={() => show('chat')}
          >
            <MessageCircle size={18} />
            {count && <span className="absolute right-0 top-0.5 flex">{count}</span>}
          </button>
          <Leave snapshot={snapshot} session={session} />
        </Rail>
      </div>
    )
  }
  return (
    // On a phone there isn't room beside the videos, so it covers them.
    <aside
      className="shrink-0 w-80 max-w-1/2 flex flex-col border-l border-(--border) bg-(--bg) max-sm:absolute max-sm:inset-y-0 max-sm:right-0 max-sm:z-30 max-sm:max-w-[90%] max-sm:shadow-(--shadow)"
      aria-label="Recordings and chat"
    >
      <div className="flex items-center gap-1 shrink-0 h-14 pl-3 pr-2" data-tauri-drag-region>
        <PillTabs
          label="Recordings and chat"
          chosen={panel}
          onChoose={setPanel}
          tabs={[
            { id: 'recordings', label: 'Recordings', extra: dot },
            { id: 'chat', label: 'Chat', extra: count },
          ]}
        />
        <button className="p-2 cursor-pointer" aria-label="Close the sidebar" title="Close" onClick={() => setOpen(false)}>
          <X size={18} />
        </button>
      </div>
      <div className="flex-1 min-h-0 overflow-clip">
        <div
          className="panels"
          style={{ transform: panel === 'chat' ? 'translateX(-50%)' : undefined }}
          onTransitionEnd={(e) => {
            // Any sooner, and the browser would scroll to it by itself.
            if (e.target !== e.currentTarget || panel !== 'chat' || onTouch()) return
            e.currentTarget.querySelector('textarea')?.focus({ preventScroll: true })
          }}
        >
          <section id="panel-recordings" role="tabpanel" aria-labelledby="tab-recordings" inert={panel !== 'recordings'}>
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
                editing={editing}
                onEdit={onEdit}
              />
            </div>
            {saved && saved.tracks > 0 && (
              <p className="shrink-0 px-4 py-3 text-xs text-left">
                Saved in <span className="font-mono break-all select-text">{saved.folder}</span>
              </p>
            )}
          </section>
          <section id="panel-chat" role="tabpanel" aria-labelledby="tab-chat" inert={panel !== 'chat'}>
            <Chat messages={messages} session={session} autoFocus={panel === 'chat' && !onTouch()} />
          </section>
        </div>
      </div>
    </aside>
  )
}
