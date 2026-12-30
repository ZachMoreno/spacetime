import { AlertTriangle } from 'lucide-react'
import type { Snapshot } from '../lib/studio'

/** Fixed above the room/lobby (and sidebar) while a guest's transfer is pending. */
export function UploadBanner({ snapshot }: { snapshot: Snapshot }) {
  const { uploading, upload_problem, recording } = snapshot
  const active = uploading !== null
  const percent = uploading && uploading.total_bytes > 0
    ? Math.min(100, Math.max(0, Math.floor(uploading.sent_bytes / uploading.total_bytes * 100)))
    : null
  return (
    <>
      {/* Keep the live region mounted and announce only status changes, not every byte. */}
      <div role="status" className={active ? 'bg-red-800 text-white shrink-0 px-3 py-3 flex gap-2 items-start' : 'sr-only'}>
        {active && (
          <>
            <AlertTriangle size={20} aria-hidden="true" className="shrink-0 mt-0.5" />
            <div className="min-w-0 text-sm">
              <p className="font-bold">{upload_problem ? 'Upload interrupted' : recording ? 'Sending recording to host' : 'Uploading recording files'}</p>
              <p>Keep Spacetime open until the upload finishes.</p>
              {upload_problem && <p title={upload_problem}>Can’t reach the host right now. Your recording is safe on this device.</p>}
            </div>
          </>
        )}
      </div>
      {active && percent !== null && (
        <div className="shrink-0 bg-red-800 text-white px-3 pb-2 flex items-center gap-2 text-xs font-semibold">
          <progress aria-label="Recording upload progress" className="upload-progress flex-1 h-2 min-w-0" value={percent} max={100} />
          <span aria-hidden="true">{percent}%</span>
        </div>
      )}
    </>
  )
}

/** Whatever needs attention about the recording. Nothing, usually. */
export function SaveStatus({ snapshot }: { snapshot: Snapshot }) {
  const { saved, recording, recording_problems } = snapshot
  const problems = recording ? recording_problems : (saved?.problems ?? [])
  return (
    <div className="flex flex-col gap-1 text-sm text-left text-(--text)" aria-live="polite">
      {problems.map((p) => (
        <p key={p} className="text-red-500">
          {p}
        </p>
      ))}
    </div>
  )
}
