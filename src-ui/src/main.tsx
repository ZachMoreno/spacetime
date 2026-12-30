import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
import { followDesktop } from './lib/look'

const start = () =>
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  )

// Before anything's drawn, or it would flash. It's a file away, but don't count on it.
Promise.race([followDesktop(), new Promise((late) => setTimeout(late, 300))]).then(start, start)
