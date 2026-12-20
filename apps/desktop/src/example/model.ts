// Only the document/manifest and the files addressed by package keys are
// persisted. Tokens, selection and history belong to the current session.
import type { WorkflowDraft } from '../templateDraft'
import {
  defaultGraphicCanvas,
  graphicEntries,
  reidentifyGraphics,
  type GraphicCanvasProps,
} from './graphic.ts'
export type { GraphicCanvasProps, GraphicObject, GraphicShape } from './graphic.ts'

export type Identity = { id: string; kind: 'step' | 'tool'; target?: string | null; deleted_target?: string | null }
export type ReferenceView = { template: WorkflowDraft; identities: Identity[] }
export type Locate = { kind: 'step' | 'tool' | 'chart'; id: string }
// A follow request is emitted only for a user's own activation in the main
// window (Step selection, Tool/Chart title or expand), never for reader
// navigation or programmatic expansion/selection. `identity` is the Step or
// Tool identity, or the saved Chart ID for charts.
export type FollowRequest = { version: Version; kind: Locate['kind']; identity: string; sequence: number }
export type Version = { session: number; revision: number }
export type Asset = { token: number; size: number; binding: number | null }
export type ExecutionReferences = Record<string, string[]>
export type Manifest = {
  id: string
  title: string
  category: string
  description: string
  language: string
  tags: string[]
  difficulty: string
  author?: string
  cover?: string
}
export type Wire = { manifest: Manifest; document: string; files: Record<string, Asset> }
// Reading state is window-session UI data, not part of the Example package.
export const readingKey = (id?: string | null) => id ? 'example-reading-session-' + id : ''
export type Snapshot = {
  version: Version
  reading_id?: string | null
  draft: Wire | null
  template: string | null
  saved: boolean
  warnings: string[]
  execution_references?: ExecutionReferences
  pending_execution_references?: ExecutionReferences | null
  reference_sequence?: number
  reference_view?: ReferenceView | null
  last_change?: { request: string; action: string; before: Version; after: Version } | null
}
export type Draft = Omit<Wire, 'document'> & {
  document: {
    version: number
    identities: Identity[]
    components: Block[]
  }
}
export type Edges = { top: number; right: number; bottom: number; left: number }
export type Common = {
  name?: string
  width?: number
  height?: number
  alignment?: string
  margin?: Edges
  padding?: Edges
  background?: string
  border?: { width: number; radius: number; color: string }
  visible?: boolean
}
export type Font = {
  bold?: boolean
  italic?: boolean
  strike?: boolean
  underline?: boolean
  font_size?: number
  color?: string
  highlight?: string
  script?: string
  link?: string
}
export type Paragraph = { alignment: string; spans: { text: string; style?: Font }[] }
export type Rich = {
  blocks: (
    { type: 'paragraph'; props: Paragraph } | { type: 'bullet-list' | 'ordered-list'; props: { items: Paragraph[] } }
  )[]
}
export type Table = { headers?: string[]; rows: string[][] }
export const referenceFieldOrder = {
  'step-reference': ['name', 'position', 'type', 'target', 'arguments', 'bindings'],
  'tool-reference': ['name', 'tool', 'setup'],
  'chart-reference': ['title', 'source', 'settings'],
}
export const registry = {
  heading: () =>
    ({ level: 1, text: '', alignment: 'left' }) as {
      level: number
      text: string
      alignment: string
      color?: string
      font_size?: number
    },
  'rich-text': (): Rich => ({ blocks: [{ type: 'paragraph', props: { alignment: 'left', spans: [] } }] }),
  image: () => ({ asset: '', preserve_aspect: true, alignment: 'center', caption: '' }),
  table: (): Table => ({ headers: ['', ''], rows: [['', '']] }),
  callout: () => ({ tone: 'information', title: '', text: registry['rich-text']() }),
  'code-block': () => ({ language: '', text: '' }),
  'file-attachment': () => ({ file: '', label: '' }),
  column: () => ({ gap: 12, children: [] as Block[] }),
  row: () => ({ gap: 12, widths: [] as number[], children: [] as Block[] }),
  grid: () => ({ gap: 12, columns: 2, children: [] as Block[] }),
  panel: () => ({ title: '', children: [] as Block[] }),
  divider: () => ({ color: '#94a3b8', thickness: 1 }),
  spacer: () => ({ size: 24 }),
  'step-reference': (): { identity: string; teaching_title?: string; fields: string[]; note: string; step_summary?: string } =>
    ({ identity: '', fields: [...referenceFieldOrder['step-reference']], note: '' }),
  'workflow-overview': (): { roots: string[]; teaching_title?: string; note: string } => ({ roots: [], note: '' }),
  'tool-reference': (): { identity: string; teaching_title?: string; fields: string[]; note: string } =>
    ({ identity: '', fields: [...referenceFieldOrder['tool-reference']], note: '' }),
  'chart-reference': (): { chart_id: string; teaching_title?: string; fields: string[]; note: string; expected_image?: string; expected_text?: string } => ({ chart_id: '', fields: [...referenceFieldOrder['chart-reference']], note: '' }),
  'graphic-canvas': (): GraphicCanvasProps => defaultGraphicCanvas(),
}
export type Kind = keyof typeof registry
type Content = { [K in Kind]: { type: K; props: ReturnType<(typeof registry)[K]> } }[Kind]
export type Block = { id: string; common?: Common; content: Content }
export const kinds = Object.keys(registry) as Kind[]
export const unpack = (wire: Wire): Draft => ({ ...wire, document: JSON.parse(wire.document) })
export const pack = (draft: Draft): Wire => ({ ...draft, document: JSON.stringify(draft.document) })
export const validExampleLanguage = (value: string) =>
  value.length <= 35 && value.split('-').every(part => part !== '' && !/[^a-z0-9]/i.test(part))
