// Graphic Canvas model and geometry. This is the persisted Orchestrator
// format (see docs/contracts/example-components.md); the Fabric editor and
// the read-only renderer both convert through these types and helpers, and
// neither stores its own representation in the document.
export type Matrix = [number, number, number, number, number, number]
export type Point = { x: number; y: number }
export type Stroke = { color: string; width: number }
export type Paint = { fill?: string; stroke?: Stroke }
export type GraphicShape =
  | { type: 'text'; props: { text: string; width: number; font_size: number; color: string; alignment: string; bold: boolean; italic: boolean } }
  | { type: 'rectangle'; props: { width: number; height: number; radius: number; paint: Paint } }
  | { type: 'ellipse'; props: { width: number; height: number; paint: Paint } }
  | { type: 'line'; props: { start: Point; end: Point; stroke: Stroke } }
  | { type: 'arrow'; props: { start: Point; end: Point; stroke: Stroke; head_size: number } }
  | { type: 'image'; props: { asset: string; width: number; height: number } }
  | { type: 'freehand'; props: { points: Point[]; stroke: Stroke } }
  | { type: 'group'; props: { children: GraphicObject[] } }
export type GraphicTextProps = Extract<GraphicShape, { type: 'text' }>['props']
export type GraphicObject = {
  id: string
  transform: Matrix
  visible: boolean
  locked: boolean
  opacity: number
  shape: GraphicShape
}
export type GraphicCanvasProps = {
  mode: 'annotation' | 'diagram'
  width: number
  height: number
  background?: { asset: string; fit: 'contain' | 'cover' | 'stretch'; locked: boolean }
  objects: GraphicObject[]
}

// Bound each physical backing-store edge to 4096 pixels (at most 64 MiB
// of RGBA pixels per surface). This is a presentation budget, not a wire
// dimension limit. Keep one uniform scene scale, even for thin canvases.
export function graphicViewport(width: number, height: number, availableWidth: number, zoom: number, dpr: number) {
  if (![width, height, availableWidth, zoom, dpr].every((n) => Number.isFinite(n) && n > 0)) return null
  const maxEdge = Math.floor(4096 / Math.max(1, dpr))
  if (maxEdge < 1) return null
  const requested = availableWidth / width * zoom
  const scale = Math.min(requested, maxEdge / width, maxEdge / height)
  if (!Number.isFinite(scale) || scale <= 0) return null
  return { width: Math.min(maxEdge, Math.max(1, Math.ceil(width * scale))),
    height: Math.min(maxEdge, Math.max(1, Math.ceil(height * scale))), scale,
    limited: scale < requested || width * scale < 1 || height * scale < 1 }
}

export function graphicImageInitialSize(width: number, height: number) {
  const scale = Math.min(1, 320 / width, 320 / height)
  return { width: Math.max(0.01, width * scale), height: Math.max(0.01, height * scale) }
}

export const identityMatrix = (): Matrix => [1, 0, 0, 1, 0, 0]
export const translateMatrix = (x: number, y: number): Matrix => [1, 0, 0, 1, x, y]
// multiply(m, n) applies n first, then m: result(p) = m(n(p)).
export function multiplyMatrix(m: Matrix, n: Matrix): Matrix {
  return [
    m[0] * n[0] + m[2] * n[1],
    m[1] * n[0] + m[3] * n[1],
    m[0] * n[2] + m[2] * n[3],
    m[1] * n[2] + m[3] * n[3],
    m[0] * n[4] + m[2] * n[5] + m[4],
    m[1] * n[4] + m[3] * n[5] + m[5],
  ]
}
export function invertMatrix(m: Matrix): Matrix {
  // Intermediate world matrices can exceed the persisted local limits.
  // Reject only non-finite or numerically singular inversions here; callers
  // validate the resulting local matrix before committing it.
  if (!m.every(Number.isFinite)) throw Error('Invalid graphic transform')
  const det = m[0] * m[3] - m[1] * m[2]
  if (!Number.isFinite(det) || det === 0) throw Error('Invalid graphic transform')
  const inverse: Matrix = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det, 0, 0]
  inverse[4] = -(inverse[0] * m[4] + inverse[2] * m[5])
  inverse[5] = -(inverse[1] * m[4] + inverse[3] * m[5])
  if (!inverse.every(Number.isFinite)) throw Error('Invalid graphic transform')
  return inverse
}
export const applyMatrix = (m: Matrix, p: Point): Point => ({
  x: m[0] * p.x + m[2] * p.y + m[4],
  y: m[1] * p.x + m[3] * p.y + m[5],
})
export const matrixText = (m: Matrix) => `matrix(${m.join(' ')})`
// Persisted transforms must stay inside the Core contract: every element
// finite and within +/-1,000,000, with a determinant safely above zero so
// the transform remains invertible.
export function isValidGraphicMatrix(m: Matrix): boolean {
  if (!Array.isArray(m) || m.length !== 6) return false
  if (!m.every((value) => Number.isFinite(value) && Math.abs(value) <= 1_000_000)) return false
  return Math.abs(m[0] * m[3] - m[1] * m[2]) > 1e-12
}

