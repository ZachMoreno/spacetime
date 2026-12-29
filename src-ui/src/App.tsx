import { Lobby } from './components/Lobby'
import { Room } from './components/Room'
import { useDevices } from './hooks/useDevices'
import { useStudio } from './hooks/useStudio'

export default function App() {
  const snapshot = useStudio()
  const devices = useDevices()
  if (!snapshot) return null
  return snapshot.session ? (
    <Room snapshot={snapshot} session={snapshot.session} devices={devices} />
  ) : (
    <Lobby snapshot={snapshot} devices={devices} />
  )
}
