import { initializeApp } from 'firebase-admin/app'
import { getMessaging } from 'firebase-admin/messaging'
import { onRequest } from 'firebase-functions/v2/https'
import { relay } from './ring.js'

initializeApp()

// Few at once, so that a flood of requests can't cost much.
export const ring = onRequest(
  { maxInstances: 3, concurrency: 40, memory: '256MiB', timeoutSeconds: 15, invoker: 'public' },
  relay((message) => getMessaging().send(message)),
)
