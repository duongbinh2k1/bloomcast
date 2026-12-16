// Picks the right reader for an Office package (Word, Excel or PowerPoint)
// and returns plain data for the playground's views.
import { preview as docx, type Block } from './docx'
import { preview as pptx, type Deck } from './pptx'
import { preview as xlsx, type Sheet } from './xlsx'
import { Package } from './zip'

export type Kind = 'docx' | 'xlsx' | 'pptx'

export type Preview =
  | { kind: 'docx'; blocks: Block[]; urls: string[] }
  | { kind: 'xlsx'; sheets: Sheet[]; urls: string[] }
  | { kind: 'pptx'; deck: Deck; urls: string[] }

export const MIME: Record<Kind, string> = {
  docx: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
  xlsx: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
  pptx: 'application/vnd.openxmlformats-officedocument.presentationml.presentation',
}

/** Which kind of Office file the bytes hold, or null if none. */
export function kindOf(bytes: Uint8Array): Kind | null {
  try {
    const pkg = new Package(bytes)
    if (pkg.has('word/document.xml')) return 'docx'
    if (pkg.has('xl/workbook.xml')) return 'xlsx'
    if (pkg.has('ppt/presentation.xml')) return 'pptx'
  } catch {
    // not a zip
  }
  return null
}

/** Reads the file; `tags` marks `{{…}}` (for templates), `lang` formats numbers. */
export async function preview(bytes: Uint8Array, tags: boolean, lang: string): Promise<Preview> {
  const pkg = new Package(bytes)
  try {
    if (pkg.has('word/document.xml')) return { kind: 'docx', blocks: await docx(pkg, tags), urls: pkg.urls }
    if (pkg.has('xl/workbook.xml')) return { kind: 'xlsx', sheets: await xlsx(pkg, tags, lang), urls: pkg.urls }
    if (pkg.has('ppt/presentation.xml')) return { kind: 'pptx', deck: await pptx(pkg, tags), urls: pkg.urls }
  } catch (e) {
    pkg.urls.forEach((u) => URL.revokeObjectURL(u))
    throw e
  }
  throw new Error('not a Word, Excel or PowerPoint file')
}

export function release(p: Preview | null): void {
  p?.urls.forEach((u) => URL.revokeObjectURL(u))
}
