import { flushSync } from 'react-dom'

/**
 * Make a change to the page with whatever has a `viewTransitionName` moving to
 * its new place. Webviews that can't do that just change.
 */
export function smoothly(change: () => void) {
  const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches
  if (still || !document.startViewTransition) change()
  else document.startViewTransition(() => flushSync(change))
}
