import { ArrowLeft, Plus, Trash2 } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { useTry } from '../hooks/useTry'
import type { Account } from '../lib/account'
import { htmlOf, pageOf, pages, pictureFrom, STARTS, webAddress, type Link, type Page, type Topped } from '../lib/page'
import { sentence } from '../lib/steps'
import { PageFrame } from './PageFrame'
import { TopEight } from './TopEight'

const PHONE = /iPhone|iPad|Android/.test(navigator.userAgent)
const same = (a: Page, b: Page) => JSON.stringify(a) === JSON.stringify(b)
/** As it comes from the app, whatever order things were typed in. */
const tidy = (p: Page): Page => ({
  shown_to: p.shown_to,
  status: p.status,
  about: p.about,
  links: p.links.map(({ label, url }) => ({ label, url })),
  picture: p.picture,
  ...(p.top?.length && { top: p.top }),
  ...(p.top_shown_to === 'me' && { top_shown_to: p.top_shown_to }),
  ...(p.page && { page: p.page }),
})

/** “example.com” is a link too, to whoever types it. */
function whole(link: Link): Link {
  const url = link.url.trim()
  return { label: link.label.trim(), url: url && !/^[a-z][a-z\d+.-]*:/i.test(url) ? `https://${url}` : url }
}

const written = ({ label, url }: Link) => label.trim() !== '' || url.trim() !== ''

