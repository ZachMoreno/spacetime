import { SendHorizontal, SmilePlus } from 'lucide-react'
import { useCallback, useLayoutEffect, useRef, useState } from 'react'
import { useDismiss } from '../hooks/useDismiss'
import { studio, type Message, type Session } from '../lib/studio'

const EMOJI = ['👍', '❤️', '😂', '🎉', '😮', '😢', '👏', '🔥', '🙏', '👀', '💯', '👎']
/** Messages closer together than this, from one person, share a heading. */
const TOGETHER_MS = 5 * 60 * 1000
const MAX_LENGTH = 2000
const TALLEST = 120

const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })

function Bubble({ message, heading, onError }: {
  message: Message
  /** Say who and when. */
  heading: boolean
  onError: (problem: string | null) => void
}) {
  const { id, name, mine, text, at_ms, reactions } = message
  const [picking, setPicking] = useState(false)
  const all = useRef<HTMLDivElement>(null)
  const close = useCallback(() => setPicking(false), [])
  useDismiss(all, picking, close)

  const react = (emoji: string) => {
    const on = !reactions.some((r) => r.emoji === emoji && r.mine)
    setPicking(false)
    studio.react(id, emoji, on).then(() => onError(null), (e) => onError(String(e)))
  }
  return (
    <div ref={all} className={`message group flex flex-col gap-1 ${mine ? 'items-end' : 'items-start'} ${heading ? 'not-first:mt-3' : ''}`}>
      {heading && (
        <div className="flex max-w-full gap-1.5 text-xs">
          {!mine && <span className="truncate font-medium text-(--text-h)">{name}</span>}
          <time className="shrink-0" dateTime={new Date(at_ms).toISOString()}>{time(at_ms)}</time>
        </div>
      )}
      <div className={`flex max-w-full items-center gap-1 ${mine ? 'flex-row-reverse' : ''}`}>
        <p
          className={`min-w-0 rounded-2xl px-3 py-1.5 text-sm whitespace-pre-wrap wrap-anywhere select-text ${
            mine ? 'bg-(--primary) text-(--on-primary)' : 'bg-(--code-bg) text-(--text-h)'
          }`}
          title={time(at_ms)}
        >
          {text}
        </p>
        <button
          type="button"
          className={`message-react shrink-0 rounded-full p-1.5 cursor-pointer hover:bg-(--accent-bg) ${picking ? 'opacity-100!' : ''}`}
          aria-label={`React to ${mine ? 'your message' : name}`}
          aria-expanded={picking}
          title="React"
          onClick={() => setPicking(!picking)}
        >
          <SmilePlus size={15} />
        </button>
      </div>
      {picking && (
        <div
          ref={(it) => it?.scrollIntoView({ block: 'nearest' })}
          role="group"
          aria-label="Reactions"
          className="grid grid-cols-6 rounded-2xl border border-(--border) bg-(--bg) p-1 shadow-(--shadow)"
        >
          {EMOJI.map((emoji) => (
            <button
              key={emoji}
              type="button"
              className="flex h-8 w-8 items-center justify-center rounded-full text-lg cursor-pointer hover:bg-(--accent-bg)"
              aria-label={`React with ${emoji}`}
              onClick={() => react(emoji)}
            >
              {emoji}
            </button>
          ))}
        </div>
      )}
      {reactions.length > 0 && (
        <div className={`flex flex-wrap gap-1 ${mine ? 'justify-end' : ''}`}>
          {reactions.map((r) => (
            <button
              key={r.emoji}
              type="button"
              className={`reaction flex items-center gap-1 rounded-full border px-2 py-0.5 text-xs tabular-nums cursor-pointer ${
                r.mine
                  ? 'border-(--accent-border) bg-(--accent-bg) text-(--text-h)'
                  : 'border-(--border) hover:border-(--accent-border)'
              }`}
              aria-pressed={r.mine}
              aria-label={`${r.emoji} from ${r.people.join(', ')}`}
              title={r.people.join(', ')}
              onClick={() => react(r.emoji)}
            >
              <span className="text-sm">{r.emoji}</span>
              {r.people.length}
            </button>
          ))}
        </div>
      )}
    </div>
  )
}

export function Chat({ messages, session, autoFocus }: {
  messages: Message[]
  session: Session
  autoFocus: boolean
}) {
  const [draft, setDraft] = useState('')
  const [error, setError] = useState<string | null>(null)
  const list = useRef<HTMLDivElement>(null)
  const input = useRef<HTMLTextAreaElement>(null)
  /** Keep the newest in view, unless they have scrolled up to read. */
  const following = useRef(true)

  useLayoutEffect(() => {
    if (following.current && list.current) list.current.scrollTop = list.current.scrollHeight
  }, [messages])
  useLayoutEffect(() => {
    const it = input.current
    if (!it) return
    it.style.height = 'auto'
    it.style.height = `${Math.min(TALLEST, it.scrollHeight + 2)}px`
  }, [draft])

  const send = async () => {
    const text = draft
    if (!text.trim()) return
    following.current = true
    setDraft('')
    setError(null)
    try {
      await studio.say(text)
    } catch (e) {
      setError(String(e))
      // Unless they've started on another.
      setDraft((now) => now || text)
    }
  }
  const cannot = session.people.filter((p) => !p.chats).map((p) => p.name)
  return (
    <>
      <div
        ref={list}
        role="log"
        aria-label="Messages"
        className="flex-1 min-h-0 overflow-y-auto p-4 flex flex-col gap-1 text-left"
        onScroll={(e) => {
          const it = e.currentTarget
          following.current = it.scrollHeight - it.scrollTop - it.clientHeight < 40
        }}
      >
        {messages.length === 0 && (
          <p className="text-sm">Say something to everyone here. The chat is gone when you leave.</p>
        )}
        {messages.map((m, i) => {
          const before = messages[i - 1]
          return (
            <Bubble
              key={m.id}
              message={m}
              heading={before?.author !== m.author || m.at_ms - before.at_ms > TOGETHER_MS}
              onError={setError}
            />
          )
        })}
      </div>
      <form
        className="shrink-0 flex flex-col gap-2 p-3 pt-0 text-left"
        onSubmit={(e) => {
          e.preventDefault()
          send()
        }}
      >
        {cannot.length > 0 && (
          <p className="text-xs text-amber-500">
            {cannot.join(', ')} can’t see this chat without updating Spacetime.
          </p>
        )}
        {error && <p className="text-sm text-red-500">{error}</p>}
        <div className="flex items-end gap-2">
          <textarea
            ref={input}
            autoFocus={autoFocus}
            className="field flex-1 min-w-0 resize-none rounded-[min(20px,var(--round))]! leading-5"
            rows={1}
            value={draft}
            maxLength={MAX_LENGTH}
            placeholder="Message"
            aria-label="Message"
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              // Enter also picks a word in some languages' keyboards.
              if (e.key !== 'Enter' || e.shiftKey || e.nativeEvent.isComposing) return
              e.preventDefault()
              send()
            }}
          />
          <button className="btn btn-primary h-[38px] w-[38px] shrink-0 p-0! rounded-(--round)!" aria-label="Send" title="Send" disabled={!draft.trim()}>
            <SendHorizontal size={16} />
          </button>
        </div>
      </form>
    </>
  )
}
