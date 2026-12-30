import { Check, Mic, Pause, Play, Scissors, TriangleAlert, Video } from 'lucide-react'
import { clock, megabytes, studio, type Playback, type RecordedFile, type Snapshot } from '../lib/studio'
import { Timeline } from './Timeline'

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

function Row({ file, hosting, playback, onError, onPlay }: {
  file: RecordedFile
  hosting: boolean
  /** If this is what's playing. */
  playback: Playback | null
  onError: (problem: string) => void
  onPlay: () => void
}) {
  const what = file.kind === 'video' ? 'Camera' : 'Microphone'
  const Kind = file.kind === 'video' ? Video : Mic
  const name = `${file.person}, ${what}`
  const moving = file.state === 'sending' || file.state === 'recording'
  const arriving = travels(file, hosting) && file.state !== 'done' && file.total !== null
  const reached = arriving ? fraction(file) : 1
  const whole = !hosting || file.mine
  // Of the row's width, how much there is to play.
  const drawn = whole ? 1 : reached

  const playFrom = async (from: number) => {
    try {
      if (playback) {
        await studio.seek(from * playback.seconds)
        await studio.setPlaying(true)
      } else await studio.play(file.file, from)
      onPlay()
    } catch (e) {
      onError(String(e))
    }
  }
  const timeline = (
    <>
      <Timeline file={file} reached={reached} whole={whole} />
      {playback && playback.seconds > 0 && (
        <span
          className="absolute inset-y-0 w-0.5 -ml-px bg-red-500 pointer-events-none"
          style={{ left: `${(100 * drawn * playback.at) / playback.seconds}%` }}
        />
      )}
    </>
  )
  return (
    <div className="flex flex-col gap-1 text-xs tabular-nums">
      {hosting ? (
        <button
          type="button"
          className="relative w-full rounded-md enabled:cursor-pointer enabled:hover:brightness-110 focus-visible:outline-2 outline-offset-2 outline-(--accent)"
          disabled={!file.playable}
          aria-label={`Play ${name}`}
          title={file.playable ? 'Play from here' : what}
          onClick={(e) => {
            const box = e.currentTarget.getBoundingClientRect()
            // Pressed with the keyboard, there is no "here".
            const x = e.detail === 0 ? 0 : (e.clientX - box.left) / box.width
            playFrom(Math.min(1, x / Math.max(drawn, 0.001)))
          }}
        >
          {timeline}
        </button>
      ) : (
        <div className="relative" title={what}>
          {timeline}
        </div>
      )}
      <div className="flex items-center gap-1.5 min-h-5">
        {file.playable ? (
          <button
            type="button"
            className="shrink-0 p-0.5 cursor-pointer text-(--text-h)"
            aria-label={`${playback?.playing ? 'Pause' : 'Resume'} ${name}`}
            onClick={() => (playback ? studio.setPlaying(!playback.playing) : playFrom(0))}
          >
            {playback?.playing ? <Pause size={14} /> : <Play size={14} />}
          </button>
        ) : (
          <Kind size={13} className="shrink-0" aria-hidden />
        )}
        <span className="flex-1 truncate">
          {playback ? `${clock(playback.at)} / ${clock(playback.seconds)}` : status(file, hosting)}
        </span>
        {arriving && moving && (
          <span
            className="sr-only"
            role="progressbar"
            aria-label={name}
            aria-valuenow={Math.floor(100 * fraction(file))}
          />
        )}
        {file.state === 'recording' && (
          <span className="w-2 h-2 rounded-full bg-red-500 animate-pulse" aria-label="Recording" />
        )}
        {file.state === 'done' && <Check size={13} className="text-green-500" aria-label="Complete" />}
        {file.state === 'incomplete' && (
          <TriangleAlert size={13} className="text-red-500" aria-label="Incomplete" />
        )}
      </div>
      {playback?.problem && <p className="text-amber-500">{playback.problem}</p>}
    </div>
  )
}

/** Nothing more is coming. */
const ready = (files: RecordedFile[]) => files.every((f) => f.state === 'done' || f.state === 'incomplete')

/** Everyone's recordings on the host; our own, on their way there, elsewhere. */
export function FileList({
  snapshot,
  hosting,
  onError,
  onPlay,
  editing,
  onEdit,
}: {
  snapshot: Snapshot
  hosting: boolean
  onError: (problem: string) => void
  onPlay: () => void
  /** Which recording is open in the editor. */
  editing: number | null
  onEdit: (take: number) => void
}) {
  const { files, playback, recording } = snapshot
  const takes = [...new Set(files.map((f) => f.take))]
  return (
    <div className="flex flex-col gap-4 text-left text-(--text)">
      {takes.map((take) => {
        const these = files.filter((f) => f.take === take)
        const people = [...new Set(these.map((f) => f.person))]
        return (
          <section key={take} className="flex flex-col gap-3">
            <div className="flex items-center justify-between min-h-7">
              <h3 className="text-xs font-medium">Recording {take}</h3>
              {hosting && editing !== take && (
                <button
                  type="button"
                  className="btn px-2.5! py-1! text-xs! rounded-(--round)!"
                  disabled={!ready(these)}
                  title={ready(these) ? undefined : 'You can edit this once everything has arrived.'}
                  onClick={() => onEdit(take)}
                >
                  <Scissors size={12} aria-hidden /> Edit
                </button>
              )}
            </div>
            {people.map((person) => (
              <div key={person} className="flex flex-col gap-2">
                <div className="text-sm font-medium text-(--text-h) truncate">{person}</div>
                {these
                  .filter((f) => f.person === person)
                  .map((f) => (
                    <Row
                      key={f.file}
                      file={f}
                      hosting={hosting}
                      playback={playback?.file === f.file ? playback : null}
                      onError={onError}
                      onPlay={onPlay}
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
