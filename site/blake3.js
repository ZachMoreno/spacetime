// How recordings are checked, here for the pages that show it.
'use strict'

/** BLAKE3 of up to 64 bytes, which is one turn of its handle. */
function blake3(bytes) {
  const IV = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]
  const ORDER = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8]
  const block = new Uint8Array(64)
  block.set(bytes)
  const view = new DataView(block.buffer)
  let m = Array.from({ length: 16 }, (_, i) => view.getUint32(4 * i, true))
  // The only block of the only chunk, which is also the root.
  const FLAGS = 1 | 2 | 8
  const v = new Uint32Array([...IV, ...IV.slice(0, 4), 0, 0, bytes.length, FLAGS])
  const turn = (x, n) => (x >>> n) | (x << (32 - n))
  const g = (a, b, c, d, x, y) => {
    v[a] = v[a] + v[b] + x
    v[d] = turn(v[d] ^ v[a], 16)
    v[c] = v[c] + v[d]
    v[b] = turn(v[b] ^ v[c], 12)
    v[a] = v[a] + v[b] + y
    v[d] = turn(v[d] ^ v[a], 8)
    v[c] = v[c] + v[d]
    v[b] = turn(v[b] ^ v[c], 7)
  }
  for (let round = 0; round < 7; round++) {
    g(0, 4, 8, 12, m[0], m[1])
    g(1, 5, 9, 13, m[2], m[3])
    g(2, 6, 10, 14, m[4], m[5])
    g(3, 7, 11, 15, m[6], m[7])
    g(0, 5, 10, 15, m[8], m[9])
    g(1, 6, 11, 12, m[10], m[11])
    g(2, 7, 8, 13, m[12], m[13])
    g(3, 4, 9, 14, m[14], m[15])
    m = ORDER.map((i) => m[i])
  }
  const out = new DataView(new ArrayBuffer(32))
  for (let i = 0; i < 8; i++) out.setUint32(4 * i, v[i] ^ v[i + 8], true)
  return Array.from(new Uint8Array(out.buffer), (b) => b.toString(16).padStart(2, '0')).join('')
}
