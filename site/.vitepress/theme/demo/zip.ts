// Reads parts of an Office package (a zip) in the browser for the
// playground's previews: the central directory, then each entry inflated
// with DecompressionStream. Damaged entries are skipped, not read past the
// end of the file. Pictures become object URLs the caller revokes.

interface Entry { method: number; size: number; offset: number }

const IMAGE_TYPES: Record<string, string> = {
  png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', bmp: 'image/bmp', svg: 'image/svg+xml',
}

function entries(zip: Uint8Array): Map<string, Entry> {
  const view = new DataView(zip.buffer, zip.byteOffset, zip.byteLength)
  let end = -1
  for (let i = zip.length - 22; i >= Math.max(0, zip.length - 65_557); i--) {
    if (view.getUint32(i, true) === 0x06054b50) { end = i; break }
  }
  if (end < 0) throw new Error('not a zip file')
  const count = view.getUint16(end + 10, true)
  let at = view.getUint32(end + 16, true)
  const out = new Map<string, Entry>()
  const names = new TextDecoder()
  for (let n = 0; n < count && at + 46 <= zip.length; n++) {
    if (view.getUint32(at, true) !== 0x02014b50) break
    const method = view.getUint16(at + 10, true)
    const size = view.getUint32(at + 20, true)
    const nameLen = view.getUint16(at + 28, true)
    const extraLen = view.getUint16(at + 30, true)
    const commentLen = view.getUint16(at + 32, true)
    const local = view.getUint32(at + 42, true)
    const name = names.decode(zip.subarray(at + 46, at + 46 + nameLen))
    if (local + 30 <= zip.length) {
      const headerLen = 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true)
      if (local + headerLen + size <= zip.length) out.set(name, { method, size, offset: local + headerLen })
    }
    at += 46 + nameLen + extraLen + commentLen
  }
  return out
}

export class Package {
  private readonly list: Map<string, Entry>
  /** Object URLs made for pictures; revoke them when the preview goes. */
  readonly urls: string[] = []
  private readonly images = new Map<string, string>()

  constructor(private readonly zip: Uint8Array) {
    this.list = entries(zip)
  }

  has(name: string): boolean {
    return this.list.has(name)
  }

  async bytes(name: string): Promise<Uint8Array | null> {
    const e = this.list.get(name)
    if (!e) return null
    const raw = this.zip.subarray(e.offset, e.offset + e.size)
    if (e.method === 0) return raw
    if (e.method !== 8) return null
    const stream = new Blob([raw]).stream().pipeThrough(new DecompressionStream('deflate-raw'))
    return new Uint8Array(await new Response(stream).arrayBuffer())
  }

  async xml(name: string): Promise<Document | null> {
    const b = await this.bytes(name)
    if (!b) return null
    const doc = new DOMParser().parseFromString(new TextDecoder().decode(b), 'application/xml')
    return doc.getElementsByTagName('parsererror').length ? null : doc
  }

  /** Relationship id → part name, for the part `name` (`word/document.xml`). */
  async rels(name: string): Promise<Map<string, string>> {
    const slash = name.lastIndexOf('/')
    const dir = name.slice(0, slash + 1)
    const doc = await this.xml(`${dir}_rels/${name.slice(slash + 1)}.rels`)
    const out = new Map<string, string>()
    if (!doc) return out
    for (const rel of Array.from(doc.getElementsByTagName('Relationship'))) {
      if (rel.getAttribute('TargetMode') === 'External') continue
      out.set(rel.getAttribute('Id') ?? '', resolve(dir, rel.getAttribute('Target') ?? ''))
    }
    return out
  }

  /** An object URL for a picture part, made once. */
  async image(name: string): Promise<string | undefined> {
    const known = this.images.get(name)
    if (known) return known
    const type = IMAGE_TYPES[name.split('.').pop()?.toLowerCase() ?? '']
    if (!type) return undefined
    const data = await this.bytes(name)
    if (!data) return undefined
    const url = URL.createObjectURL(new Blob([data], { type }))
    this.images.set(name, url)
    this.urls.push(url)
    return url
  }
}

/** A relationship target relative to `dir`, as a part name. */
function resolve(dir: string, target: string): string {
  if (target.startsWith('/')) return target.slice(1)
  const parts = (dir + target).split('/')
  const out: string[] = []
  for (const p of parts) {
    if (p === '..') out.pop()
    else if (p && p !== '.') out.push(p)
  }
  return out.join('/')
}
