import { megabytes, percent, type Snapshot } from '../lib/studio'

/** What has become of the recording: problems first, then where it is. */
export function SaveStatus({ snapshot }: { snapshot: Snapshot }) {
  const { saved, uploading, upload_problem, recording, recording_problems } = snapshot
  const problems = recording ? recording_problems : (saved?.problems ?? [])
  return (
    <div className="flex flex-col gap-1 text-sm text-left text-(--text)" aria-live="polite">
      {problems.map((p) => (
        <p key={p} className="text-red-500">
          {p}
        </p>
      ))}
      {saved && saved.tracks > 0 && (
        <p>
          Saved {saved.tracks} {saved.tracks === 1 ? 'track' : 'tracks'} ({megabytes(saved.bytes)}) in{' '}
          <span className="font-mono text-xs break-all">{saved.folder}</span>
        </p>
      )}
      {uploading && !recording && (
        <p className="text-amber-500">Sending to the host: {percent(uploading)}%. Keep the app open.</p>
      )}
      {uploading && upload_problem && (
        <p className="text-amber-500" title={upload_problem}>
          Can’t reach the host right now. Your recording is safe on this computer.
        </p>
      )}
    </div>
  )
}
