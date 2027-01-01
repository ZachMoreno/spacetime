import { useEffect, useState, type FormEvent } from 'react'
import { account, thisDevice, type Account, type Device, type Linking } from '../lib/account'
import { useTry, type Trier } from '../hooks/useTry'
import { Close, sentence } from '../lib/steps'
import { CodeToShow, Field, Finder, Step } from './Steps'

type Page = 'home' | 'words' | 'recover' | 'link'

const added = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' })
/** Long enough to be sure of a word, however alike it and others begin. */
const same = (a: string, b: string) => a.trim().toLowerCase() === b

/** Write the twelve down, and then show it by giving two of them back. */
function Words({ device, onBack }: { device: string; onBack: () => void }) {
  const [words, setWords] = useState<string[] | null>(null)
  const [written, setWritten] = useState(false)
  const [typed, setTyped] = useState(['', ''])
  // One from each half.
  const [asked] = useState(() => [0, 6].map((from) => from + Math.floor(Math.random() * 6)))
  const [wrong, setWrong] = useState(false)
  const { busy, problem, attempt } = useTry()
  useEffect(() => {
    let stopped = false
    account.newWords().then((w) => !stopped && setWords(w), console.error)
    return () => {
      stopped = true
    }
  }, [])

  if (!words) return null
  if (!written) return (
    <Step title="Your recovery words" onBack={onBack}>
      <p className="text-sm">
        Write these down on paper, in order. If you lose all your devices, they are the only way back to being you.
      </p>
      <ol className="grid grid-flow-col grid-rows-6 grid-cols-2 gap-x-4 gap-y-1.5 rounded-(--corner-lg) border border-(--border) p-4 select-none">
        {words.map((w, i) => (
          <li key={i} className="flex gap-2 text-sm">
            <span className="w-5 text-right tabular-nums" aria-hidden>{i + 1}</span>
            <span className="font-medium text-(--text-h)">{w}</span>
          </li>
        ))}
      </ol>
      <p className="text-sm">
        They’re shown only this once. Anyone who has them can be you, and nobody can get them back for you, us included.
      </p>
      <button type="button" className="btn btn-primary" onClick={() => setWritten(true)}>
        I’ve written them down
      </button>
    </Step>
  )
  const finish = (e: FormEvent) => {
    e.preventDefault()
    const right = asked.every((n, i) => same(typed[i], words[n]))
    setWrong(!right)
    if (right) attempt(() => account.become(words.join(' '), device))
  }
  return (
    <form className="contents" onSubmit={finish}>
      <Step key="check" title="Check what you wrote" onBack={() => setWritten(false)}>
        {asked.map((n, i) => (
          <Field
            key={n}
            label={`Word ${n + 1}`}
            value={typed[i]}
            onChange={(v) => {
              setWrong(false)
              setTyped(typed.map((t, j) => (j === i ? v : t)))
            }}
          />
        ))}
        {wrong && <p className="text-sm text-red-500" role="alert">Those aren’t the words. Go back to see them again.</p>}
        {problem}
        <button className="btn btn-primary" disabled={busy || typed.some((t) => !t.trim())}>Finish</button>
      </Step>
    </form>
  )
}

function Recover({ device, onDevice, onBack }: { device: string; onDevice: (name: string) => void; onBack: () => void }) {
  const [words, setWords] = useState('')
  const { busy, problem, attempt } = useTry()
  return (
    <form
      className="contents"
      onSubmit={(e) => {
        e.preventDefault()
        attempt(() => account.recover(words, device))
      }}
    >
      <Step title="Use your recovery words" onBack={onBack}>
        <p className="text-sm">
          This becomes your only device, and every other one stops being yours. Link the ones you still have again afterwards.
        </p>
        <label className="flex flex-col gap-1">
          <span className="text-xs">Your twelve words, in order</span>
          <textarea
            className="field resize-none"
            rows={3}
            value={words}
            autoComplete="off"
            autoCapitalize="off"
            autoCorrect="off"
            spellCheck={false}
            onChange={(e) => setWords(e.target.value)}
          />
        </label>
        <Field label="Name of this device" value={device} onChange={onDevice} />
        {problem}
        <button className="btn btn-primary" disabled={busy || !words.trim() || !device.trim()}>Recover</button>
      </Step>
    </form>
  )
}

