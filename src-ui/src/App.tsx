import { Lobby } from './components/Lobby'
import { Room } from './components/Room'
import { useRoom } from './hooks/useRoom'

function App() {
  const { roomState, participants, localIdentity, error, connect, disconnect } = useRoom()

  if (roomState === 'connected' && localIdentity) {
    return (
      <Room
        participants={participants}
        localIdentity={localIdentity}
        onDisconnect={disconnect}
      />
    )
  }

  return (
    <Lobby
      onConnect={connect}
      error={error}
      connecting={roomState === 'connecting'}
    />
  )
}

export default App
