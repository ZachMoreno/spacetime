import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

/** How the desktop looks. Only known on Omarchy. */
export interface Look {
  /** As #rrggbb. Always has a background, a foreground and an accent. */
  colors: Record<string, string>
  /** Of a window's corners, in pixels. */
  rounding: number | null
}

type Rgb = [number, number, number]

const parse = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as Rgb

/** `share` of `a`, and the rest of `b`. */
const mix = (a: Rgb, b: Rgb, share: number) => a.map((v, i) => Math.round(v * share + b[i] * (1 - share))) as Rgb

function luminance(c: Rgb) {
  const [r, g, b] = c.map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4))
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

/** From 1, the same, to 21, black on white. */
export function contrast(a: Rgb, b: Rgb) {
  const [dark, light] = [luminance(a), luminance(b)].sort((x, y) => x - y)
  return (light + 0.05) / (dark + 0.05)
}

/** As close to `color` as can be told apart from `on`, by adding `to`. */
function legible(color: Rgb, on: Rgb, to: Rgb, least: number) {
  for (let share = 1; share > 0; share -= 0.1) {
    const it = mix(color, to, share)
    if (contrast(it, on) >= least) return it
  }
  return to
}

const BLACK: Rgb = [0, 0, 0]
const WHITE: Rgb = [255, 255, 255]

/** The app's own colours and corners, in place of those in index.css. */
export function styles({ colors, rounding }: Look): Record<string, string> {
  const bg = parse(colors.background)
  const light = luminance(bg) > 0.3
  const far = light ? BLACK : WHITE
  const text = legible(parse(colors.foreground), bg, far, 7)
  const accent = legible(parse(colors.accent), bg, text, 3)
  const css = (c: Rgb, alpha = 1) => (alpha === 1 ? `rgb(${c.join(' ')})` : `rgb(${c.join(' ')} / ${alpha})`)
  const found: Record<string, string> = {
    'color-scheme': light ? 'light' : 'dark',
    '--bg': css(bg),
    '--text-h': css(text),
    '--text': css(legible(mix(text, bg, 0.65), bg, text, 4.5)),
    '--border': css(mix(text, bg, 0.16)),
    '--code-bg': css(mix(text, bg, 0.06)),
    '--accent': css(accent),
    '--accent-bg': css(accent, 0.16),
    '--accent-border': css(accent, 0.55),
    '--primary': css(accent),
    '--on-primary': css(contrast(accent, BLACK) > contrast(accent, WHITE) ? BLACK : WHITE),
    // The same in every theme, so that its red dot always shows.
    '--rec': light ? '#1c262d' : '#f3f4f6',
    '--on-rec': light ? '#fff' : '#11181d',
  }
  if (rounding !== null) {
    const corner = `${Math.min(rounding, 16)}px`
    found['--corner'] = corner
    found['--corner-lg'] = corner
    for (const size of ['sm', 'md', 'lg', 'xl', '2xl']) found[`--radius-${size}`] = corner
    // Square means square.
    if (rounding === 0) found['--round'] = '0px'
  }
  return found
}

function wear(look: Look | null) {
  if (!look) return
  const { style } = document.documentElement
  for (const [name, value] of Object.entries(styles(look))) style.setProperty(name, value)
}

/** Look like the desktop, and keep up with it. */
export async function followDesktop() {
  // Nowhere else has one to follow, so don't make them wait to be told.
  if (!/Linux/.test(navigator.userAgent) || /Android/.test(navigator.userAgent)) return
  listen<Look>('look', ({ payload }) => wear(payload)).catch(console.debug)
  await invoke<Look | null>('desktop_look').then(wear).catch(console.debug)
}