export const newGraphicId = () => 'g-' + crypto.randomUUID()
export function makeGraphicObject(shape: GraphicShape, transform: Matrix = identityMatrix()): GraphicObject {
  return { id: newGraphicId(), transform, visible: true, locked: false, opacity: 1, shape }
}
export function defaultGraphicCanvas(): GraphicCanvasProps {
  return { mode: 'diagram', width: 800, height: 600, objects: [] }
}

export type GraphicEntry = {
  object: GraphicObject
  parent: GraphicObject | null
  ancestors: GraphicObject[]
  world: Matrix
  depth: number
}
export function graphicEntries(objects: GraphicObject[]): GraphicEntry[] {
  const result: GraphicEntry[] = []
  const visit = (list: GraphicObject[], parent: GraphicObject | null, ancestors: GraphicObject[], world: Matrix) => {
    for (const object of list) {
      const own = multiplyMatrix(world, object.transform)
      result.push({ object, parent, ancestors, world: own, depth: ancestors.length })
      if (object.shape.type === 'group') visit(object.shape.props.children, object, [...ancestors, object], own)
    }
  }
  visit(objects, null, [], identityMatrix())
  return result
}
export const findGraphic = (props: GraphicCanvasProps, id: string) =>
  graphicEntries(props.objects).find((entry) => entry.object.id === id)
// A selected node must not move if it or any ancestor/descendant is locked.
export function subtreeLocked(object: GraphicObject): boolean {
  return object.locked ||
    (object.shape.type === 'group' && object.shape.props.children.some(subtreeLocked))
}
export const graphicNodeLocked = (entry: GraphicEntry): boolean =>
  entry.ancestors.some((ancestor) => ancestor.locked) || subtreeLocked(entry.object)

// Convert a scene/world transform into the selected group's local space.
// Missing or unsafe scopes must never silently redirect an insertion to root.
export function graphicScopeTransform(
  props: GraphicCanvasProps,
  enteredId: string | undefined,
  worldTransform: Matrix,
): Matrix | null {
  const entered = enteredId ? findGraphic(props, enteredId) : undefined
  if (enteredId && (!entered || entered.object.shape.type !== 'group')) return null
  const world = entered?.world ?? identityMatrix()
  try {
    const local = multiplyMatrix(invertMatrix(world), worldTransform)
    return isValidGraphicMatrix(local) ? local : null
  } catch {
    return null
  }
}

export const graphicCount = (objects: GraphicObject[]): number =>
  objects.reduce((sum, o) => sum + 1 + (o.shape.type === 'group' ? graphicCount(o.shape.props.children) : 0), 0)
// Deepest group nesting in a list: 0 without groups, 1 for a root group.
export function graphicGroupDepth(objects: GraphicObject[]): number {
  let depth = 0
  for (const object of objects)
    if (object.shape.type === 'group') depth = Math.max(depth, 1 + graphicGroupDepth(object.shape.props.children))
  return depth
}
// The contract caps a canvas at 1,000 objects counting nested children.
export function canAddGraphicObjects(props: GraphicCanvasProps, additional: GraphicObject[]): boolean {
  return graphicCount(props.objects) + graphicCount(additional) <= 1000
}