/** Both devices, from finding each other to being the same person's. */
function LinkingSteps({ linking, onDone }: { linking: Linking; onDone: () => void }) {
  const stop = () => account.stop().catch(console.error)
  switch (linking.at) {
    case 'showing': {
      const { code, qr } = linking
      return (
        <Step key="showing" title="Link this device">
          <p className="text-sm">
            On a device that’s already yours, open Your devices and choose <b className="font-medium text-(--text-h)">Link a device</b>.
            Then scan this or type the code.
          </p>
          <CodeToShow code={code} qr={qr} />
          <button type="button" className="btn" onClick={stop}>Cancel</button>
        </Step>
      )
    }
    case 'finding':
      return (
        <Step key="finding" title="Finding it…">
          <p className="text-sm">Keep Spacetime open on both devices.</p>
          <button type="button" className="btn" onClick={stop}>Cancel</button>
        </Step>
      )
    case 'comparing': {
      const { digits, name } = linking
      return (
        <Step key="comparing" title="Do both show these digits?">
          <p
            className="py-2 text-center font-mono text-4xl font-semibold text-(--text-h) tabular-nums"
            aria-label={[...digits].join(' ')}
          >
            {digits.slice(0, 3)} {digits.slice(3)}
          </p>
          <p className="text-sm wrap-anywhere">
            {name !== null && <>The new device calls itself <b className="font-medium text-(--text-h)">{name}</b>. </>}
            If the digits differ, someone may be trying to get in between.
          </p>
          <div className="flex gap-2">
            <button type="button" className="btn flex-1" onClick={() => account.answer(false)}>They differ</button>
            <button type="button" className="btn btn-primary flex-1" onClick={() => account.answer(true)}>They match</button>
          </div>
        </Step>
      )
    }
    case 'finishing':
      return (
        <Step key="finishing" title="Now on the other device">
          <p className="text-sm">Choose They match there too.</p>
          <button type="button" className="btn" onClick={stop}>Cancel</button>
        </Step>
      )
    case 'linked':
      return (
        <Step key="linked" title="Linked">
          <p className="text-sm">Both devices are you now.</p>
          <button type="button" className="btn btn-primary" onClick={onDone}>Done</button>
        </Step>
      )
    case 'asked':
    case 'added':
      // Only while adding a friend, which has its own panel.
      return null
    case 'failed':
      return (
        <Step key="failed" title="That didn’t work">
          <p className="text-sm text-red-500 wrap-anywhere" role="alert">{sentence(linking.why)}</p>
          <button type="button" className="btn btn-primary" onClick={onDone}>Back</button>
        </Step>
      )
  }
}

function DeviceRow({ device, removable, trier }: { device: Device; removable: boolean; trier: Trier }) {
  const [asking, setAsking] = useState(false)
  return (
    <li className="flex flex-col gap-2 py-3">
      <div className="flex items-center gap-2">
        <div className="flex-1 min-w-0">
          <p className="truncate text-sm font-medium text-(--text-h)" title={device.name}>{device.name}</p>
          <p className="text-xs">{device.this ? 'This device' : `Added ${added.format(device.added_at_ms)}`}</p>
        </div>
        {removable && !device.this && !asking && (
          <button type="button" className="btn h-9" aria-label={`Remove ${device.name}`} onClick={() => setAsking(true)}>
            Remove
          </button>
        )}
      </div>
      {asking && (
        <div role="alertdialog" aria-label={`Remove ${device.name}`} className="flex flex-col gap-2">
          <p className="text-sm">
            It will need linking again to be yours. Your other devices hear of this when Spacetime is open on them and on one that knows.
          </p>
          <div className="flex gap-2">
            <button type="button" autoFocus className="btn flex-1" onClick={() => setAsking(false)}>Keep</button>
            <button
              type="button"
              className="btn btn-danger flex-1"
              disabled={trier.busy}
              onClick={() => trier.attempt(() => account.remove(device.id))}
            >
              Remove
            </button>
          </div>
        </div>
      )}
    </li>
  )
}

