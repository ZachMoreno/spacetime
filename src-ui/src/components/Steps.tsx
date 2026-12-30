import { ArrowLeft, X } from 'lucide-react'
import { useContext, useEffect, useEffectEvent, useRef, useState, type ReactNode } from 'react'
import { useTry } from '../hooks/useTry'
import { account, type Code } from '../lib/account'
import { Close } from '../lib/steps'
import { newViewer } from '../lib/studio'

/** One step at a time, each announced by its title. */
export function Step({ title, onBack, besideCamera, children }: {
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

export function Field({ label, value, onChange, ...rest }: {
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

/** A code for another device to find this one by. */
export function CodeToShow({ code, qr }: Code) {
  return (
    <>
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
    </>
  )
}

/** Find another device by its picture or its code. */
export function Finder({ title, action, cameraOn, onFound, onBack, children }: {
  title: string
  action: string
  cameraOn: boolean
  onFound: (code: string) => Promise<void>
  onBack: () => void
  /** Where the other device shows its code. */
  children: ReactNode
}) {
  const [code, setCode] = useState('')
  const { busy, problem, attempt } = useTry()
  const found = useEffectEvent(onFound)
  useEffect(() => {
    if (!cameraOn) return
    let stopped = false
    const viewer = newViewer()
    const look = async () => {
      while (!stopped) {
        try {
          const code = await account.scan(viewer)
          if (stopped) return
          if (code) return await found(code)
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
        attempt(() => onFound(code))
      }}
    >
      <Step title={title} onBack={onBack} besideCamera>
        <p className="text-sm">
          {children}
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
        <button className="btn btn-primary" disabled={busy || !code.trim()}>{action}</button>
      </Step>
    </form>
  )
}