// Check the geometry of a newly drawn leaf against the existing Core limits.
// Scope conversion separately validates its persisted transform.
export function isValidNewGraphicGeometry(shape: GraphicShape): boolean {
  const dimension = (value: number) => Number.isFinite(value) && value >= 0.01 && value <= 100_000
  const point = (value: Point) => [value.x, value.y].every((n) => Number.isFinite(n) && Math.abs(n) <= 1_000_000)
  switch (shape.type) {
    case 'rectangle':
    case 'ellipse':
    case 'image':
      return dimension(shape.props.width) && dimension(shape.props.height)
    case 'text':
      return dimension(shape.props.width) && dimension(shape.props.font_size)
    case 'line':
    case 'arrow':
      return point(shape.props.start) && point(shape.props.end)
    case 'freehand':
      return shape.props.points.length >= 2 && shape.props.points.length <= 10_000 && shape.props.points.every(point)
    case 'group':
      return false
  }
}

// Sample a Fabric freehand path, keeping the quadratic/cubic control points
// that shape each stroke instead of only the segment endpoints.
export function sampleFreehand(commands: unknown[][]): Point[] {
  const points: Point[] = []
  let current: Point | null = null
  const push = (p: Point) => {
    const last = points[points.length - 1]
    if (!last || Math.hypot(p.x - last.x, p.y - last.y) > 0.25) points.push(p)
  }
  for (const command of commands) {
    const kind = command[0]
    const numbers = command.filter((value): value is number => typeof value === 'number')
    if ((kind === 'M' || kind === 'L') && numbers.length >= 2) {
      current = { x: numbers[numbers.length - 2], y: numbers[numbers.length - 1] }
      push(current)
    } else if (kind === 'Q' && numbers.length >= 4 && current) {
      const control = { x: numbers[0], y: numbers[1] }
      const end = { x: numbers[2], y: numbers[3] }
      const length =
        Math.hypot(control.x - current.x, control.y - current.y) +
        Math.hypot(end.x - control.x, end.y - control.y)
      const steps = Math.min(64, Math.max(2, Math.ceil(length / 1.5)))
      const from = current
      for (let i = 1; i <= steps; i++) {
        const t = i / steps
        const u = 1 - t
        push({
          x: u * u * from.x + 2 * u * t * control.x + t * t * end.x,
          y: u * u * from.y + 2 * u * t * control.y + t * t * end.y,
        })
      }
      current = end
    } else if (kind === 'C' && numbers.length >= 6 && current) {
      const c1 = { x: numbers[0], y: numbers[1] }
      const c2 = { x: numbers[2], y: numbers[3] }
      const end = { x: numbers[4], y: numbers[5] }
      const length =
        Math.hypot(c1.x - current.x, c1.y - current.y) +
        Math.hypot(c2.x - c1.x, c2.y - c1.y) +
        Math.hypot(end.x - c2.x, end.y - c2.y)
      const steps = Math.min(64, Math.max(2, Math.ceil(length / 1.5)))
      const from = current
      for (let i = 1; i <= steps; i++) {
        const t = i / steps
        const u = 1 - t
        push({
          x: u ** 3 * from.x + 3 * u * u * t * c1.x + 3 * u * t * t * c2.x + t ** 3 * end.x,
          y: u ** 3 * from.y + 3 * u * u * t * c1.y + 3 * u * t * t * c2.y + t ** 3 * end.y,
        })
      }
      current = end
    }
  }
  // Distance filtering may discard the final short segment. Preserve the
  // actual endpoint before applying the existing point-count limit.
  const last = points.at(-1)
  if (current && last && (current.x !== last.x || current.y !== last.y))
    points.push(current)
  const limit = 10_000
  if (points.length <= limit) return points
  // Evenly sample exactly the permitted number, including both endpoints.
  return Array.from({ length: limit }, (_, i) =>
    points[Math.round(i * (points.length - 1) / (limit - 1))],
  )
}

