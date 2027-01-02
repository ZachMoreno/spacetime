import { useEffect, useState } from 'react'
import { account, type Account, type Friend, type Linking } from '../lib/account'
import { useTry, type Trier } from '../hooks/useTry'
import { Close, sentence } from '../lib/steps'
import { FriendsPage } from './FriendsPage'
import { Asks, AskByHandle, YourHandle } from './Handles'
import { CodeToShow, Finder, Step } from './Steps'

/** The two of them, from finding each other to being friends. */
function AddingSteps({ linking, onDone }: { linking: Linking; onDone: () => void }) {
  const stop = () => account.stop().catch(console.error)
  switch (linking.at) {
    case 'showing':
      return (
        <Step key="showing" title="Your friend code">
          <p className="text-sm">
            Give this only to who it’s for. They choose <b className="font-medium text-(--text-h)">Enter a friend’s code</b> in
            Friends, while you keep this open.
          </p>
          <CodeToShow code={linking.code} qr={linking.qr} />
          <button type="button" className="btn" onClick={stop}>Cancel</button>
        </Step>
      )
    case 'finding':
      return (
        <Step key="finding" title="Asking them…">
          <p className="text-sm">They need to say yes on their side.</p>
          <button type="button" className="btn" onClick={stop}>Cancel</button>
        </Step>
      )
    case 'asked':
      return (
        <Step key="asked" title="Be friends?">
          <p className="text-sm wrap-anywhere">
            <b className="font-medium text-(--text-h)">{linking.name}</b> has your code. Friends can see when you have Spacetime
            open, and what your devices are called, and they can call you.
          </p>
          <div className="flex gap-2">
            <button type="button" className="btn flex-1" onClick={() => account.answer(false)}>No</button>
            <button type="button" className="btn btn-primary flex-1" onClick={() => account.answer(true)}>Be friends</button>
          </div>
        </Step>
      )
    case 'added':
      return (
        <Step key="added" title="You’re friends">
          <p className="text-sm wrap-anywhere">
            You can call <b className="font-medium text-(--text-h)">{linking.name}</b> whenever you both have Spacetime open.
          </p>
          <button type="button" className="btn btn-primary" onClick={onDone}>Done</button>
        </Step>
      )
    case 'failed':
      return (
        <Step key="failed" title="That didn’t work">
          <p className="text-sm text-red-500 wrap-anywhere" role="alert">{sentence(linking.why)}</p>
          <button type="button" className="btn btn-primary" onClick={onDone}>Back</button>
        </Step>
      )
    default:
      return (
        <Step key="finishing" title="One moment…">
          <button type="button" className="btn" onClick={stop}>Cancel</button>
        </Step>
      )
  }
}

/** Whether they're online, for everyone. */
export function Online({ friend }: { friend: Friend }) {
  return (
    <p className="flex items-center gap-1.5 text-xs">
      <span
        className={`size-2 rounded-full ${friend.online ? 'bg-green-500' : 'border border-(--text)'}`}
        aria-hidden
      />
      {friend.online ? 'Online' : friend.rings ? 'Offline, but their phone rings' : 'Offline'}
    </p>
  )
}

function FriendRow({ friend, friends, name, trier }: { friend: Friend; friends: Friend[]; name: string; trier: Trier }) {
  const [asking, setAsking] = useState(false)
  const [looking, setLooking] = useState(false)
  return (
    <li className="flex flex-col gap-2 py-3">
      <div className="flex items-center gap-2">
        <div className="flex-1 min-w-0">
          <p className="truncate text-sm font-medium text-(--text-h)" title={friend.name}>{friend.name}</p>
          <Online friend={friend} />
        </div>
        {!asking && (
          <>
            {friend.page && (
              <button type="button" className="tool" aria-label={`See ${friend.name}’s page`} onClick={() => setLooking(true)}>
                Page
              </button>
            )}
            <button type="button" className="tool" aria-label={`Remove ${friend.name}`} onClick={() => setAsking(true)}>
              Remove
            </button>
            <button
              type="button"
              className="btn h-9"
              aria-label={`Call ${friend.name}`}
              disabled={!(friend.online || friend.rings) || trier.busy}
              onClick={() => trier.attempt(() => account.call(friend.person, name))}
            >
              Call
            </button>
          </>
        )}
      </div>
      {looking && <FriendsPage friend={friend} friends={friends} onClose={() => setLooking(false)} />}
      {asking && (
        <div role="alertdialog" aria-label={`Remove ${friend.name}`} className="flex flex-col gap-2">
          <p className="text-sm">
            They aren’t told, but they’ll see you as offline and can’t call you. To be friends again, one of you has to ask.
          </p>
          <div className="flex gap-2">
            <button type="button" autoFocus className="btn flex-1" onClick={() => setAsking(false)}>Keep</button>
            <button
              type="button"
              className="btn btn-danger flex-1"
              disabled={trier.busy}
              onClick={() => trier.attempt(() => account.removeFriend(friend.person))}
            >
              Remove
            </button>
          </div>
        </div>
      )}
    </li>
  )
}

