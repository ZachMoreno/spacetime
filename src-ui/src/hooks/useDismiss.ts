import { useEffect, type RefObject } from 'react'

/** Closes what's `open` on Escape, or on a press outside `inside`. */
export function useDismiss(inside: RefObject<HTMLElement | null>, open: boolean, close: () => void) {
  useEffect(() => {
    if (!open) return
    const press = (e: PointerEvent) => {
      if (!inside.current?.contains(e.target as Node)) close()
    }
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      close()
      inside.current?.querySelector('button')?.focus()
    }
    document.addEventListener('pointerdown', press)
    document.addEventListener('keydown', key)
    return () => {
      document.removeEventListener('pointerdown', press)
      document.removeEventListener('keydown', key)
    }
  }, [inside, open, close])
}
