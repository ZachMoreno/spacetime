import { ArrowLeft, X } from 'lucide-react'
import { createContext, useContext, useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { account, thisDevice, type Account, type Device, type Linking } from '../lib/account'
import { newViewer } from '../lib/studio'

type Page = 'home' | 'words' | 'recover' | 'link'

const added = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' })
/** Long enough to be sure of a word, however alike it and others begin. */
const same = (a: string, b: string) => a.trim().toLowerCase() === b

/** Errors come as parts of a sentence. */
const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

/** Puts all of this away. */
const Close = createContext(() => {})

/** One step at a time, each announced by its title. */
function Step({ title, onBack, besideCamera, children }: {
  title: string
  onBack?: () => void
  /** Needs the camera's picture in view too. */
  besideCamera?: boolean
  children: ReactNode
}) {
  const close = useContext(Close)
  const heading = useRef<HTMLHeadingElement>(null)
  useEffect(() => {
    heading.current?.focus({ preventScroll: true })
    // In a narrow window this is below the picture.
    heading.current?.closest('section')?.scrollIntoView({ block: besideCamera ? 'nearest' : 'start' })
  }, [besideCamera])
  return (
    <>
      <div className="flex items-center gap-1">
        {onBack && (
          <button type="button" className="tool -ml-2" aria-label="Back" title="Back" onClick={onBack}>
            <ArrowLeft size={18} />
          </button>
        )}
        <h2 ref={heading} tabIndex={-1} className="m-0! text-lg! font-semibold! outline-none">{title}</h2>
        <button type="button" className="tool ml-auto -mr-2" aria-label="Close" title="Close" onClick={close}>
          <X size={18} />
        </button>
      </div>
      {children}
    </>
  )
}

function Field({ label, value, onChange, ...rest }: {
  label: string
  value: string
  onChange: (value: string) => void
  autoFocus?: boolean
  className?: string
  placeholder?: string
}) {
  return (
    <label className="flex flex-col gap-1">
      <span className="text-xs">{label}</span>
      <input
        {...rest}
        className={`field ${rest.className ?? ''}`}
        value={value}
        maxLength={64}
        autoComplete="off"
        autoCapitalize="off"
        autoCorrect="off"
        spellCheck={false}
        onChange={(e) => onChange(e.target.value)}
      />
    </label>
  )
}

/** Runs one thing at a time, and keeps what went wrong. */
function useTry() {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const attempt = async (what: () => Promise<unknown>) => {
    setBusy(true)
    setError(null)
    try {
      await what()
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }
  const problem = error && <p className="text-sm text-red-500 wrap-anywhere" role="alert">{sentence(error)}</p>
  return { busy, problem, attempt }
}

type Trier = ReturnType<typeof useTry>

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
        attempt(() => account.become(words, device))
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

/** On a device that's already yours: find the new one, by its picture or its code. */
function Link({ cameraOn, onBack }: { cameraOn: boolean; onBack: () => void }) {
  const [code, setCode] = useState('')
  const { busy, problem, attempt } = useTry()
  useEffect(() => {
    if (!cameraOn) return
    let stopped = false
    const viewer = newViewer()
    const look = async () => {
      while (!stopped) {
        try {
          const found = await account.scan(viewer)
          if (stopped) return
          if (found) return await account.link(found)
        } catch (e) {
          console.debug('Looking for a code', e)
        }
        // Often enough, without keeping an old laptop busy.
        await new Promise((next) => setTimeout(next, 200))
      }
    }
    look()
    return () => {
      stopped = true
    }
  }, [cameraOn])
  return (
    <form
      className="contents"
      onSubmit={(e) => {
        e.preventDefault()
        attempt(() => account.link(code))
      }}
    >
      <Step title="Link a device" onBack={onBack} besideCamera>
        <p className="text-sm">
          On the new device, open Your devices and choose <b className="font-medium text-(--text-h)">Link to a device I use</b>.
          {cameraOn
            ? ' Then hold its QR code up to this camera, or type its code.'
            : ' Then type its code, or turn on your camera to scan it.'}
        </p>
        <Field
          label="Code"
          className="font-mono uppercase placeholder:normal-case"
          placeholder="ABCD-EFGH-JKMN"
          value={code}
          onChange={setCode}
        />
        {problem}
        <button className="btn btn-primary" disabled={busy || !code.trim()}>Link</button>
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
          {/* Cameras need it dark on white, with a border, in every theme. */}
          <svg
            className="w-full max-w-52 self-center rounded-(--corner)"
            viewBox={`-4 -4 ${qr.size + 8} ${qr.size + 8}`}
            shapeRendering="crispEdges"
            role="img"
            aria-label="QR code of the code below"
          >
            <path d={`M-4 -4h${qr.size + 8}v${qr.size + 8}h-${qr.size + 8}z`} fill="#fff" />
            <path d={qr.path} fill="#000" />
          </svg>
          <p className="self-center font-mono text-xl font-medium text-(--text-h) select-all whitespace-nowrap">{code}</p>
          <p className="self-center text-xs">It works for ten minutes.</p>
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
    if (page === 'link') return <Link cameraOn={cameraOn} onBack={home} />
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