// Arrow head endpoints in local coordinates, head at end.
export function arrowHead(start: Point, end: Point, headSize: number): [Point, Point] {
  const angle = Math.atan2(end.y - start.y, end.x - start.x)
  const spread = Math.PI * 0.85
  return [
    { x: end.x + headSize * Math.cos(angle + spread), y: end.y + headSize * Math.sin(angle + spread) },
    { x: end.x + headSize * Math.cos(angle - spread), y: end.y + headSize * Math.sin(angle - spread) },
  ]
}
export type Bounds = { x: number; y: number; width: number; height: number }
function pointsBounds(points: Point[]): Bounds {
  const xs = points.map((p) => p.x)
  const ys = points.map((p) => p.y)
  const x = Math.min(...xs)
  const y = Math.min(...ys)
  return { x, y, width: Math.max(...xs) - x, height: Math.max(...ys) - y }
}
// Estimated advance width of one character, in em. CJK and other wide
// characters take a full em, ASCII about 0.55em and a space 0.3em. This is
// a fallback for non-rendering geometry callers; the editor and reader
// use measured Fabric text layout. It never affects persisted data.
function graphicCharWidthEm(char: string): number {
  if (char === ' ' || char === '\t') return 0.3
  const code = char.codePointAt(0) ?? 0
  const wide =
    code >= 0x1100 &&
    (code <= 0x115f || // Hangul Jamo
      (code >= 0x2e80 && code <= 0xa4cf && code !== 0x303f) || // CJK radicals, kana, Han
      (code >= 0xac00 && code <= 0xd7a3) || // Hangul syllables
      (code >= 0xf900 && code <= 0xfaff) || // CJK compatibility ideographs
      (code >= 0xfe30 && code <= 0xfe6f) || // CJK compatibility forms
      (code >= 0xff00 && code <= 0xff60) || // fullwidth forms
      (code >= 0xffe0 && code <= 0xffe6) ||
      code >= 0x20000) // supplementary Han planes
  return wide ? 1 : 0.55
}
const isWideGraphicChar = (char: string) => graphicCharWidthEm(char) === 1
// Wrap text to a box width: manual newlines and empty lines are preserved,
// CJK text may break between any characters, other text breaks at spaces,
// and a single word wider than the box is broken by force. Spaces at a wrap
// point are dropped. This is only a non-rendering bounds estimate.
export function wrapGraphicText(text: string, width: number, fontSize: number): string[] {
  const paragraphs = text.split('\n')
  if (!(width > 0) || !(fontSize > 0) || !Number.isFinite(width) || !Number.isFinite(fontSize)) return paragraphs
  const charWidth = (char: string) => graphicCharWidthEm(char) * fontSize
  const fits = (used: number, added: number) => used + added <= width + 1e-9
  const lines: string[] = []
  for (const paragraph of paragraphs) {
    // Units are break opportunities: each wide character stands alone,
    // runs of other non-space characters form a word, spaces separate.
    const units: { text: string; space: boolean }[] = []
    for (const char of paragraph) {
      const space = char === ' ' || char === '\t'
      const last = units[units.length - 1]
      if (!space && !isWideGraphicChar(char) && last && !last.space && !isWideGraphicChar([...last.text][0]))
        last.text += char
      else if (space && last?.space) last.text += char
      else units.push({ text: char, space })
    }
    let line = ''
    let lineWidth = 0
    let pendingSpace = ''
    let pendingWidth = 0
    const flush = () => {
      lines.push(line)
      line = ''
      lineWidth = 0
      pendingSpace = ''
      pendingWidth = 0
    }
    for (const unit of units) {
      if (unit.space) {
        if (line) {
          pendingSpace = unit.text
          pendingWidth = [...unit.text].reduce((sum, char) => sum + charWidth(char), 0)
        }
        continue
      }
      const unitWidth = [...unit.text].reduce((sum, char) => sum + charWidth(char), 0)
      if (!fits(0, unitWidth)) {
        // A word wider than the box: finish the current line, then break
        // the word character by character, keeping the tail as the line.
        if (line) flush()
        else {
          pendingSpace = ''
          pendingWidth = 0
        }
        for (const char of unit.text) {
          if (line && !fits(lineWidth, charWidth(char))) flush()
          line += char
          lineWidth += charWidth(char)
        }
      } else if (fits(lineWidth, pendingWidth + unitWidth)) {
        line += pendingSpace + unit.text
        lineWidth += pendingWidth + unitWidth
      } else {
        flush()
        line = unit.text
        lineWidth = unitWidth
      }
      pendingSpace = ''
      pendingWidth = 0
    }
    lines.push(line)
  }
  return lines
}
// Local bounds before the object transform. Text height is an estimate from
// the font size and the wrapped line count; it only guides
// selection/alignment, never persisted data.
export type MeasureGraphicText = (props: GraphicTextProps) => Bounds
export function localBounds(object: GraphicObject, measureText?: MeasureGraphicText): Bounds {
  const shape = object.shape
  switch (shape.type) {
    case 'text': {
      if (measureText) return measureText(shape.props)
      const lines = wrapGraphicText(shape.props.text, shape.props.width, shape.props.font_size).length
      return { x: 0, y: 0, width: shape.props.width, height: shape.props.font_size * 1.2 * lines }
    }
    case 'rectangle':
    case 'ellipse':
    case 'image':
      return { x: 0, y: 0, width: shape.props.width, height: shape.props.height }
    case 'line':
      return pointsBounds([shape.props.start, shape.props.end])
    case 'arrow':
      return pointsBounds([
        shape.props.start,
        shape.props.end,
        ...arrowHead(shape.props.start, shape.props.end, shape.props.head_size),
      ])
    case 'freehand':
      return pointsBounds(shape.props.points)
    case 'group': {
      const boxes = shape.props.children.map((child) => worldBounds(child, child.transform, measureText))
      const x = Math.min(...boxes.map((b) => b.x))
      const y = Math.min(...boxes.map((b) => b.y))
      return {
        x,
        y,
        width: Math.max(...boxes.map((b) => b.x + b.width)) - x,
        height: Math.max(...boxes.map((b) => b.y + b.height)) - y,
      }
    }
  }
}
export function worldBounds(object: GraphicObject, world: Matrix, measureText?: MeasureGraphicText): Bounds {
  const shape = object.shape
  // Align actual transformed geometry, not the transformed corners of a
  // local axis-aligned box. For example, a diagonal line rotated horizontal
  // has no geometric height. Stroke width is excluded, as for local bounds.
  if (shape.type === 'line' || shape.type === 'arrow' || shape.type === 'freehand') {
    const points = shape.type === 'freehand' ? shape.props.points
      : shape.type === 'arrow' ? [shape.props.start, shape.props.end,
        ...arrowHead(shape.props.start, shape.props.end, shape.props.head_size)]
        : [shape.props.start, shape.props.end]
    return pointsBounds(points.map((point) => applyMatrix(world, point)))
  }
  if (shape.type === 'group') {
    const boxes = shape.props.children.map((child) =>
      worldBounds(child, multiplyMatrix(world, child.transform), measureText))
    const x = Math.min(...boxes.map((box) => box.x))
    const y = Math.min(...boxes.map((box) => box.y))
    return {
      x, y,
      width: Math.max(...boxes.map((box) => box.x + box.width)) - x,
      height: Math.max(...boxes.map((box) => box.y + box.height)) - y,
    }
  }
  if (shape.type === 'ellipse' || (shape.type === 'rectangle' && shape.props.radius > 0)) {
    const rx = shape.props.width / 2
    const ry = shape.props.height / 2
    const center = applyMatrix(world, { x: rx, y: ry })
    const radius = shape.type === 'rectangle' ? shape.props.radius : 0
    const extent = (a: number, b: number) => shape.type === 'ellipse'
      ? Math.hypot(a * rx, b * ry)
      : Math.abs(a) * (rx - radius) + Math.abs(b) * (ry - radius) + radius * Math.hypot(a, b)
    const dx = extent(world[0], world[2])
    const dy = extent(world[1], world[3])
    return { x: center.x - dx, y: center.y - dy, width: 2 * dx, height: 2 * dy }
  }
  const local = localBounds(object, measureText)
  const corners = [
    { x: local.x, y: local.y },
    { x: local.x + local.width, y: local.y },
    { x: local.x, y: local.y + local.height },
    { x: local.x + local.width, y: local.y + local.height },
  ].map((p) => applyMatrix(world, p))
  return pointsBounds(corners)
}

