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
  const det = m[0] * m[3] - m[1] * m[2]
  if (!Number.isFinite(det) || Math.abs(det) <= 1e-12) throw Error('Invalid graphic transform')
  return [
    m[3] / det,
    -m[1] / det,
    -m[2] / det,
    m[0] / det,
    (m[2] * m[5] - m[3] * m[4]) / det,
    (m[1] * m[4] - m[0] * m[5]) / det,
  ]
}
export const applyMatrix = (m: Matrix, p: Point): Point => ({
  x: m[0] * p.x + m[2] * p.y + m[4],
  y: m[1] * p.x + m[3] * p.y + m[5],
})
export const matrixText = (m: Matrix) => `matrix(${m.join(' ')})`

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
export const graphicCount = (objects: GraphicObject[]): number =>
  objects.reduce((sum, o) => sum + 1 + (o.shape.type === 'group' ? graphicCount(o.shape.props.children) : 0), 0)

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
// Local bounds before the object transform. Text height is an estimate from
// the font size; it only guides selection/alignment, never persisted data.
export function localBounds(object: GraphicObject): Bounds {
  const shape = object.shape
  switch (shape.type) {
    case 'text': {
      const lines = Math.max(1, shape.props.text.split('\n').length)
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
      const boxes = shape.props.children.map((child) => worldBounds(child, child.transform))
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
export function worldBounds(object: GraphicObject, world: Matrix): Bounds {
  const local = localBounds(object)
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
  copy.transform = multiplyMatrix(translateMatrix(offset, offset), copy.transform)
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
// Group top-level objects under an identity transform so world geometry is
// unchanged. Returns the new group id, or undefined when not groupable.
export function groupGraphics(props: GraphicCanvasProps, ids: string[], groupId = newGraphicId()): string | undefined {
  const selected = props.objects.filter((o) => ids.includes(o.id))
  if (selected.length < 2 || graphicCount(props.objects) >= 1000) return undefined
  const index = Math.min(...selected.map((o) => props.objects.indexOf(o)))
  props.objects = props.objects.filter((o) => !ids.includes(o.id))
  const group = { ...makeGraphicObject({ type: 'group', props: { children: selected } }), id: groupId }
  props.objects.splice(index, 0, group)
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
  list.splice(index, 1, ...children)
  return children.map((c) => c.id)
}
export type AlignMode = 'left' | 'center' | 'right' | 'top' | 'middle' | 'bottom'
// Align top-level objects by their world bounds.
export function alignGraphics(props: GraphicCanvasProps, ids: string[], mode: AlignMode) {
  const entries = graphicEntries(props.objects).filter((e) => !e.parent && ids.includes(e.object.id))
  if (entries.length < 2) return
  const boxes = entries.map((e) => worldBounds(e.object, e.world))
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
  entries.forEach((entry, i) => {
    const box = boxes[i]
    const dx =
      mode === 'left' ? target - box.x : mode === 'right' ? target - (box.x + box.width) : mode === 'center' ? target - (box.x + box.width / 2) : 0
    const dy =
      mode === 'top' ? target - box.y : mode === 'bottom' ? target - (box.y + box.height) : mode === 'middle' ? target - (box.y + box.height / 2) : 0
    entry.object.transform = multiplyMatrix(translateMatrix(dx, dy), entry.object.transform)
  })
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
