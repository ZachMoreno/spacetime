import { useState } from 'react'
import { Editor } from './components/Editor'
import { Lobby } from './components/Lobby'
import { Room } from './components/Room'
import { Sidebar } from './components/Sidebar'
import { useDevices } from './hooks/useDevices'
import { useStudio } from './hooks/useStudio'
import { smoothly } from './lib/smoothly'

export default function App() {
  const snapshot = useStudio()
  const devices = useDevices()
  const [editing, setEditing] = useState<number | null>(null)
  if (!snapshot) return null
  const { session } = snapshot
  // Recording would pick up what's played, and there's nothing to edit in a
  // session that has only just begun.
  const open = !snapshot.recording && snapshot.hosted && snapshot.files.some((f) => f.take === editing)
  const edit = (take: number | null) => smoothly(() => setEditing(take))
  const editor = editing !== null && open && (
    <Editor key={editing} take={editing} playback={snapshot.playback} onClose={() => edit(null)} />
  )
  return (
    <div className="relative flex-1 min-h-0 flex">
      <div className="@container flex-1 min-w-0 flex flex-col">
        {session ? (
          <Room snapshot={snapshot} session={session} devices={devices} editor={editor} />
        ) : (
          editor || <Lobby snapshot={snapshot} devices={devices} />
        )}
      </div>
      {session && <Sidebar snapshot={snapshot} session={session} editing={open ? editing : null} onEdit={edit} />}
    </div>
  )
}