export const make = (type: Kind): Block => ({
  id: 'c-' + crypto.randomUUID(),
  content: { type, props: registry[type]() } as Content,
})
export function children(b: Block) {
  return 'children' in b.content.props ? b.content.props.children : undefined
}
export type Position = { parent: string; index: number }
export function flatten(blocks: Block[], visible = false, parent = '', depth = 1) {
  const result: { block: Block; parent: string; index: number; depth: number }[] = []
  blocks.forEach((block, index) => {
    if (visible && block.common?.visible === false) return
    result.push({ block, parent, index, depth })
    result.push(...flatten(children(block) ?? [], visible, block.id, depth + 1))
  })
  return result
}
export function find(d: Draft, id: string) {
  const item = flatten(d.document.components).find((x) => x.block.id === id)
  if (!item) throw Error('Missing component')
  return item.block
}
export function duplicate(block: Block) {
  const copy = structuredClone(block)
  for (const node of flatten([copy])) {
    node.block.id = 'c-' + crypto.randomUUID()
    if (node.block.content.type === 'graphic-canvas') reidentifyGraphics(node.block.content.props.objects)
  }
  return copy
}
// All drop, keyboard and menu operations use the same insertion boundaries.
// A row's width travels with its child, never with the old array index.
export function place(d: Draft, item: string | Block, target?: Position) {
  const rows = flatten(d.document.components)
  const current = typeof item === 'string' ? rows.find((x) => x.block.id === item) : null
  const block = typeof item === 'string' ? current?.block : item
  if (!block) throw Error('Missing component')
  const nested = flatten([block])
  const destination = rows.find((x) => x.block.id === target?.parent)
  if (
    target &&
    (nested.some((x) => x.block.id === target.parent || x.depth + (destination?.depth ?? 0) > 20) ||
      (!current && rows.length + nested.length > 5000))
  )
    throw Error('Invalid nesting or document limit')
  const list = (parent: string) => {
    const holder = rows.find((x) => x.block.id === parent)?.block
    const items = parent ? holder && children(holder) : d.document.components
    if (!items) throw Error('Invalid container')
    return { items, widths: holder?.content.type === 'row' ? holder.content.props.widths : undefined }
  }
  let ratio = 1
  let index = target?.index ?? 0
  if (current) {
    const source = list(current.parent)
    ratio = source.widths?.splice(current.index, 1)[0] ?? 1
    source.items.splice(current.index, 1)
    if (target?.parent === current.parent && index > current.index) index--
  }
  if (target) {
    const dest = list(target.parent)
    dest.items.splice(index, 0, block)
    dest.widths?.splice(index, 0, ratio)
  }
}
export function references(d: Draft, key: string, rename?: string, execution?: ExecutionReferences) {
  const refs: string[] = []
  const updates: (() => void)[] = []
  const visit = (owner: string, field: string | undefined, update: (key: string) => void, image = true) => {
    if (field !== key) return
    refs.push(owner)
    if (!rename) return
    if (image && imageExtension(key) !== imageExtension(rename)) throw Error('Image format mismatch')
    updates.push(() => update(rename))
  }
  visit('cover', d.manifest.cover, (k) => (d.manifest.cover = k))
  const binding = d.files[key]?.binding
  if (binding != null) {
    const uses = execution?.[binding]
    refs.push(...(uses?.length ? uses : ['Serial Send File']))
  }
  for (const {
    block: { id, content: c },
  } of flatten(d.document.components)) {
    if (c.type === 'image') visit(id, c.props.asset, (k) => (c.props.asset = k))
    if (c.type === 'file-attachment') visit(id, c.props.file, (k) => (c.props.file = k), false)
    if (c.type === 'chart-reference') visit(id, c.props.expected_image, (k) => (c.props.expected_image = k))
    if (c.type === 'graphic-canvas') {
      const bg = c.props.background
      if (bg) visit(id, bg.asset, (k) => (bg.asset = k))
      for (const { object } of graphicEntries(c.props.objects))
        if (object.shape.type === 'image') {
          const shape = object.shape
          visit(id, shape.props.asset, (k) => (shape.props.asset = k))
        }
    }
  }
  for (const update of updates) update()
  return refs
}
// A file cannot replace a directory, nor can two package paths differ
// only by case in any shared segment.
function keyOccupied(d: Draft, key: string, except?: string) {
  const parts = key.split('/')
  return Object.keys(d.files).some((existing) => {
    if (existing === except) return false
    const other = existing.split('/')
    for (let i = 0; i < Math.min(parts.length, other.length); i++) {
      if (parts[i].toLowerCase() !== other[i].toLowerCase()) return false
      if (parts[i] !== other[i]) return true
    }
    return true
  })
}
export function fileKey(filename: string, draft: Draft) {
  const name = filename.replace(/[^a-zA-Z0-9_.-]/g, '_').slice(-72).replace(/\.+$/, '_')
  let n = 0,
    key = ''
  do {
    key = 'assets/' + ++n + '-' + name
  } while (keyOccupied(draft, key))
  return key
}
export function assetKeyForToken(d: Draft, token: number) {
  return Object.keys(d.files).find((key) => d.files[key].token === token)
}
// Clipboard files preserve their bytes, not an obsolete execution binding.
export function pasteAsset(d: Draft, key: string, source: Asset, newName = false) {
  const existing = assetKeyForToken(d, source.token)
  if (existing) return existing
  const name = newName || keyOccupied(d, key) ? fileKey(key.split('/').at(-1)!, d) : key
  d.files[name] = { ...source, binding: null }
  return name
}
export function imageExtension(key: string) {
  const ext = key.split('.').at(-1)?.toLowerCase()
  return ext === 'jpeg' ? 'jpg' : ext
}

