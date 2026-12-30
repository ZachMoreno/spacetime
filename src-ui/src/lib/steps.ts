import { createContext } from 'react'

/** Errors come as parts of a sentence. */
export const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

/** Puts all of this away. */
export const Close = createContext(() => {})