/** Everyone this person knows, in place of the lobby's form. */
export function Friends({ view, name, cameraOn, onDevices, onPage, onClose }: {
  view: Account
  /** What to be called. */
  name: string
  cameraOn: boolean
  /** Become someone first. */
  onDevices: () => void
  onPage: () => void
  onClose: () => void
}) {
  const [finding, setFinding] = useState(false)
  const [page, setPage] = useState<'ask' | 'handle' | null>(null)
  const trier = useTry()
  const { person, current, friends, linking, problem } = view
  // Nothing goes on out of sight.
  useEffect(() => () => void account.stop().catch(console.error), [])
  const done = () => {
    setFinding(false)
    account.stop().catch(console.error)
  }

  const step = () => {
    if (problem) return (
      <Step title="Friends">
        <p className="text-sm text-red-500 wrap-anywhere" role="alert">{sentence(problem)}</p>
      </Step>
    )
    if (!person || !current) return (
      <Step key="nobody" title="Friends">
        <p className="text-sm">
          To have friends here you need to be someone: set up your first device, or link this one to a device you use. There’s no
          account to make.
        </p>
        <button type="button" className="btn btn-primary" onClick={onDevices}>Your devices</button>
      </Step>
    )
    if (linking) return <AddingSteps linking={linking} onDone={done} />
    if (page === 'ask') return <AskByHandle name={name} onBack={() => setPage(null)} />
    if (page === 'handle') return <YourHandle handle={view.handle} name={name} onBack={() => setPage(null)} />
    if (finding) return (
      <Finder
        title="Enter a friend’s code"
        action="Ask to be friends"
        cameraOn={cameraOn}
        onFound={(code) => account.addFriend(code, name)}
        onBack={() => setFinding(false)}
      >
        Ask them to open Friends and choose <b className="font-medium text-(--text-h)">Show my code</b>.
      </Finder>
    )
    return (
      <Step key="friends" title="Friends">
        <Asks view={view} name={name} trier={trier} />
        {friends.length > 0 ? (
          <ul className="divide-y divide-(--border) border-y border-(--border)">
            {friends.map((f) => <FriendRow friends={view.friends} key={f.person} friend={f} name={name} trier={trier} />)}
          </ul>
        ) : (
          <p className="text-sm">
            See when your friends have Spacetime open, and call them without sending an invite code. Add one with a
            code while you both have it open, or by their handle at any time.
          </p>
        )}
        {trier.problem}
        {!name.trim() && <p className="text-sm">Close this and enter your name first, so that friends know who you are.</p>}
        <button
          type="button"
          className="btn btn-primary"
          disabled={!name.trim() || trier.busy}
          onClick={() => trier.attempt(() => account.showFriendCode(name))}
        >
          Show my code
        </button>
        <button type="button" className="btn" disabled={!name.trim()} onClick={() => setFinding(true)}>
          Enter a friend’s code
        </button>
        <button type="button" className="btn" disabled={!name.trim()} onClick={() => setPage('ask')}>
          Ask by handle
        </button>
        <div className="flex gap-2">
          <button type="button" className="btn flex-1 min-w-0" onClick={onPage}>Your page</button>
          <button type="button" className="btn flex-1 min-w-0" disabled={!view.handle && !name.trim()} onClick={() => setPage('handle')}>
            <span className="truncate">{view.handle ? `@${view.handle.name}` : 'Get a handle'}</span>
          </button>
        </div>
      </Step>
    )
  }
  return (
    <Close value={onClose}>
      <section
        className="flex flex-col gap-4 w-full max-w-md mx-auto pb-3 lg:w-80 lg:shrink-0 lg:my-auto lg:px-3 text-left"
        aria-label="Friends"
      >
        {step()}
      </section>
    </Close>
  )
}
