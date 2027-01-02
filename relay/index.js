import { initializeApp } from 'firebase-admin/app'
import { getFirestore } from 'firebase-admin/firestore'
import { getMessaging } from 'firebase-admin/messaging'
import { onRequest } from 'firebase-functions/v2/https'
import { directory as listing } from './directory.js'
import { relay } from './ring.js'
import { Store } from './store.js'

initializeApp()

// Few at once, so that a flood of requests can't cost much.
export const ring = onRequest(
  { maxInstances: 3, concurrency: 40, memory: '256MiB', timeoutSeconds: 15, invoker: 'public' },
  relay((message) => getMessaging().send(message)),
)

export const directory = onRequest(
  { maxInstances: 3, concurrency: 40, memory: '256MiB', timeoutSeconds: 15, invoker: 'public' },
  listing(new Store(getFirestore())),
)
