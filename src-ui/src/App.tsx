import { Lobby } from './components/Lobby'
import { Room } from './components/Room'
import { Sidebar } from './components/Sidebar'
import { UploadBanner } from './components/SaveStatus'
import { useDevices } from './hooks/useDevices'
import { useStudio } from './hooks/useStudio'

export default function App() {
  const snapshot = useStudio()
  const devices = useDevices(snapshot !== null)
  if (!snapshot) return (
    <main className="flex-1 min-h-0 flex flex-col items-center justify-center gap-2 p-6" role="status">
      <p className="text-lg font-semibold text-(--text-h)">Spacetime</p>
      <p className="text-sm">Starting the studio…</p>
    </main>
  )
  const { session } = snapshot
  return (
    <>
      <UploadBanner snapshot={snapshot} />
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
    </>
  )
}