/** Who this device is, in place of the lobby's form. */
export function Devices({ view, cameraOn, onClose }: { view: Account; cameraOn: boolean; onClose: () => void }) {
  const [page, setPage] = useState<Page>('home')
  const [device, setDevice] = useState(thisDevice)
  const trier = useTry()
  const { person, devices, current, linking, problem } = view
  const home = () => setPage('home')
  const done = () => {
    home()
    account.stop().catch(console.error)
  }
  // Nothing goes on out of sight.
  useEffect(() => () => void account.stop().catch(console.error), [])
  // The words made this someone's device, so that page is finished with.
  const [was, setWas] = useState(devices)
  if (was !== devices) {
    setWas(devices)
    if (page !== 'link') home()
  }

  const step = () => {
    if (problem) return (
      <Step title="Your devices">
        <p className="text-sm text-red-500 wrap-anywhere" role="alert">{sentence(problem)}</p>
      </Step>
    )
    if (linking) return <LinkingSteps linking={linking} onDone={done} />
    if (page === 'words') return <Words device={device} onBack={home} />
    if (page === 'recover') return <Recover device={device} onDevice={setDevice} onBack={home} />
    if (page === 'link') return (
      <Finder title="Link a device" action="Link" cameraOn={cameraOn} onFound={account.link} onBack={home}>
        On the new device, open Your devices and choose <b className="font-medium text-(--text-h)">Link to a device I use</b>.
      </Finder>
    )
    if (person && current) return (
      <Step key="mine" title="Your devices">
        <ul className="divide-y divide-(--border) border-y border-(--border)">
          {devices.map((d) => <DeviceRow key={d.id} device={d} removable trier={trier} />)}
        </ul>
        {trier.problem}
        <button type="button" className="btn btn-primary" onClick={() => setPage('link')}>Link a device</button>
        <div className="flex flex-col gap-2">
          <p className="text-xs">Used your recovery words on another device? Then this one needs linking to it.</p>
          <button
            type="button"
            className="btn"
            disabled={trier.busy}
            onClick={() => trier.attempt(() => account.showCode(devices.find((d) => d.this)?.name ?? device))}
          >
            Link this one again
          </button>
        </div>
      </Step>
    )
    return (
      <Step key="nobody" title={person ? 'This device was removed' : 'Your devices'}>
        <p className="text-sm">
          {person
            ? 'Another of your devices removed this one. You can link it again, or use your recovery words if that wasn’t you.'
            : 'Be the same person on every device you use. There’s no account to make, and you don’t need this to record.'}
        </p>
        <Field label="Name of this device" value={device} onChange={setDevice} />
        {!person && (
          <button type="button" className="btn btn-primary" disabled={!device.trim()} onClick={() => setPage('words')}>
            Set up my first device
          </button>
        )}
        <button
          type="button"
          className={`btn ${person ? 'btn-primary' : ''}`}
          disabled={!device.trim() || trier.busy}
          onClick={() => trier.attempt(() => account.showCode(device))}
        >
          Link to a device I use
        </button>
        <button type="button" className="btn" onClick={() => setPage('recover')}>Use my recovery words</button>
        {trier.problem}
      </Step>
    )
  }

  return (
    <section
      className="flex flex-col gap-4 w-full max-w-md mx-auto pb-3 lg:w-80 lg:shrink-0 lg:my-auto lg:px-3 text-left"
      aria-label="Your devices"
    >
      <Close value={onClose}>{step()}</Close>
    </section>
  )
}