export function renameAsset(d: Draft, key: string, to: string) {
  if (key === to) return
  if (
    !/^(assets|resources)\/[a-zA-Z0-9_. /-]+$/.test(to) ||
    to.length > 240 ||
    to.split('/').some((p) => !p || p.length > 100 || /^ |[ .]$/.test(p) ||
      /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/i.test(p.split('.')[0].trimEnd())) ||
    (d.files[key].binding != null && !to.startsWith('resources/')) ||
    keyOccupied(d, to, key)
  )
    throw Error('Invalid or duplicate key')
  references(d, key, to)
  d.files[to] = d.files[key]
  delete d.files[key]
}

export function headings(blocks: Block[]) {
  const trail: { id: string; level: number }[] = []
  return flatten(blocks, true).flatMap(({ block: { id, content } }) => {
    if (content.type !== 'heading') return []
    const { level, text } = content.props
    while (trail.length && trail[trail.length - 1].level >= level) trail.pop()
    const parents = trail.map((h) => h.id)
    trail.push({ id, level })
    return [{ id, text, level, parents }]
  })
}

// The binding identity survives resource rename/replacement. A changed set
// of Workflow dependencies is a boundary for teaching history.
export function executionBindings(d: Pick<Draft, 'files'>) {
  return Object.values(d.files)
    .flatMap((f) => (f.binding == null ? [] : [f.binding]))
    .sort((a, b) => a - b)
}

export function executionFingerprint(d: Pick<Draft, 'files'>) {
  return JSON.stringify(
    Object.entries(d.files)
      .filter(([, f]) => f.binding != null)
      .map(([key, f]) => [key, f.binding, f.token])
      .sort((a, b) => String(a[0]).localeCompare(String(b[0]))),
  )
}

export type History = { past: Draft[]; current: Draft; future: Draft[]; group?: string; time?: number }
export const start = (current: Draft): History => ({ past: [], current, future: [] })
export function acceptApplied(h: History, current: Draft, previousApplied: Draft): History {
  return JSON.stringify(executionBindings(previousApplied)) !== JSON.stringify(executionBindings(current))
    ? start(current)
    : { ...h, current, group: undefined }
}
const sizes = new WeakMap<Draft, number>()
export function edit(h: History, change: (d: Draft) => void, group?: string, composing = false): History {
  const current = structuredClone(h.current)
  change(current)
  const time = Date.now()
  const merge = group && h.group === group && (composing || time - (h.time ?? 0) < 700)
  const past = merge ? h.past : [...h.past, h.current].slice(-50)
  // Limit retained structured data as well as the number of transactions.
  let left = 16_000_000
  let first = past.length
  while (first > 0) {
    const item = past[first - 1]
    const size = sizes.get(item) ?? JSON.stringify(item).length
    sizes.set(item, size)
    if (size > left && first < past.length) break
    left -= size
    first--
  }
  return { past: past.slice(first), current, future: [], group, time }
}
export function travel(h: History, redo: boolean): History {
  const from = redo ? h.future : h.past
  const current = from.at(-1)
  if (!current) return h
  return redo
    ? { current, past: [...h.past, h.current], future: from.slice(0, -1) }
    : { current, past: from.slice(0, -1), future: [...h.future, h.current] }
}