export function graphicAssets(props: GraphicCanvasProps): string[] {
  const keys: string[] = []
  if (props.background) keys.push(props.background.asset)
  for (const { object } of graphicEntries(props.objects))
    if (object.shape.type === 'image') keys.push(object.shape.props.asset)
  return keys
}
export function remapGraphicAssets(props: GraphicCanvasProps, remap: Map<string, string>) {
  if (props.background) props.background.asset = remap.get(props.background.asset) ?? props.background.asset
  for (const { object } of graphicEntries(props.objects))
    if (object.shape.type === 'image')
      object.shape.props.asset = remap.get(object.shape.props.asset) ?? object.shape.props.asset
}
// Fresh object IDs for a copied subtree; geometry and assets are preserved.
export function reidentifyGraphics(objects: GraphicObject[]) {
  for (const { object } of graphicEntries(objects)) object.id = newGraphicId()
}
export function duplicateGraphic(object: GraphicObject, offset = 16): GraphicObject {
  const copy = structuredClone(object)
  reidentifyGraphics([copy])
  // Keep the original transform when the offset would leave the contract
  // range, rather than producing a copy that cannot be saved.
  const shifted = multiplyMatrix(translateMatrix(offset, offset), copy.transform)
  if (isValidGraphicMatrix(shifted)) copy.transform = shifted
  return copy
}

