import { invoke } from '@tauri-apps/api/core'
import font from '../pages/bricolage-grotesque.woff2?inline'
import late from '../pages/late-night.html?raw'
import plain from '../pages/default.html?raw'
import old from '../pages/2005.html?raw'

// Mirrors `Profile` in crates/spacetime-identity.

export interface Link {
  label: string
  url: string
}

export interface Page {
  shown_to: 'friends' | 'me'
  status: string
  about: string
  links: Link[]
  /** A `data:` URL, or empty. */
  picture: string
  /** The ids of friends, in order. Left out if there are none. */
  top?: string[]
  /** Left out if friends see it. */
  top_shown_to?: 'me'
  /** The HTML, or left out for the one that comes with the app. */
  page?: string
}

/** Someone on a Top 8. */
export interface Topped {
  name: string
  /** Empty for someone whoever's looking doesn't know. */
  picture: string
  /** A friend of whoever's looking, with a page to see. */
  person: string | null
}

export const TOP = 8

export const pages = {
  mine: () => invoke<Page>('page'),
  save: (page: Page) => invoke<void>('save_page', { page }),
  /** Take in changes made to its files. */
  refresh: () => invoke<void>('refresh_page'),
  of: (person: string) => invoke<Page & { top8: Topped[] }>('friends_page', { person }),
  /** Whether we may be on friends' Top 8s. */
  setListed: (yes: boolean) => invoke<void>('set_listed', { yes }),
  showFiles: () => invoke<void>('show_page_files'),
  openLink: (url: string) => invoke<void>('open_link', { url }),
}

/** Pages to start from. The first is everyone's until they choose another. */
export const STARTS = [
  { name: 'Simple', html: plain },
  { name: 'Late night', html: late },
  { name: '2005', html: old },
]

export const htmlOf = (page: Page) => page.page || plain

/** The page for `html`, which is left out if it's the usual one. */
export const pageOf = (html: string) => (html === plain ? undefined : html)

const escape = (text: string) =>
  text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`)

/** Where a link leads, if that's somewhere on the web. */
export function webAddress(url: string | null): string | null {
  try {
    const { protocol, href } = new URL(url?.trim() ?? '')
    return protocol === 'https:' || protocol === 'http:' ? href : null
  } catch {
    return null
  }
}

/** For someone without a picture, the first letter of their name. */
export function letter(name: string): string {
  const first = Array.from(name.trim())[0]?.toUpperCase() ?? '?'
  const hue = Array.from(name).reduce((sum, c) => (sum * 31 + c.codePointAt(0)!) % 360, 7)
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="hsl(${hue} 45% 38%)"/><text x="50" y="50" dy=".35em" text-anchor="middle" font-family="system-ui,sans-serif" font-weight="600" font-size="46" fill="#fff">${escape(first)}</text></svg>`
  return `data:image/svg+xml,${encodeURIComponent(svg)}`
}

/** What the links in a Top 8 go to, before its place on it. */
export const TO_FRIEND = '#top8-'

function fill(html: string, name: string, page: Page, top: Topped[]): string {
  const eight = top.map((t, i) => {
    const goes = t.person ? ` href="${TO_FRIEND}${i}"` : ''
    return `<li><a${goes}><img src="${t.picture || letter(t.name)}" alt=""><span>${escape(t.name)}</span></a></li>`
  })
  const links = page.links
    .filter((l) => webAddress(l.url))
    .map((l) => `<li><a href="${escape(l.url)}">${escape(l.label.trim() || l.url)}</a></li>`)
  const values: Record<string, string> = {
    name: escape(name),
    status: escape(page.status),
    about: escape(page.about).replace(/\r?\n/g, '<br>'),
    picture: page.picture || letter(name),
    links: links.length ? `<ul>${links.join('')}</ul>` : '',
    top8: eight.length ? `<ol>${eight.join('')}</ol>` : '',
  }
  return html
    .replace(/\{\{(\w+)\}\}/g, (all, key: string) => (Object.hasOwn(values, key) ? values[key] : all))
    // The one font that comes with the app, for anyone's page.
    .replace(/url\((["']?)bricolage-grotesque\.woff2\1\)/g, () => `url(${font})`)
}

/** Nothing in a page runs, whatever else the frame allows, or is loaded. */
export const RULES =
  '<!doctype html><meta http-equiv="Content-Security-Policy" content="' +
  "default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:; form-action 'none'; base-uri 'none'" +
  '">'

/** What a link in a page has in place of an address, which the frame could go to. */
export const GOES = 'data-spacetime-goes'

/**
 * Someone's page, without what it could reach the network with. `RULES` stop
 * whatever loads; this is for the rest, such as looking up where a link leads
 * before anyone presses it, which would tell its owner who is reading.
 */
export function render(html: string, name: string, page: Page, top: Topped[]): Document {
  const doc = new DOMParser().parseFromString(fill(html, name, page, top), 'text/html')
  const unwanted =
    'script, meta, link, base, iframe, frame, frameset, object, embed, template, noscript, portal, fencedframe, animate, animateMotion, animateTransform, set'
  doc.querySelectorAll(unwanted).forEach((e) => e.remove())
  for (const e of doc.querySelectorAll('*')) {
    const isLink = e.localName === 'a' || e.localName === 'area'
    for (const { name, localName, value } of [...e.attributes]) {
      const word = localName.toLowerCase()
      if (word.startsWith('on') || ['ping', 'action', 'formaction', 'target', 'download', 'autofocus', GOES].includes(word)) {
        e.removeAttribute(name)
      } else if (word === 'href' && isLink) {
        e.removeAttribute(name)
        const goes = value.startsWith('#') ? value : webAddress(value)
        if (goes) e.setAttribute(GOES, goes)
      } else if (word === 'autoplay' && !e.hasAttribute('muted')) {
        e.removeAttribute(name)
      }
    }
    if (isLink && e.hasAttribute(GOES)) {
      e.setAttribute('tabindex', '0')
      e.setAttribute('role', 'link')
    }
  }
  // Without an address, a link looks like any text to the pointer.
  const style = doc.createElement('style')
  style.textContent = `:where([${GOES}]) { cursor: pointer; text-decoration: underline; }`
  doc.head.prepend(style)
  return doc
}

const LONGEST = 900
const HEAVIEST = 500 * 1024

/** A picture from a file, small enough to send to every friend. */
export async function pictureFrom(file: Blob): Promise<string> {
  let image: ImageBitmap
  try {
    image = await createImageBitmap(file)
  } catch {
    throw new Error('That picture can’t be opened. Try a JPEG or a PNG.')
  }
  const scale = Math.min(1, LONGEST / Math.max(image.width, image.height))
  const canvas = document.createElement('canvas')
  canvas.width = Math.max(1, Math.round(image.width * scale))
  canvas.height = Math.max(1, Math.round(image.height * scale))
  const context = canvas.getContext('2d')!
  context.fillStyle = '#fff'
  context.fillRect(0, 0, canvas.width, canvas.height)
  context.drawImage(image, 0, 0, canvas.width, canvas.height)
  image.close()
  for (const quality of [0.88, 0.75, 0.5]) {
    const url = canvas.toDataURL('image/jpeg', quality)
    if ((url.length * 3) / 4 < HEAVIEST) return url
  }
  throw new Error('That picture is too big.')
}