/** Your own page, and everything on it, beside how friends see it. */
export function YourPage({ account, name, onClose }: {
  account: Account
  name: string
  onClose: () => void
}) {
  const [saved, setSaved] = useState<Page | null>(null)
  const [draft, setDraft] = useState<Page | null>(null)
  /** Whether they may be on friends' Top 8s, once that's saved. */
  const [listing, setListing] = useState<boolean | null>(null)
  const [asCode, setAsCode] = useState(false)
  /** A starting point that would replace HTML of their own. */
  const [replacing, setReplacing] = useState<string | null>(null)
  const [closing, setClosing] = useState(false)
  const [inFiles, setInFiles] = useState<string | null>(null)
  const { busy, problem, attempt } = useTry()
  const file = useRef<HTMLInputElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const { page: version, friends } = account
  const listed = listing ?? account.listed
  const changed = saved !== null && draft !== null && (!same(saved, draft) || listed !== account.listed)
  const latest = useRef({ saved, draft })
  useEffect(() => {
    latest.current = { saved, draft }
  })

  useEffect(() => heading.current?.focus({ preventScroll: true }), [])
  useEffect(() => {
    let stopped = false
    pages.mine().then(
      (p) => {
        if (stopped) return
        const now = tidy(p)
        const { saved, draft } = latest.current
        setSaved(now)
        // What's being typed stays, and saving it is up to them.
        if (!saved || !draft || same(saved, draft)) setDraft(now)
      },
      (e) => !stopped && setInFiles(String(e)),
    )
    return () => {
      stopped = true
    }
  }, [version])
  // Whatever an editor saves shows up here.
  useEffect(() => {
    const look = () => pages.refresh().then(() => setInFiles(null), (e) => setInFiles(String(e)))
    const often = setInterval(look, 1000)
    return () => clearInterval(often)
  }, [])

  // By who they are and which page they have, as those are what it's on.
  const wanted = (draft?.top ?? []).flatMap((id) => friends.find((f) => f.person === id && f.listed) ?? [])
  const names = JSON.stringify(wanted.map((f) => [f.person, f.name, f.page]))
  const [faces, setFaces] = useState<Record<string, string>>({})
  useEffect(() => {
    let stopped = false
    for (const [person, , page] of JSON.parse(names) as [string, string, string | null][]) {
      if (page) pages.of(person).then(({ picture }) => !stopped && setFaces((f) => ({ ...f, [person]: picture })), () => {})
    }
    return () => {
      stopped = true
    }
  }, [names])
  const hidden = draft?.top_shown_to === 'me'
  const top = useMemo<Topped[]>(
    () => (hidden ? [] : (JSON.parse(names) as [string, string][]).map(([id, name]) => ({ name, picture: faces[id] ?? '', person: null }))),
    [names, faces, hidden],
  )

  const html = draft ? htmlOf(draft) : ''
  const shown = name.trim() || 'Your name'
  const preview = useMemo(
    () => draft && <PageFrame html={html} name={shown} page={{ ...draft, links: draft.links.map(whole) }} top={top} />,
    [draft, html, shown, top],
  )
  if (!draft) return (
    <main className="flex-1 min-h-0 p-3 flex flex-col items-start gap-3 text-left">
      <button type="button" className="btn" onClick={onClose}>Back</button>
      {inFiles && <p className="text-sm text-red-500 wrap-anywhere" role="alert">{sentence(inFiles)}</p>}
    </main>
  )

  const edit = (change: Partial<Page>) => {
    setDraft({ ...draft, ...change })
    setClosing(false)
  }
  const setHtml = (html: string) => {
    edit({ page: pageOf(html) })
    setReplacing(null)
  }
  const setLink = (at: number, change: Partial<Link>) =>
    edit({ links: draft.links.map((l, i) => (i === at ? { ...l, ...change } : l)) })
  const save = async (page = draft) => {
    const links = page.links.filter(written).map(whole)
    const wrong = links.find((l) => !webAddress(l.url))
    if (wrong) throw `“${wrong.url || wrong.label}” needs a web address, such as https://example.com`
    // Whoever isn't a friend any more would take up a place that can't be seen.
    const top = page.top?.filter((id) => friends.some((f) => f.person === id))
    const now = tidy({ ...page, links, top })
    if (listed !== account.listed) await pages.setListed(listed)
    await pages.save(now)
    setSaved(now)
    setDraft(now)
  }
  const start = STARTS.find((s) => s.html === html)?.name
  const close = () => (changed ? setClosing(true) : onClose())

  return (
    <main className="flex-1 min-h-0 overflow-auto lg:overflow-hidden flex flex-col lg:flex-row text-left">
      <section className="order-2 lg:order-1 flex flex-col min-h-[70dvh] lg:min-h-0 flex-1 min-w-0 border-t lg:border-t-0 lg:border-r border-(--border)" aria-label="How it looks">
        {preview}
      </section>
      <form
        className="order-1 lg:order-2 flex flex-col gap-4 w-full max-w-md mx-auto lg:mx-0 lg:w-96 lg:shrink-0 lg:overflow-auto p-4"
        aria-label="Your page"
        onSubmit={(e) => {
          e.preventDefault()
          attempt(() => save())
        }}
      >
        <div className="flex items-center gap-1">
          <button type="button" className="tool -ml-2" aria-label="Back" title="Back" onClick={close}>
            <ArrowLeft size={18} />
          </button>
          <h2 ref={heading} tabIndex={-1} className="m-0! text-lg! font-semibold! outline-none">Your page</h2>
        </div>
        {inFiles && <p className="text-sm text-red-500 wrap-anywhere" role="alert">{sentence(inFiles)}</p>}

        <div className="flex items-center gap-3">
          <input
            ref={file}
            type="file"
            accept="image/*"
            className="sr-only"
            tabIndex={-1}
            aria-hidden
            onChange={(e) => {
              const chosen = e.target.files?.[0]
              e.target.value = ''
              if (chosen) attempt(async () => {
                const picture = await pictureFrom(chosen).catch((e: Error) => Promise.reject(e.message))
                setDraft((d) => d && { ...d, picture })
              })
            }}
          />
          {draft.picture && <img src={draft.picture} alt="Your picture" className="size-14 rounded-(--corner) object-cover" />}
          <button type="button" className="btn" onClick={() => file.current?.click()}>
            {draft.picture ? 'Change picture' : 'Add a picture'}
          </button>
          {draft.picture && <button type="button" className="tool" onClick={() => edit({ picture: '' })}>Remove</button>}
        </div>

        <label className="flex flex-col gap-1">
          <span className="text-xs">Status</span>
          <input className="field" value={draft.status} maxLength={200} placeholder="What you’re up to" onChange={(e) => edit({ status: e.target.value })} />
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-xs">About you</span>
          <textarea className="field resize-y" rows={3} value={draft.about} maxLength={2000} onChange={(e) => edit({ about: e.target.value })} />
        </label>

        <fieldset className="flex flex-col gap-2">
          <legend className="text-xs mb-1">Links</legend>
          {draft.links.map((link, i) => (
            <div key={i} className="flex gap-2">
              <input className="field flex-2 min-w-0" aria-label={`Name of link ${i + 1}`} placeholder="My show" value={link.label} maxLength={80} onChange={(e) => setLink(i, { label: e.target.value })} />
              <input
                className="field flex-3 min-w-0"
                aria-label={`Address of link ${i + 1}`}
                placeholder="example.com"
                value={link.url}
                maxLength={2000}
                inputMode="url"
                autoCapitalize="off"
                autoCorrect="off"
                spellCheck={false}
                onChange={(e) => setLink(i, { url: e.target.value })}
              />
              <button type="button" className="tool" aria-label={`Remove link ${i + 1}`} title="Remove" onClick={() => edit({ links: draft.links.filter((_, n) => n !== i) })}>
                <Trash2 size={16} />
              </button>
            </div>
          ))}
          {draft.links.length < 20 && (
            <button type="button" className="btn self-start" onClick={() => edit({ links: [...draft.links, { label: '', url: '' }] })}>
              <Plus size={16} aria-hidden />
              Add a link
            </button>
          )}
        </fieldset>

        <TopEight
          friends={friends}
          top={draft.top ?? []}
          onTop={(top) => edit({ top: top.length ? top : undefined })}
          hidden={hidden}
          onHidden={(hidden) => edit({ top_shown_to: hidden ? 'me' : undefined })}
          missing={!html.includes('{{top8}}')}
        />

        <fieldset className="flex flex-col gap-2">
          <legend className="text-xs mb-1">Look</legend>
          <div className="flex gap-2">
            {STARTS.map((s) => (
              <button
                key={s.name}
                type="button"
                className={`btn flex-1 px-2! ${s.name === start ? 'border-(--accent)!' : ''}`}
                aria-pressed={s.name === start}
                onClick={() => (start ? setHtml(s.html) : setReplacing(s.html))}
              >
                {s.name}
              </button>
            ))}
          </div>
          {replacing && (
            <div role="alertdialog" aria-label="Replace your HTML?" className="flex flex-col gap-2">
              <p className="text-sm">This replaces the HTML you changed.</p>
              <div className="flex gap-2">
                <button type="button" autoFocus className="btn flex-1" onClick={() => setReplacing(null)}>Keep mine</button>
                <button type="button" className="btn btn-danger flex-1" onClick={() => setHtml(replacing)}>Replace</button>
              </div>
            </div>
          )}
          {asCode ? (
            <>
              <textarea
                className="field font-mono text-xs! resize-y whitespace-pre"
                aria-label="HTML of your page"
                rows={14}
                value={html}
                autoCapitalize="off"
                autoCorrect="off"
                spellCheck={false}
                onChange={(e) => setHtml(e.target.value)}
              />
              <p className="text-xs">
                HTML and CSS, without scripts. {'{{name}}'}, {'{{picture}}'}, {'{{status}}'}, {'{{about}}'}, {'{{links}}'} and {'{{top8}}'} are
                filled in. Put pictures inside the file as data: addresses, as pages can’t load anything.
              </p>
              {!PHONE && (
                <button
                  type="button"
                  className="btn"
                  disabled={busy}
                  // Written out in full, so that there is a file to open.
                  onClick={() => attempt(() => save({ ...draft, page: html }).then(pages.showFiles))}
                >
                  Save and open its folder
                </button>
              )}
            </>
          ) : (
            <button type="button" className="tool self-start -ml-2" onClick={() => setAsCode(true)}>Edit the HTML</button>
          )}
        </fieldset>

        <label className="flex items-start gap-3 text-sm">
          <input
            type="checkbox"
            className="mt-1 accent-(--accent)"
            checked={draft.shown_to === 'friends'}
            onChange={(e) => edit({ shown_to: e.target.checked ? 'friends' : 'me' })}
          />
          <span className="flex flex-col">
            <span className="font-medium text-(--text-h)">Show my page to friends</span>
            <span className="text-xs">It goes straight from your devices to theirs. Nobody else can see it.</span>
          </span>
        </label>

        <label className="flex items-start gap-3 text-sm">
          <input type="checkbox" className="mt-1 accent-(--accent)" checked={listed} onChange={(e) => {
            setListing(e.target.checked)
            setClosing(false)
          }} />
          <span className="flex flex-col">
            <span className="font-medium text-(--text-h)">Let friends put me in their Top 8</span>
            <span className="text-xs">Their friends see your name, and only your own friends see your picture.</span>
          </span>
        </label>

        {problem}
        {closing && changed ? (
          <div role="alertdialog" aria-label="Leave without saving?" className="flex flex-col gap-2">
            <p className="text-sm">You haven’t saved your changes.</p>
            <div className="flex gap-2">
              <button type="button" className="btn flex-1" onClick={onClose}>Discard</button>
              <button type="button" autoFocus className="btn btn-primary flex-1" disabled={busy} onClick={() => attempt(() => save().then(onClose))}>Save</button>
            </div>
          </div>
        ) : (
          <button className="btn btn-primary" disabled={busy || !changed}>{changed || busy ? 'Save' : 'Saved'}</button>
        )}
      </form>
    </main>
  )
}