function siblingList(props: GraphicCanvasProps, parent: GraphicObject | null): GraphicObject[] {
  if (!parent) return props.objects
  if (parent.shape.type !== 'group') throw Error('Invalid graphic parent')
  return parent.shape.props.children
}
// Move an object within its parent list. delta +1 moves toward the front.
export function reorderGraphic(props: GraphicCanvasProps, id: string, delta: number) {
  const entry = findGraphic(props, id)
  if (!entry) return
  const list = siblingList(props, entry.parent)
  const index = list.findIndex((o) => o.id === id)
  const next = index + delta
  if (index < 0 || next < 0 || next >= list.length) return
  const [moved] = list.splice(index, 1)
  list.splice(next, 0, moved)
}
export function removeGraphics(props: GraphicCanvasProps, ids: string[]) {
  const remove = (list: GraphicObject[]) => {
    for (let i = list.length - 1; i >= 0; i--) {
      if (ids.includes(list[i].id)) list.splice(i, 1)
      else if (list[i].shape.type === 'group') {
        const shape = list[i].shape
        if (shape.type === 'group') {
          remove(shape.props.children)
          // Empty groups are invalid in the contract; drop the shell too.
          if (!shape.props.children.length) list.splice(i, 1)
        }
      }
    }
  }
  remove(props.objects)
}
// Group/align operate on one sibling list, never silently discard objects
// selected in another parent or operate on an expired selection.
function selectedSiblings(props: GraphicCanvasProps, ids: string[]): GraphicEntry[] {
  const requested = new Set(ids)
  const entries = graphicEntries(props.objects).filter((entry) => requested.has(entry.object.id))
  return entries.length === requested.size && entries.length >= 2 &&
    entries.every((entry) => entry.parent === entries[0].parent) ? entries : []
}

