import { useState } from 'react'
import { sentence } from '../lib/steps'
import { updates, type Updates } from '../lib/updates'

/** Offers a newer version. Only for when there's no session to disturb. */
export function UpdateToast({ view }: { view: Updates }) {
  const [later, setLater] = useState<string | null>(null)
  const { version, installs, progress } = view
  if (!version || later === version) return null
  const busy = progress.at === 'downloading' || progress.at === 'installing'
  const percent = progress.at === 'downloading' ? progress.percent : null
  return (
    <section
      className="fixed z-20 bottom-3 right-3 left-3 sm:left-auto sm:w-80 mb-[env(safe-area-inset-bottom)] p-4 flex flex-col gap-3 text-left border border-(--border) rounded-(--corner-lg) bg-(--bg) shadow-(--shadow)"
      aria-label="Update"
    >
      <div role="status" className="flex flex-col gap-1 text-sm">
        <p className="font-medium text-(--text-h)">
          {progress.at === 'downloading' ? 'Downloading the update'
            : progress.at === 'installing' ? 'Installing the update'
              : 'A new version is ready'}
        </p>
        {!busy && <p>Spacetime {version}. You have {view.current}.</p>}
      </div>
      {progress.at === 'failed' && (
        <p className="text-sm text-red-500 wrap-anywhere" role="alert">{sentence(progress.why)}</p>
      )}
      {busy && (
        <div className="flex items-center gap-3">
          <div
            className="glide"
            role="progressbar"
            aria-label={progress.at === 'installing' ? 'Installing' : 'Download'}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={percent ?? undefined}
            data-unknown={percent === null || undefined}
          >
            <div style={percent === null ? undefined : { width: `${percent}%` }} />
          </div>
          {percent !== null && (
            <span aria-hidden="true" className="w-9 text-right text-xs font-medium tabular-nums text-(--text-h)">{percent}%</span>
          )}
        </div>
      )}
      {!busy && (
        <div className="flex gap-2">
          <button type="button" className="btn flex-1" onClick={() => setLater(version)}>Later</button>
          {/* What goes wrong comes back in `progress`. */}
          <button type="button" className="btn btn-primary flex-1" onClick={() => updates.install().catch(console.debug)}>
            {!installs ? 'Get it' : progress.at === 'failed' ? 'Try again' : 'Update'}
          </button>
        </div>
      )}
    </section>
  )
}

/** Which version this is, and whether to look for newer ones. */
export function UpdateSetting({ view }: { view: Updates }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-xs">
      <span>Spacetime {view.current}</span>
      {view.possible && (
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            className="accent-(--accent)"
            checked={view.checks}
            onChange={(e) => updates.check(e.target.checked).catch(console.error)}
          />
          Check for updates
        </label>
      )}
    </div>
  )
}
