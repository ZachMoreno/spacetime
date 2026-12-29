import { Lobby } from './components/Lobby'
import { Room } from './components/Room'
import { Sidebar } from './components/Sidebar'
import { useDevices } from './hooks/useDevices'
import { useStudio } from './hooks/useStudio'

export default function App() {
  const snapshot = useStudio()
  const devices = useDevices()
  if (!snapshot) return null
  const { session } = snapshot
  return (
    <div className="relative flex-1 min-h-0 flex">
      <div className="@container flex-1 min-w-0 flex flex-col">
        {session ? (
          <Room snapshot={snapshot} session={session} devices={devices} />
        ) : (
          <Lobby snapshot={snapshot} devices={devices} />
        )}
      </div>
      {session && <Sidebar snapshot={snapshot} session={session} />}
    </div>
  )
}
