import { ListVideo, MessageCircle, UserPlus, X } from 'lucide-react'
import { useState } from 'react'
import { useChat } from '../hooks/useChat'
import type { Account } from '../lib/account'
import { describe, whoKnocks } from '../lib/knocks'
import type { Session, Snapshot } from '../lib/studio'
import { Chat } from './Chat'
import { FileList } from './FileList'
import { Invite } from './Invite'
import { Leave } from './Leave'
import { PillTabs } from './PillTabs'
import { Rail } from './Rail'

const PANELS = ['invite', 'recordings', 'chat'] as const
type Panel = (typeof PANELS)[number]

/** Where focusing a text field brings up a keyboard. */
const onTouch = () => window.matchMedia('(hover: none)').matches

/** The rail at the window's edge, and the panels it opens. */
export function Sidebar({
  snapshot,
  account,
  session,
  editing,
  over,
  open,
  onOpen,
  onEdit,
}: {
  snapshot: Snapshot
  account: Account | null
  session: Session
  /** Which recording is open in the editor. */
  editing: number | null
  /** The rail is on top of everyone, rather than beside them. */
  over: boolean
  open: boolean
  onOpen: (open: boolean) => void
  onEdit: (take: number) => void
}) {
  const { files, hosted, saved } = snapshot
  const waiting = session.knocks.length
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
    onOpen(true)
  }
  const count = unread > 0 && (
    <span className="unread">
      {unread > 99 ? '99+' : unread}
      <span className="sr-only"> unread</span>
    </span>
  )
  const atTheDoor = waiting > 0 && (
    <span className="unread">
      {waiting}
      <span className="sr-only"> waiting</span>
    </span>
  )
  // Said out loud whichever panel is open, if any.
  const announced = (
    <p className="sr-only" role="status">
      {waiting > 0 && `${session.knocks.map((k) => describe(whoKnocks(k, account?.friends ?? []))).join(', ')} would like to join`}
    </p>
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
      <div
        className={`flex flex-col items-center justify-center gap-2 ${over ? 'absolute right-6 inset-y-0 z-20 pointer-events-none *:pointer-events-auto' : 'shrink-0 pr-3'}`}
        data-tauri-drag-region={over ? undefined : true}
      >
        {announced}
        <Rail label="Session" className={over ? 'hud over-pictures' : ''}>
          <button
            className="rail-btn"
            aria-label={waiting ? `Invite, ${waiting} waiting to join` : 'Invite'}
            aria-expanded={false}
            title={waiting ? `${waiting} waiting to join` : 'Invite'}
            onClick={() => show('invite')}
          >
            <UserPlus size={18} />
            {atTheDoor && <span className="absolute right-0 top-0.5 flex">{atTheDoor}</span>}
          </button>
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
        </Rail>
        <Leave snapshot={snapshot} session={session} className={over ? 'hud over-pictures' : ''} />
      </div>
    )
  }
  return (
    // On a phone there isn't room beside the videos, so it covers them.
    <aside
      className="shrink-0 w-88 max-w-1/2 flex flex-col border-l border-(--border) bg-(--bg) max-sm:absolute max-sm:inset-y-0 max-sm:right-0 max-sm:z-30 max-sm:max-w-[90%] max-sm:shadow-(--shadow)"
      aria-label="Session"
    >
      {announced}
      <div className="flex items-center gap-1 shrink-0 h-14 pl-3 pr-2" data-tauri-drag-region>
        <PillTabs
          label="Session"
          chosen={panel}
          onChoose={setPanel}
          tabs={[
            { id: 'invite', label: 'Invite', extra: atTheDoor },
            { id: 'recordings', label: 'Recordings', extra: dot },
            { id: 'chat', label: 'Chat', extra: count },
          ]}
        />
        {/* Over the call on a phone, so there's no other way to leave. */}
        <Leave snapshot={snapshot} session={session} place="panel" className="sm:hidden" />
        <button className="p-2 cursor-pointer" aria-label="Close the sidebar" title="Close" onClick={() => onOpen(false)}>
          <X size={18} />
        </button>
      </div>
      <div className="flex-1 min-h-0 overflow-clip">
        <div
          className="panels"
          style={{ transform: `translateX(${(-100 / PANELS.length) * PANELS.indexOf(panel)}%)` }}
          onTransitionEnd={(e) => {
            // Any sooner, and the browser would scroll to it by itself.
            if (e.target !== e.currentTarget || panel !== 'chat' || onTouch()) return
            e.currentTarget.querySelector('textarea')?.focus({ preventScroll: true })
          }}
        >
          <section id="panel-invite" role="tabpanel" aria-labelledby="tab-invite" inert={panel !== 'invite'}>
            <Invite session={session} account={account} />
          </section>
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
