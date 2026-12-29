import { Lobby } from './components/Lobby'
import { Player } from './components/Player'
import { Room } from './components/Room'
import { useDevices } from './hooks/useDevices'
import { useStudio } from './hooks/useStudio'

export default function App() {
  const snapshot = useStudio()
  const devices = useDevices()
  if (!snapshot) return null
  const { session, playback, files } = snapshot
  return (
    <>
      {session ? (
        <Room snapshot={snapshot} session={session} devices={devices} />
      ) : (
        <Lobby snapshot={snapshot} devices={devices} />
      )}
      {playback && (
        <Player
          key={playback.file}
          playback={playback}
          file={files.find((f) => f.file === playback.file)}
        />
      )}
    </>
  )
}
