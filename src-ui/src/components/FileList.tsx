import { Check, Mic, Play, TriangleAlert, Video, Volume2 } from 'lucide-react'
import { megabytes, studio, type RecordedFile, type Snapshot } from '../lib/studio'

const fraction = (f: RecordedFile) => (f.total ? Math.min(1, f.bytes / f.total) : 0)

/** Whether it has somewhere to go, rather than being recorded in place. */
const travels = (f: RecordedFile, hosting: boolean) => (hosting ? !f.mine : true)

function status(f: RecordedFile, hosting: boolean): string {
  const size = megabytes(f.total ?? f.bytes)
  // The host's own files are already where they belong.
  if (!travels(f, hosting)) return size
  const verb = hosting ? 'received' : 'sent'
  const percent = `${Math.floor(100 * fraction(f))}%`
  switch (f.state) {
    case 'done':
      return `${size} ${verb}`
    case 'incomplete':
      return `Only ${megabytes(f.bytes)}${f.total ? ` of ${size}` : ''} ${verb}`
    default:
      return f.total === null
        ? `${megabytes(f.bytes)} ${verb}`
        : `${percent} ${verb} · ${megabytes(f.bytes)} of ${size}`
  }
}

function Row({ file, hosting, playing, onPlay }: {
  file: RecordedFile
  hosting: boolean
  playing: boolean
  onPlay: () => void
}) {
  const what = file.kind === 'video' ? 'Camera' : 'Microphone'
  const Kind = file.kind === 'video' ? Video : Mic
  const moving = file.state === 'sending' || file.state === 'recording'
  const body = (
    <>
      <Kind size={16} className="shrink-0" aria-hidden />
      <span className="flex-1 min-w-0 flex flex-col gap-1">
        <span className="flex justify-between items-center gap-2 text-(--text-h)">
          {what}
          {file.state === 'recording' && (
            <span className="w-2 h-2 rounded-full bg-red-500 animate-pulse" aria-label="Recording" />
          )}
          {file.state === 'done' && <Check size={14} className="text-green-500" aria-label="Complete" />}
          {file.state === 'incomplete' && (
            <TriangleAlert size={14} className="text-red-500" aria-label="Incomplete" />
          )}
        </span>
        {moving && travels(file, hosting) && file.total !== null && (
          <span
            className="block h-1 rounded-full overflow-hidden bg-(--border)"
            role="progressbar"
            aria-label={`${file.person}, ${what}`}
            aria-valuenow={Math.floor(100 * fraction(file))}
          >
            <span
              className="block h-full rounded-full bg-green-500 transition-[width] duration-200"
              style={{ width: `${100 * fraction(file)}%` }}
            />
          </span>
        )}
        <span className="text-xs tabular-nums">{status(file, hosting)}</span>
      </span>
      {hosting &&
        (playing ? (
          <Volume2 size={16} className="shrink-0 text-(--text-h)" aria-label="Playing" />
        ) : (
          <Play size={16} className={`shrink-0 ${file.playable ? 'text-(--text-h)' : 'opacity-30'}`} aria-hidden />
        ))}
    </>
  )
  const look = 'flex items-center gap-3 w-full px-2 py-2 rounded-lg text-left text-sm'
  if (!hosting) return <div className={look}>{body}</div>
  return (
    <button
      // The lobby shows this inside a form.
      type="button"
      className={`${look} enabled:hover:bg-(--code-bg) enabled:cursor-pointer focus-visible:outline-2 ${playing ? 'bg-(--code-bg)' : ''}`}
      disabled={!file.playable}
      aria-label={`Play ${file.person}, ${what}`}
      title={file.playable ? `Play ${file.file}` : file.file}
      onClick={onPlay}
    >
      {body}
    </button>
  )
}

/** Everyone's recordings on the host; our own, on their way there, elsewhere. */
export function FileList({
  snapshot,
  hosting,
  onError,
}: {
  snapshot: Snapshot
  hosting: boolean
  onError: (problem: string) => void
}) {
  const { files, playback, recording } = snapshot
  const takes = [...new Set(files.map((f) => f.take))]
  return (
    <div className="flex flex-col gap-4 text-left text-(--text)">
      {takes.map((take) => {
        const these = files.filter((f) => f.take === take)
        const people = [...new Set(these.map((f) => f.person))]
        return (
          <section key={take} className="flex flex-col gap-2">
            <h3 className="text-xs font-medium">Recording {take}</h3>
            {people.map((person) => (
              <div key={person}>
                <div className="px-2 text-sm font-medium text-(--text-h) truncate">{person}</div>
                {these
                  .filter((f) => f.person === person)
                  .map((f) => (
                    <Row
                      key={f.file}
                      file={f}
                      hosting={hosting}
                      playing={playback?.file === f.file}
                      onPlay={() => studio.play(f.file).catch((e) => onError(String(e)))}
                    />
                  ))}
              </div>
            ))}
          </section>
        )
      })}
      {hosting && recording && <p className="text-xs">You can play these once you stop recording.</p>}
    </div>
  )
}
