import { useEffect, useState } from 'react'
import { studio, type Message } from '../lib/studio'

/** The session's chat, fetched again only when it has changed. */
export function useChat(revision: number): Message[] {
  const [messages, setMessages] = useState<Message[]>([])
  useEffect(() => {
    let outdated = false
    studio.chat().then(
      (all) => {
        if (!outdated) setMessages(all)
      },
      (e) => console.error('chat', e),
    )
    return () => {
      outdated = true
    }
  }, [revision])
  return messages
}