// Group siblings under an identity local transform, preserving world geometry.
export function groupGraphics(props: GraphicCanvasProps, ids: string[], groupId = newGraphicId()): string | undefined {
  const entries = selectedSiblings(props, ids)
  if (!entries.length || graphicCount(props.objects) >= 1000) return undefined
  const selected = entries.map((entry) => entry.object)
  if (entries[0].depth + 1 + graphicGroupDepth(selected) > 20) return undefined
  const list = siblingList(props, entries[0].parent)
  const index = Math.min(...selected.map((object) => list.indexOf(object)))
  const group = { ...makeGraphicObject({ type: 'group', props: { children: selected } }), id: groupId }
  const remaining = list.filter((object) => !selected.includes(object))
  remaining.splice(index, 0, group)
  list.splice(0, list.length, ...remaining)
  return group.id
}
// Replace a group by its children, folding the group transform, opacity and
// visibility/lock state into each child so appearance is preserved.
export function ungroupGraphic(props: GraphicCanvasProps, id: string): string[] {
  const entry = findGraphic(props, id)
  if (!entry || entry.object.shape.type !== 'group') return []
  const group = entry.object
  const list = siblingList(props, entry.parent)
  const index = list.findIndex((o) => o.id === id)
  const groupShape = group.shape
  if (groupShape.type !== 'group') return []
  const children = groupShape.props.children.map((child) => ({
    ...child,
    transform: multiplyMatrix(group.transform, child.transform),
    visible: group.visible && child.visible,
    locked: group.locked || child.locked,
    opacity: group.opacity * child.opacity,
  }))
  // Folding the group transform can push a child outside the contract
  // range; refuse the whole operation instead of creating unsavable data.
  if (index < 0 || children.some((child) => !isValidGraphicMatrix(child.transform))) return []
  list.splice(index, 1, ...children)
  return children.map((c) => c.id)
}
export type AlignMode = 'left' | 'center' | 'right' | 'top' | 'middle' | 'bottom'
// Align siblings by their world bounds. The target is computed
// from every selected object, but locked objects never move; with fewer
// than two movable objects nothing changes.
export function alignGraphics(
  props: GraphicCanvasProps, ids: string[], mode: AlignMode, measureText?: MeasureGraphicText,
): 'changed' | 'unchanged' | 'rejected' {
  const entries = selectedSiblings(props, ids)
  if (entries.filter((entry) => !graphicNodeLocked(entry)).length < 2) return 'rejected'
  const boxes = entries.map((entry) => worldBounds(entry.object, entry.world, measureText))
  const target =
    mode === 'left'
      ? Math.min(...boxes.map((b) => b.x))
      : mode === 'right'
        ? Math.max(...boxes.map((b) => b.x + b.width))
        : mode === 'center'
          ? (Math.min(...boxes.map((b) => b.x)) + Math.max(...boxes.map((b) => b.x + b.width))) / 2
          : mode === 'top'
            ? Math.min(...boxes.map((b) => b.y))
            : mode === 'bottom'
              ? Math.max(...boxes.map((b) => b.y + b.height))
              : (Math.min(...boxes.map((b) => b.y)) + Math.max(...boxes.map((b) => b.y + b.height))) / 2
  const updates: { object: GraphicObject; transform: Matrix }[] = []
  for (const [i, entry] of entries.entries()) {
    if (graphicNodeLocked(entry)) continue
    const box = boxes[i]
    const dx =
      mode === 'left' ? target - box.x : mode === 'right' ? target - (box.x + box.width) : mode === 'center' ? target - (box.x + box.width / 2) : 0
    const dy =
      mode === 'top' ? target - box.y : mode === 'bottom' ? target - (box.y + box.height) : mode === 'middle' ? target - (box.y + box.height / 2) : 0
    if (!Number.isFinite(dx) || !Number.isFinite(dy)) return 'rejected'
    if (dx === 0 && dy === 0) continue
    const transform = graphicScopeTransform(props, entry.parent?.id,
      multiplyMatrix(translateMatrix(dx, dy), entry.world))
    if (!transform) return 'rejected'
    updates.push({ object: entry.object, transform })
  }
  // All-or-nothing: an invalid member cannot leave a partially aligned scene.
  for (const { object, transform } of updates) object.transform = transform
  return updates.length ? 'changed' : 'unchanged'
}
// Background placement for the fixed viewBox, given the image natural size.
export function backgroundRect(
  canvasWidth: number,
  canvasHeight: number,
  naturalWidth: number,
  naturalHeight: number,
  fit: 'contain' | 'cover' | 'stretch',
): Bounds {
  if (fit === 'stretch' || !naturalWidth || !naturalHeight)
    return { x: 0, y: 0, width: canvasWidth, height: canvasHeight }
  const scale =
    fit === 'contain'
      ? Math.min(canvasWidth / naturalWidth, canvasHeight / naturalHeight)
      : Math.max(canvasWidth / naturalWidth, canvasHeight / naturalHeight)
  const width = naturalWidth * scale
  const height = naturalHeight * scale
  return { x: (canvasWidth - width) / 2, y: (canvasHeight - height) / 2, width, height }
}
export const clampGraphicNumber = (value: number, min: number, max: number, fallback: number) =>
  Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : fallback
// A rectangle corner radius may not exceed half the smaller side.
export function clampGraphicRadius(width: number, height: number, radius: number): number {
  const limit = Math.min(width, height) / 2
  if (!(limit > 0) || Number.isNaN(radius)) return 0
  return Math.min(limit, Math.max(0, radius))
}
