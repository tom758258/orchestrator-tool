import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, test, vi, expect } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import Editor from '../src/example/Editor'
import { Viewer } from '../src/example/Viewer'
import { unpack, type Snapshot } from '../src/example/model'

// Fabric needs a real 2D canvas; geometry conversion is covered by the pure
// model tests and browser checks. Here a minimal scene double verifies the
// Editor/Inspector/Viewer wiring around it.
vi.mock('fabric', () => {
  class FakeObject {
    data: unknown
    text?: string
    isEditing = false
    visible = true
    evented = true
    selectable = true
    opacity = 1
    children?: FakeObject[]
    transformMatrix = [1, 0, 0, 1, 0, 0]
    constructor(public options: Record<string, unknown> = {}) {
      Object.assign(this, options)
    }
    set(values: Record<string, unknown> | string, value?: unknown) {
      if (typeof values === 'string') Object.assign(this, { [values]: value })
      else Object.assign(this, values)
      return this
    }
    get(key: string) {
      return key === 'data' ? this.data : undefined
    }
    setCoords() {}
    enterEditing() {
      this.isEditing = true
    }
    exitEditing() {
      this.isEditing = false
    }
    selectAll() {}
    calcTransformMatrix() {
      return this.transformMatrix
    }
  }
  class FakeRect extends FakeObject {}
  class FakeEllipse extends FakeObject {}
  class FakeTextbox extends FakeObject {
    width: number
    height: number
    fontFamily = 'Times New Roman'
    constructor(text: string, options: Record<string, unknown> = {}) {
      super(options)
      this.text = text
      this.width = Number(options.width ?? 240)
      this.height = Number(options.fontSize ?? 24) * 1.2
    }
    // This double only verifies renderer wiring and escaping, not Fabric
    // font measurement, line breaks, or native text interactions.
    toSVG() {
      const text = document.createElementNS('http://www.w3.org/2000/svg', 'text')
      const span = document.createElementNS('http://www.w3.org/2000/svg', 'tspan')
      span.setAttribute('x', String(-this.width / 2))
      span.setAttribute('y', '0')
      span.textContent = this.text ?? ''
      text.append(span)
      return new XMLSerializer().serializeToString(text)
    }
  }
  class FakeGroup extends FakeObject {
    constructor(children: FakeObject[], options: Record<string, unknown> = {}) {
      super(options)
      this.children = children
    }
  }
  class FakeCanvas {
    isDrawingMode = false
    selection = true
    backgroundColor = ''
    freeDrawingBrush: unknown
    objects: FakeObject[] = []
    active: FakeObject[] = []
    handlers = new Map<string, ((event: never) => void)[]>()
    scenePoint = { x: 0, y: 0 }
    constructor() {
      const registry = ((globalThis as Record<string, unknown>).__fakeGraphicCanvases ??= []) as unknown[]
      registry.push(this)
    }
    on(name: string, handler: (event: never) => void) {
      this.handlers.set(name, [...(this.handlers.get(name) ?? []), handler])
    }
    emit(name: string, event: unknown = {}) {
      for (const handler of this.handlers.get(name) ?? []) handler(event as never)
    }
    add(object: FakeObject) {
      this.objects.push(object)
    }
    remove(object: FakeObject) {
      this.objects = this.objects.filter((o) => o !== object)
    }
    clear() {
      this.objects = []
      this.active = []
    }
    dimensions = { width: 0, height: 0 }
    zoom = 1
    setDimensions(dimensions: { width: number; height: number }) { this.dimensions = dimensions }
    getRetinaScaling() { return 1 }
    setZoom(zoom: number) { this.zoom = zoom }
    requestRenderAll() {}
    async dispose() {}
    getActiveObjects() {
      return this.active
    }
    discardActiveObject() {
      this.active = []
    }
    setActiveObject(object: FakeObject) {
      this.active = [object]
    }
    getScenePoint() {
      return this.scenePoint
    }
  }
  return {
    Canvas: FakeCanvas,
    Rect: FakeRect,
    Ellipse: FakeEllipse,
    Line: class extends FakeObject {
      constructor(points: number[], options: Record<string, unknown> = {}) {
        super(options)
        Object.assign(this, { x1: points[0], y1: points[1], x2: points[2], y2: points[3] })
      }
    },
    Path: class extends FakeObject {
      constructor(path: string, options: Record<string, unknown> = {}) {
        super(options)
        Object.assign(this, { pathData: path })
      }
    },
    Textbox: FakeTextbox,
    FabricImage: class extends FakeObject {
      constructor(public image: HTMLImageElement, options: Record<string, unknown> = {}) {
        super(options)
      }
    },
    Group: FakeGroup,
    LayoutManager: class {
      constructor(public strategy: unknown) {}
    },
    FixedLayout: class {},
    ActiveSelection: class extends FakeObject {
      constructor(objects: FakeObject[], options: Record<string, unknown> = {}) {
        super(options)
        this.children = objects
      }
    },
    PencilBrush: class {
      color = ''
      width = 1
    },
    util: {
      qrDecompose: (m: number[]) => ({
        angle: 0,
        scaleX: m[0],
        scaleY: m[3],
        skewX: 0,
        skewY: 0,
        translateX: m[4],
        translateY: m[5],
      }),
    },
  }
})
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({
  emitTo: vi.fn(async () => {}),
  listen: async () => () => {},
}))
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ onCloseRequested: async () => () => {} }),
}))
vi.mock('@tauri-apps/plugin-dialog', () => ({ message: vi.fn(), confirm: vi.fn() }))

const documentJson = JSON.stringify({
  version: 1,
  identities: [],
  components: [
    {
      id: 'canvas-1',
      content: {
        type: 'graphic-canvas',
        props: {
          mode: 'diagram',
          width: 800,
          height: 600,
          objects: [
            {
              id: 'g-rect',
              transform: [1, 0, 0, 1, 40, 30],
              visible: true,
              locked: false,
              opacity: 1,
              shape: {
                type: 'rectangle',
                props: { width: 120, height: 80, radius: 4, paint: { fill: '#93c5fd', stroke: { color: '#1d4ed8', width: 2 } } },
              },
            },
            {
              id: 'g-text',
              transform: [1, 0, 0, 1, 60, 160],
              visible: true,
              locked: false,
              opacity: 0.9,
              shape: {
                type: 'text',
                props: { text: 'Check wiring', width: 240, font_size: 24, color: '#111827', alignment: 'left', bold: false, italic: false },
              },
            },
          ],
        },
      },
    },
  ],
})
const snapshot = (): Snapshot => ({
  version: { session: 1, revision: 1 },
  reading_id: 'graphic-test',
  saved: true,
  template: null,
  warnings: [],
  draft: {
    manifest: { id: 'demo', title: 'Demo', category: '', description: '', difficulty: 'beginner', tags: [], language: 'en' },
    files: {},
    document: documentJson,
  },
})

test('viewer renders graphic shapes and preserves the original text in read-only SVG', async () => {
  const initial = snapshot()
  const draft = unpack(initial.draft!)
  const block = draft.document.components[0]
  if (block.content.type !== 'graphic-canvas') throw Error('fixture')
  const text = block.content.props.objects[1].shape
  if (text.type !== 'text') throw Error('fixture')
  text.props.text = '  Check <wiring>\u0000 & connections\u000B 😀  '
  render(<Viewer view={{ version: initial.version, draft }} preview />)
  const svg = screen.getByRole('img', { name: 'Graphic canvas' })
  expect(svg.getAttribute('viewBox')).toBe('0 0 800 600')
  const rect = svg.querySelector('rect')
  expect(rect?.getAttribute('transform')).toBe('matrix(1 0 0 1 40 30)')
  expect(rect?.getAttribute('fill')).toBe('#93c5fd')
  expect(svg.querySelector('title')?.textContent).toBe(text.props.text)
  await waitFor(() =>
    expect(svg.querySelector('tspan')?.textContent).toBe('  Check <wiring> & connections 😀  '),
  )
  expect(svg.querySelector('script')).toBeNull()
})

test('editor and preview apply the same graphic block layout without changing the viewBox', async () => {
  const initial = snapshot()
  const draft = unpack(initial.draft!)
  const block = draft.document.components[0]
  block.common = { width: 420, height: 240, alignment: 'center', background: '#ffeeaa',
    padding: { top: 5, right: 6, bottom: 7, left: 8 },
    margin: { top: 2, right: 3, bottom: 4, left: 5 }, border: { width: 2, radius: 6, color: '#123456' } }
  draft.document.components = [{
    id: 'layout-panel',
    content: { type: 'panel', props: { title: 'Diagram panel', children: [block] } },
  }]
  initial.draft = { ...initial.draft!, document: JSON.stringify(draft.document) }
  await openGraphicEditor(initial)
  const editing = graphicRoot().querySelector<HTMLElement>('[data-component="canvas-1"]')!
  expect(editing.style.width).toBe('420px')
  expect(editing.style.minHeight).toBe('240px')
  expect(editing.style.paddingLeft).toBe('8px')
  expect(editing.style.marginLeft).toBe('5px')
  expect(editing.style.borderRadius).toBe('6px')
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  const svg = await screen.findByRole('img', { name: 'Graphic canvas' })
  const reading = svg.closest<HTMLElement>('[data-component="canvas-1"]')!
  for (const property of ['width', 'min-height', 'justify-self', 'align-self', 'padding', 'margin',
    'background-color', 'border', 'border-radius'])
    expect(reading.style.getPropertyValue(property)).toBe(editing.style.getPropertyValue(property))
  expect(svg.getAttribute('viewBox')).toBe('0 0 800 600')
})

test('editor opens the graphic tools and layers, edits object properties and undoes as one history', async () => {
  const initial = snapshot()
  const applied = snapshot()
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return applied
    if (command === 'example_submit') {
      const submission = args as { draft: Snapshot['draft'] }
      applied.draft = submission.draft
      applied.version.revision++
    }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  // The toolbox exposes the Graphic category for new canvases.
  expect(screen.getByRole('button', { name: '＋ Graphic canvas' })).toBeTruthy()
  fireEvent.click(screen.getAllByRole('button', { name: /Graphic canvas/ }).at(-1)!)
  // Tools and layers for the existing objects appear.
  expect((await screen.findAllByRole('button', { name: 'Rectangle' })).length).toBeGreaterThan(0)
  expect(screen.getByRole('button', { name: 'Freehand' })).toBeTruthy()
  const layers = screen.getByText('Layers').closest('div')!
  expect(within(layers).getByRole('button', { name: 'Text' })).toBeTruthy()
  fireEvent.click(within(layers).getByRole('button', { name: 'Rectangle' }))
  // Inspector shows canvas and selected-object properties.
  expect(screen.getByLabelText('Canvas width')).toBeTruthy()
  const opacity = screen.getByLabelText<HTMLInputElement>('Opacity')
  fireEvent.change(opacity, { target: { value: '0.5' } })
  expect(screen.getByLabelText<HTMLInputElement>('Opacity').value).toBe('0.5')
  // Hide the rectangle from the layer list, then undo both edits.
  const hideButtons = within(layers).getAllByRole('button', { name: 'Hide' })
  fireEvent.click(hideButtons[hideButtons.length - 1])
  expect(within(layers).getByRole('button', { name: 'Show' })).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
  expect(within(layers).queryByRole('button', { name: 'Show' })).toBeNull()
  // Repeating the same operation after Undo must commit again, not be
  // swallowed as a duplicate gesture.
  const hideAgain = within(layers).getAllByRole('button', { name: 'Hide' })
  fireEvent.click(hideAgain[hideAgain.length - 1])
  expect(within(layers).getByRole('button', { name: 'Show' })).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
  expect(within(layers).queryByRole('button', { name: 'Show' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Redo' }))
  expect(within(layers).getByRole('button', { name: 'Show' })).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
  // Preview renders the same content read-only.
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  expect(await screen.findByRole('img', { name: 'Graphic canvas' })).toBeTruthy()
})

test('copy and paste a graphic canvas keeps background and nested image assets with fresh object IDs', async () => {
  const initial = snapshot()
  const draft = unpack(initial.draft!)
  const block = draft.document.components[0]
  if (block.content.type !== 'graphic-canvas') throw Error('fixture')
  block.content.props.mode = 'annotation'
  block.content.props.background = { asset: 'assets/1-bg.png', fit: 'contain', locked: true }
  block.content.props.objects.push({
    id: 'g-group',
    transform: [1, 0, 0, 1, 400, 60],
    visible: true,
    locked: false,
    opacity: 1,
    shape: {
      type: 'group',
      props: {
        children: [
          {
            id: 'g-photo',
            transform: [1, 0, 0, 1, 0, 0],
            visible: true,
            locked: false,
            opacity: 1,
            shape: { type: 'image', props: { asset: 'assets/2-part.png', width: 120, height: 90 } },
          },
        ],
      },
    },
  })
  draft.files = {
    'assets/1-bg.png': { token: 11, size: 10, binding: null },
    'assets/2-part.png': { token: 12, size: 10, binding: null },
  }
  initial.draft = { ...initial.draft!, document: JSON.stringify(draft.document), files: draft.files }
  let submitted: Snapshot['draft'] = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_clipboard_marker') return true
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_image') return new Uint8Array([137, 80, 78, 71]).buffer
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const { act } = await import('@testing-library/react')
  render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  fireEvent.click(screen.getAllByRole('button', { name: /Graphic canvas/ }).at(-1)!)
  await act(async () => { fireEvent.click(screen.getAllByRole('button', { name: 'Copy' })[0]) })
  await act(async () => { fireEvent.click(screen.getAllByRole('button', { name: 'Paste' })[0]) })
  fireEvent.click(screen.getByRole('button', { name: 'Apply' }))
  const result = unpack(submitted!)
  const canvases = result.document.components.filter((b) => b.content.type === 'graphic-canvas')
  expect(canvases).toHaveLength(2)
  const pasted = canvases[1]
  if (pasted.content.type !== 'graphic-canvas') throw Error('pasted')
  expect(pasted.content.props.background?.asset).toBe('assets/1-bg.png')
  expect(result.files['assets/1-bg.png'].token).toBe(11)
  expect(result.files['assets/2-part.png'].token).toBe(12)
  const ids = pasted.content.props.objects.map((o) => o.id)
  expect(ids).not.toContain('g-rect')
  expect(ids).not.toContain('g-group')
})

// --- Focused interaction tests -------------------------------------------
// The fake Fabric scene records objects and event handlers, so tool-mode
// event disabling, group rendering, drawing coordinates, text editing and
// transform commits can be driven without a real 2D canvas.

type FakeSceneObject = {
  hiddenTextarea?: HTMLTextAreaElement
  data?: { graphicId?: string }
  text?: string
  isEditing: boolean
  visible: boolean
  evented: boolean
  selectable: boolean
  opacity: number
  children?: FakeSceneObject[]
  transformMatrix: number[]
  image?: HTMLImageElement
}
type FakeScene = {
  dimensions: { width: number; height: number }
  zoom: number
  objects: FakeSceneObject[]
  active: FakeSceneObject[]
  scenePoint: { x: number; y: number }
  emit: (name: string, event?: unknown) => void
}
const fakeCanvas = () =>
  ((globalThis as Record<string, unknown>).__fakeGraphicCanvases as FakeScene[]).at(-1)!
const allSceneObjects = (objects: FakeSceneObject[]): FakeSceneObject[] =>
  objects.flatMap((o) => [o, ...allSceneObjects(o.children ?? [])])
const sceneLeaf = (id: string) =>
  allSceneObjects(fakeCanvas().objects).find((o) => o.data?.graphicId === id)!
const graphicRoot = () => document.querySelector<HTMLDivElement>('[data-graphic-editor]')!
const layersPanel = () => screen.getByText('Layers').closest('div')!
const layerCount = () => layersPanel().querySelectorAll('.ex-graphic-layer').length

beforeEach(() => {
  ;(globalThis as Record<string, unknown>).__fakeGraphicCanvases = []
})

function rectObject(id: string, x: number, y: number, extra: Record<string, unknown> = {}) {
  return {
    id,
    transform: [1, 0, 0, 1, x, y],
    visible: true,
    locked: false,
    opacity: 1,
    shape: {
      type: 'rectangle',
      props: { width: 120, height: 80, radius: 4, paint: { fill: '#93c5fd', stroke: { color: '#1d4ed8', width: 2 } } },
    },
    ...extra,
  }
}
function snapshotWith(objects: unknown[], files: Record<string, unknown> = {}): Snapshot {
  const initial = snapshot()
  const draft = unpack(initial.draft!)
  const block = draft.document.components[0]
  if (block.content.type !== 'graphic-canvas') throw Error('fixture')
  block.content.props.objects = objects as never
  draft.files = files as never
  initial.draft = { ...initial.draft!, document: JSON.stringify(draft.document), files: draft.files }
  return initial
}
async function openGraphicEditor(
  initial: Snapshot,
  impl?: (command: string, args?: unknown) => unknown,
) {
  vi.stubGlobal('requestAnimationFrame', () => 0)
  vi.stubGlobal(
    'Image',
    class {
      naturalWidth = 100
      naturalHeight = 80
      onload: (() => void) | null = null
      onerror: (() => void) | null = null
      private url = ''
      get src() { return this.url }
      set src(value: string) {
        this.url = value
        queueMicrotask(() => this.onload?.())
      }
    },
  )
  let urlCount = 0
  ;(URL as unknown as Record<string, unknown>).createObjectURL = vi.fn(() => `blob:fake-${++urlCount}`)
  ;(URL as unknown as Record<string, unknown>).revokeObjectURL = vi.fn()
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    const custom = impl?.(command, args)
    if (custom !== undefined) return custom
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_clipboard_marker') return true
    if (command === 'example_image') return new Uint8Array([137, 80, 78, 71]).buffer
    if (command === 'example_import') return { token: 99, size: 1, binding: null }
    return undefined
  })
  render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  fireEvent.click(screen.getAllByRole('button', { name: /Graphic canvas/ }).at(-1)!)
  await screen.findAllByRole('button', { name: 'Rectangle' })
  await waitFor(() => expect(fakeCanvas().objects.length).toBeGreaterThan(0), { timeout: 5000 })
}

test('drawing tools disable existing object events and group opacity composites as a whole', async () => {
  const initial = snapshotWith([
    {
      id: 'g-group',
      transform: [1, 0, 0, 1, 0, 0],
      visible: true,
      locked: false,
      opacity: 0.5,
      shape: { type: 'group', props: { children: [rectObject('g-a', 10, 10), rectObject('g-b', 60, 40)] } },
    },
  ])
  await openGraphicEditor(initial)
  // The render group carries the group opacity; leaves keep their own, so
  // overlapping children are composited once like in the viewer.
  const group = fakeCanvas().objects.find((o) => o.data?.graphicId === 'g-group')!
  expect(group.opacity).toBe(0.5)
  expect(group.children?.map((o) => o.opacity)).toEqual([1, 1])
  expect(allSceneObjects(fakeCanvas().objects).every((o) => o.evented)).toBe(true)
  // A drawing tool takes events away from existing objects; Select restores.
  fireEvent.click(screen.getAllByRole('button', { name: 'Rectangle' })[0])
  expect(allSceneObjects(fakeCanvas().objects).every((o) => !o.evented && !o.selectable)).toBe(true)
  fireEvent.click(screen.getByRole('button', { name: 'Select' }))
  expect(allSceneObjects(fakeCanvas().objects).every((o) => o.evented)).toBe(true)
})

test('drawing inside a transformed group stores group-local coordinates and clamps size', async () => {
  const initial = snapshotWith([
    {
      id: 'g-group',
      transform: [1, 0, 0, 1, 200, 100],
      visible: true,
      locked: false,
      opacity: 1,
      shape: { type: 'group', props: { children: [rectObject('g-a', 0, 0)] } },
    },
  ])
  await openGraphicEditor(initial)
  fireEvent.doubleClick(within(layersPanel()).getByRole('button', { name: 'Group' }))
  fireEvent.click(screen.getAllByRole('button', { name: 'Rectangle' })[0])
  const canvas = fakeCanvas()
  canvas.scenePoint = { x: 50, y: 60 }
  act(() => canvas.emit('mouse:down', { e: {} }))
  // A purely vertical drag: width must clamp to 1, not 0.
  canvas.scenePoint = { x: 50, y: 140 }
  act(() => canvas.emit('mouse:up', { e: {} }))
  // World (50, 60) inside a group translated by (200, 100) is local (-150, -40).
  await waitFor(() =>
    expect(screen.getByLabelText<HTMLInputElement>('Position X').value).toBe('-150'),
  )
  expect(screen.getByLabelText<HTMLInputElement>('Position Y').value).toBe('-40')
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  const svg = await screen.findByRole('img', { name: 'Graphic canvas' })
  expect([...svg.querySelectorAll('rect')].map((r) => r.getAttribute('width'))).toContain('1')
})

test('switching from a nested group to a root layer resets drawing and selection scope', async () => {
  const inner = {
    ...rectObject('g-inner', 20, 30),
    shape: { type: 'group', props: { children: [rectObject('g-child', 0, 0)] } },
  }
  const outer = {
    ...rectObject('g-outer', 200, 100),
    shape: { type: 'group', props: { children: [inner] } },
  }
  const root = {
    ...rectObject('g-root', 10, 10),
    shape: { type: 'ellipse', props: { width: 100, height: 80, paint: { fill: '#93c5fd' } } },
  }
  await openGraphicEditor(snapshotWith([outer, root]))
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Rectangle' }))
  expect(graphicRoot().getAttribute('data-graphic-scope')).toBe('g-inner')
  const groups = within(layersPanel()).getAllByRole('button', { name: 'Group' })
  fireEvent.click(groups.at(-1)!)
  expect(graphicRoot().getAttribute('data-graphic-scope')).toBe('')
  await waitFor(() => expect(fakeCanvas().active[0]?.data?.graphicId).toBe('g-child'))
  fireEvent.click(groups[0])
  expect(graphicRoot().getAttribute('data-graphic-scope')).toBe('g-outer')
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Rectangle' }))
  expect(graphicRoot().getAttribute('data-graphic-scope')).toBe('g-inner')
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Ellipse' }))
  expect(graphicRoot().getAttribute('data-graphic-scope')).toBe('')
  await waitFor(() => expect(fakeCanvas().active[0]?.data?.graphicId).toBe('g-root'))
  const canvas = fakeCanvas()
  const draw = (x: number) => {
    fireEvent.click(screen.getAllByRole('button', { name: 'Rectangle' })[0])
    canvas.scenePoint = { x: 0, y: 0 }
    act(() => canvas.emit('mouse:down', { e: {} }))
    canvas.scenePoint = { x, y: 10 }
    act(() => canvas.emit('mouse:up', { e: {} }))
  }
  const count = layerCount()
  draw(100001)
  expect(layerCount()).toBe(count)
  expect(screen.getByRole('alert')).toBeTruthy()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  draw(100000)
  await waitFor(() => expect(layerCount()).toBe(count + 1))
  expect(screen.queryByRole('alert')).toBeNull()
  expect(graphicRoot().getAttribute('data-graphic-scope')).toBe('')
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  const svg = await screen.findByRole('img', { name: 'Graphic canvas' })
  expect(Array.from(svg.querySelectorAll('rect')).some((rect) =>
    rect.getAttribute('width') === '100000' && !rect.closest('g'))).toBe(true)
})

test('duplicate and paste refuse to exceed the object limit', async () => {
  const objects = Array.from({ length: 1000 }, (_, i) => rectObject('g-' + i, i % 700, Math.floor(i / 700) * 90))
  await openGraphicEditor(snapshotWith(objects))
  fireEvent.click(layersPanel().querySelector('.ex-graphic-layer button')!)
  fireEvent.click([...graphicRoot().querySelectorAll('button')].find((b) => b.textContent === 'Duplicate')!)
  await waitFor(() => expect(document.querySelector('[role="alert"]')).toBeTruthy())
  expect(layerCount()).toBe(1000)
  let marker = ''
  fireEvent.copy(graphicRoot(), {
    clipboardData: { setData: (_type: string, value: string) => (marker = value) },
  })
  expect(marker).toContain('orchestrator-graphic-objects:')
  fireEvent.paste(graphicRoot(), {
    clipboardData: {
      getData: (type: string) => (type === 'text/plain' ? marker : ''),
      files: [],
      types: ['text/plain'],
    },
  })
  expect(layerCount()).toBe(1000)
}, 30000)

test('a locked ancestor blocks nudge; an unlocked rotated group follows scene directions', async () => {
  const initial = snapshotWith([
    {
      id: 'g-group',
      transform: [0, 1, -1, 0, 200, 100],
      visible: true,
      locked: true,
      opacity: 1,
      shape: { type: 'group', props: { children: [rectObject('g-a', 10, 10)] } },
    },
  ])
  await openGraphicEditor(initial)
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Rectangle' }))
  expect(screen.getByLabelText<HTMLInputElement>('Position X').value).toBe('10')
  const lockedX = screen.getByLabelText<HTMLInputElement>('Position X')
  expect(lockedX.disabled).toBe(true)
  expect(screen.getAllByLabelText<HTMLInputElement>('Width')[0].disabled).toBe(true)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  // The locked child is selected in the model but never becomes the Fabric
  // active object, so it cannot be dragged directly or in a multi-selection.
  await waitFor(() => expect(fakeCanvas().active).toHaveLength(0))
  fireEvent.keyDown(graphicRoot(), { key: 'ArrowRight' })
  expect(screen.getByLabelText<HTMLInputElement>('Position X').value).toBe('10')
  expect(screen.getByRole('alert')).toBeTruthy()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Unlock' }))
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Rectangle' }))
  fireEvent.keyDown(graphicRoot(), { key: 'ArrowRight' })
  await waitFor(() => expect(screen.getByLabelText<HTMLInputElement>('Position Y').value).toBe('9'))
  expect(screen.getByLabelText<HTMLInputElement>('Position X').value).toBe('10')
  expect(screen.getByLabelText<HTMLInputElement>('Position X').disabled).toBe(false)
  fireEvent.change(screen.getByLabelText('Position X'), { target: { value: '20' } })
  expect(screen.getByLabelText<HTMLInputElement>('Position X').value).toBe('20')
  const childLayer = within(layersPanel()).getByRole('button', { name: 'Rectangle' }).closest('.ex-graphic-layer')!
  fireEvent.click(within(childLayer as HTMLElement).getByRole('button', { name: 'Lock' }))
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Group' }))
  expect(screen.getByLabelText<HTMLInputElement>('Position X').disabled).toBe(true)
})

test('nudging a mixed locked selection moves only the unlocked object and reports the skipped one', async () => {
  await openGraphicEditor(snapshotWith([
    rectObject('g-locked', 10, 20, { locked: true }),
    rectObject('g-movable', 100, 20),
  ]))
  const canvas = fakeCanvas()
  act(() => {
    canvas.active = [sceneLeaf('g-locked'), sceneLeaf('g-movable')]
    canvas.emit('selection:created')
  })
  fireEvent.keyDown(graphicRoot(), { key: 'ArrowRight' })
  expect(screen.getByRole('alert')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Redo' }).disabled).toBe(false)
  fireEvent.click(screen.getByRole('button', { name: 'Redo' }))
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  const svg = await screen.findByRole('img', { name: 'Graphic canvas' })
  expect(svg.querySelector('rect[transform="matrix(1 0 0 1 10 20)"]')).toBeTruthy()
  expect(svg.querySelector('rect[transform="matrix(1 0 0 1 101 20)"]')).toBeTruthy()
})

test('text edits update the draft while typing and flush before Preview', async () => {
  await openGraphicEditor(snapshot())
  const textLeaf = sceneLeaf('g-text')
  act(() => fakeCanvas().emit('text:editing:entered', { target: textLeaf }))
  textLeaf.text = 'Draft wiring'
  act(() => fakeCanvas().emit('text:changed', { target: textLeaf }))
  // Dirty state follows the first change, without waiting for blur.
  expect(await screen.findByText(/Demo \*/)).toBeTruthy()
  // Undo while the old Fabric text editing target still exists must not
  // flush that target back into the restored model during scene rebuild.
  fireEvent.keyDown(graphicRoot(), { key: 'z', ctrlKey: true })
  await waitFor(() => expect(sceneLeaf('g-text').text).toBe('Check wiring'))
  expect(screen.queryByText(/Demo \*/)).toBeNull()
  const restored = sceneLeaf('g-text')
  act(() => fakeCanvas().emit('text:editing:entered', { target: restored }))
  // A further change that Fabric has not reported yet is flushed by the
  // pointer press on Preview, before the click switches views.
  restored.text = 'Final wiring'
  fireEvent.pointerDown(screen.getByRole('button', { name: 'Preview' }))
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  const svg = await screen.findByRole('img', { name: 'Graphic canvas' })
  expect(svg.textContent).toContain('Final wiring')
})

test('a delayed existing-image reply does not write after the selection changes', async () => {
  let resolveImage: (value: ArrayBuffer) => void = () => {}
  const initial = snapshotWith(
    [rectObject('g-rect', 40, 30)],
    { 'assets/pic.png': { token: 5, size: 10, binding: null } },
  )
  await openGraphicEditor(initial, (command) =>
    command === 'example_image'
      ? new Promise<ArrayBuffer>((resolve) => (resolveImage = resolve))
      : undefined,
  )
  fireEvent.change(screen.getByLabelText('Add existing image'), {
    target: { value: 'assets/pic.png' },
  })
  // The user moves on before the preview bytes arrive.
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Rectangle' }))
  await act(async () => {
    resolveImage(new Uint8Array([137, 80, 78, 71]).buffer)
    await Promise.resolve()
    await Promise.resolve()
  })
  await waitFor(() =>
    expect((URL as unknown as Record<string, ReturnType<typeof vi.fn>>).revokeObjectURL).toHaveBeenCalled(),
  )
  expect(within(layersPanel()).queryByRole('button', { name: 'Image' })).toBeNull()
  expect(layerCount()).toBe(1)
})

test('object copy pastes only on its marker; external content still pastes as an image', async () => {
  await openGraphicEditor(snapshot())
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Rectangle' }))
  let marker = ''
  fireEvent.copy(graphicRoot(), {
    clipboardData: { setData: (_type: string, value: string) => (marker = value) },
  })
  const pasteText = (plain: string) =>
    fireEvent.paste(graphicRoot(), {
      clipboardData: {
        getData: (type: string) => (type === 'text/plain' ? plain : ''),
        files: [],
        types: ['text/plain'],
      },
    })
  // Something copied outside the editor replaced the marker: no object paste.
  pasteText('copied elsewhere')
  expect(within(layersPanel()).getAllByRole('button', { name: 'Rectangle' })).toHaveLength(1)
  // Preview unmounts the Fabric editor, not its same-canvas clipboard.
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  await screen.findByRole('img', { name: 'Graphic canvas' })
  fireEvent.click(screen.getByRole('button', { name: 'Edit Example' }))
  await waitFor(() => expect(graphicRoot()).toBeTruthy())
  pasteText(marker)
  await waitFor(() =>
    expect(within(layersPanel()).getAllByRole('button', { name: 'Rectangle' })).toHaveLength(2),
  )
  // An expired graphic marker is reported rather than silently ignored.
  pasteText('orchestrator-graphic-objects:11111111-1111-1111-1111-111111111111')
  expect(screen.getByRole('alert').textContent).toContain('Copy it again')
  // A copied screenshot goes through the editor image import instead.
  const file = new File(['x'], 'shot.png', { type: 'image/png' })
  fireEvent.paste(graphicRoot(), {
    clipboardData: { getData: () => '', files: [file], types: ['Files'] },
  })
  await waitFor(() =>
    expect(within(layersPanel()).getByRole('button', { name: 'Image' })).toBeTruthy(),
  )
  expect(within(layersPanel()).getAllByRole('button', { name: 'Rectangle' })).toHaveLength(2)
})

test('freehand sampling keeps the quadratic control point shape', async () => {
  await openGraphicEditor(snapshot())
  fireEvent.click(screen.getByRole('button', { name: 'Freehand' }))
  act(() =>
    fakeCanvas().emit('path:created', {
      path: { path: [['M', 0, 0], ['Q', 50, 100, 100, 0]] },
    }),
  )
  await waitFor(() =>
    expect(within(layersPanel()).getByRole('button', { name: 'Freehand' })).toBeTruthy(),
  )
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  const svg = await screen.findByRole('img', { name: 'Graphic canvas' })
  const points = svg.querySelector('polyline')!.getAttribute('points')!.split(' ')
  expect(points.length).toBeGreaterThan(10)
  // The curve midpoint (50, 50) proves the control point was sampled, not
  // dropped in favour of the straight segment between endpoints.
  expect(points).toContain('50,50')
})

test('one gesture reported twice makes one history entry; invalid transforms are refused', async () => {
  await openGraphicEditor(snapshot())
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Rectangle' }))
  const canvas = fakeCanvas()
  await waitFor(() => expect(canvas.active).toHaveLength(1))
  // Selection without a gesture must not write a transform or history.
  act(() => canvas.emit('mouse:up', { e: {} }))
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  // Fabric reports a gesture through both object:modified and mouse:up.
  act(() => {
    canvas.emit('object:modified', {})
    canvas.emit('mouse:up', { e: {}, transform: { actionPerformed: true } })
  })
  await waitFor(() =>
    expect(screen.getByLabelText<HTMLInputElement>('Position X').value).toBe('-60'),
  )
  fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
  await waitFor(() =>
    expect(screen.getByLabelText<HTMLInputElement>('Position X').value).toBe('40'),
  )
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  // A singular transform is refused and leaves no history behind.
  await waitFor(() => expect(fakeCanvas().active).toHaveLength(1))
  const rejected = fakeCanvas().active[0]
  rejected.transformMatrix = [0, 0, 0, 0, 0, 0]
  act(() => fakeCanvas().emit('object:modified', {}))
  // Rebuilding the scene is part of refusal; the stale Fabric object must
  // not remain displayed even though the draft never changed.
  await waitFor(() => {
    expect(fakeCanvas().active).toHaveLength(1)
    expect(fakeCanvas().active[0]).not.toBe(rejected)
  })
  expect(screen.getByLabelText<HTMLInputElement>('Position X').value).toBe('40')
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
})

test('pasting a copied group child at the root keeps its world geometry', async () => {
  const initial = snapshotWith([
    {
      id: 'g-group',
      transform: [1, 0, 0, 1, 200, 100],
      visible: true,
      locked: false,
      opacity: 1,
      shape: { type: 'group', props: { children: [rectObject('g-a', 10, 20)] } },
    },
  ])
  await openGraphicEditor(initial)
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Rectangle' }))
  let marker = ''
  fireEvent.copy(graphicRoot(), {
    clipboardData: { setData: (_type: string, value: string) => (marker = value) },
  })
  fireEvent.click(screen.getByRole('button', { name: 'Exit group' }))
  fireEvent.paste(graphicRoot(), {
    clipboardData: {
      getData: (type: string) => (type === 'text/plain' ? marker : ''),
      files: [],
      types: ['text/plain'],
    },
  })
  // World position was (210, 120); paste offsets by (16, 16) in world space.
  await waitFor(() =>
    expect(screen.getByLabelText<HTMLInputElement>('Position X').value).toBe('226'),
  )
  expect(screen.getByLabelText<HTMLInputElement>('Position Y').value).toBe('136')
})

test.each(['file', 'native mime', 'native empty'])('image paste in an entered group uses its scope (%s)', async (kind) => {
  const initial = snapshotWith([
    {
      id: 'g-group',
      transform: [1, 0, 0, 1, 200, 100],
      visible: true,
      locked: false,
      opacity: 1,
      shape: { type: 'group', props: { children: [rectObject('g-a', 0, 0)] } },
    },
  ])
  await openGraphicEditor(initial, (command) => {
    if (command === 'example_clipboard_marker') return false
    if (command === 'example_clipboard_image') return new Uint8Array([137, 80, 78, 71]).buffer
    return undefined
  })
  fireEvent.doubleClick(within(layersPanel()).getByRole('button', { name: 'Group' }))
  const file = new File(['x'], 'shot.png', { type: 'image/png' })
  fireEvent.paste(graphicRoot(), {
    clipboardData: {
      getData: () => '',
      files: kind === 'file' ? [file] : [],
      types: kind === 'file' ? ['Files'] : kind === 'native mime' ? ['image/png'] : [],
    },
  })
  const image = await within(layersPanel()).findByRole('button', { name: 'Image' })
  fireEvent.click(image)
  expect(screen.getByLabelText<HTMLInputElement>('Position X').value).toBe('-176')
  expect(screen.getByLabelText<HTMLInputElement>('Position Y').value).toBe('-76')
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  const svg = await screen.findByRole('img', { name: 'Graphic canvas' })
  await waitFor(() =>
    expect(svg.querySelector('g[transform="matrix(1 0 0 1 200 100)"] image')).toBeTruthy(),
  )
})

test('copied image tokens survive undo and a cleared redo branch before paste', async () => {
  await openGraphicEditor(snapshot())
  const file = new File(['x'], 'shot.png', { type: 'image/png' })
  fireEvent.paste(graphicRoot(), {
    clipboardData: { getData: () => '', files: [file], types: ['Files'] },
  })
  fireEvent.click(await within(layersPanel()).findByRole('button', { name: 'Image' }))
  let marker = ''
  fireEvent.copy(graphicRoot(), {
    clipboardData: { setData: (_type: string, value: string) => (marker = value) },
  })
  expect(marker).toContain('orchestrator-graphic-objects:')
  fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
  await waitFor(() => expect(within(layersPanel()).queryByRole('button', { name: 'Image' })).toBeNull())
  // An unrelated edit clears the redo entry that otherwise pins the image.
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Rectangle' }))
  fireEvent.keyDown(graphicRoot(), { key: 'ArrowRight' })
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Redo' }).disabled).toBe(true)
  vi.mocked(invoke).mockClear()
  await waitFor(() => expect(vi.mocked(invoke)).toHaveBeenCalledWith(
    'example_retain', expect.objectContaining({ tokens: expect.arrayContaining([99]) }),
  ))
  // Resources also unmounts the drawing surface. Its return must preserve
  // the clipboard lease even after the copied image left document history.
  fireEvent.click(screen.getByRole('button', { name: 'Resources' }))
  fireEvent.click(screen.getByRole('button', { name: 'Resources' }))
  await waitFor(() => expect(graphicRoot()).toBeTruthy())
  fireEvent.paste(graphicRoot(), {
    clipboardData: {
      getData: (type: string) => type === 'text/plain' ? marker : '',
      files: [],
      types: ['text/plain'],
    },
  })
  await within(layersPanel()).findByRole('button', { name: 'Image' })
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  const svg = await screen.findByRole('img', { name: 'Graphic canvas' })
  // A valid asset mapping produces a controlled image URL in the reader.
  await waitFor(() => expect(svg.querySelector('image[href^="blob:"]')).toBeTruthy())
})

test('graphic viewer reports unavailable background and nested images without hiding other shapes', async () => {
  const background = 'assets/background.png'
  const picture = 'assets/picture.png'
  const initial = snapshotWith([rectObject('g-rect', 40, 30), {
    ...rectObject('g-group', 0, 0),
    shape: { type: 'group', props: { children: [{
      ...rectObject('g-image', 20, 20),
      shape: { type: 'image', props: { asset: picture, width: 100, height: 80 } },
    }] } },
  }], {
    [background]: { token: 5, size: 10, binding: null },
    [picture]: { token: 6, size: 10, binding: null },
  })
  const draft = unpack(initial.draft!)
  const content = draft.document.components[0].content
  if (content.type !== 'graphic-canvas') throw Error('fixture')
  content.props.mode = 'annotation'
  content.props.background = { asset: background, fit: 'contain', locked: true }
  ;(URL as unknown as Record<string, unknown>).createObjectURL = vi.fn(() => 'blob:graphic-image-test')
  ;(URL as unknown as Record<string, unknown>).revokeObjectURL = vi.fn()
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_image') {
      if ((args as { key: string }).key === background) throw Error('Preview unavailable')
      return new Uint8Array([137, 80, 78, 71]).buffer
    }
  })
  render(<Viewer view={{ version: initial.version, draft }} preview />)
  const svg = screen.getByRole('img', { name: 'Graphic canvas' })
  await waitFor(() => expect(svg.querySelector('image[href="blob:graphic-image-test"]')).toBeTruthy())
  // The other failure is a decode error after successful IPC.
  fireEvent.error(svg.querySelector('image[href="blob:graphic-image-test"]')!)
  await waitFor(() => expect(svg.querySelectorAll('[role="alert"]')).toHaveLength(2))
  expect(svg.textContent).toContain(background)
  expect(svg.textContent).toContain(picture)
  expect(svg.querySelector('rect[transform="matrix(1 0 0 1 40 30)"]')).toBeTruthy()
  expect(svg.querySelectorAll('[role="alert"][data-example-search-exclude]')).toHaveLength(2)
})

test('image replacement undo and redo refresh the selected canvas without changing graphic props', async () => {
  const key = 'assets/pic.png'
  const initial = snapshotWith([{
    ...rectObject('g-group', 0, 0),
    shape: { type: 'group', props: { children: [{
      ...rectObject('g-image', 20, 20),
      shape: { type: 'image', props: { asset: key, width: 100, height: 80 } },
    }] } },
  }], { [key]: { token: 5, size: 10, binding: null } })
  const draft = unpack(initial.draft!)
  const content = draft.document.components[0].content
  if (content.type !== 'graphic-canvas') throw Error('fixture')
  content.props.mode = 'annotation'
  content.props.background = { asset: key, fit: 'contain', locked: true }
  initial.draft = { ...initial.draft!, document: JSON.stringify(draft.document) }
  await openGraphicEditor(initial)
  const initialUrl = sceneLeaf('g-image').image?.src
  expect(initialUrl).toBeTruthy()

  fireEvent.click(screen.getByRole('button', { name: 'Resources' }))
  fireEvent.click(screen.getByRole('button', { name: 'Replace' }))
  const picker = document.body.querySelector<HTMLInputElement>('input[type="file"]')!
  expect(picker).toBeTruthy()
  const file = new File(['new'], 'replacement.png', { type: 'image/png' })
  Object.defineProperty(file, 'arrayBuffer', { value: async () => new Uint8Array([137, 80, 78, 71]).buffer })
  await act(async () => {
    fireEvent.change(picker, { target: { files: [file] } })
  })
  await waitFor(() => {
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false)
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(false)
  })
  vi.mocked(invoke).mockClear()
  fireEvent.click(screen.getByRole('button', { name: 'Resources' }))
  const imageUrl = () => sceneLeaf('g-image')?.image?.src

  const expectToken = async (token: number, previousUrl: string | undefined) => {
    await waitFor(() => {
      expect(vi.mocked(invoke)).toHaveBeenCalledWith('example_image', expect.objectContaining({ token, key }))
      expect(imageUrl()).toBeTruthy()
      expect(imageUrl()).not.toBe(previousUrl)
      expect(fakeCanvas().objects[0].image?.src).toBe(imageUrl())
    })
  }
  await expectToken(99, initialUrl)
  const replacedUrl = imageUrl()
  vi.mocked(invoke).mockClear()
  fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
  await expectToken(5, replacedUrl)
  const undoneUrl = imageUrl()
  vi.mocked(invoke).mockClear()
  fireEvent.click(screen.getByRole('button', { name: 'Redo' }))
  await expectToken(99, undoneUrl)
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  const svg = await screen.findByRole('img', { name: 'Graphic canvas' })
  await waitFor(() => expect(svg.querySelectorAll('image[href^="blob:"]')).toHaveLength(2))
})

test('graphic keyboard commands stay in the focused graphic area even with no selection', async () => {
  let marker = ''
  await openGraphicEditor(snapshot(), (command, args) => {
    if (command === 'example_clipboard_marker') {
      const { request, write } = args as { request: string; write: boolean }
      if (write) marker = request
      return marker === request
    }
    return undefined
  })
  const copyGrip = document.getElementById('edit-canvas-1')!.querySelector<HTMLButtonElement>('.ex-grip')!
  copyGrip.focus()
  await act(async () => { fireEvent.keyDown(copyGrip, { key: 'c', ctrlKey: true }) })
  expect(marker).not.toBe('')
  const componentCount = screen.getAllByRole('button', { name: /Graphic canvas/ }).length
  const stage = graphicRoot().querySelector<HTMLElement>('.ex-graphic-stage')!
  fireEvent.pointerDown(stage.querySelector('canvas')!)
  expect(document.activeElement).toBe(stage)
  for (const event of [{ key: 'Delete' }, { key: 'd', ctrlKey: true }, { key: 'c', ctrlKey: true }])
    fireEvent.keyDown(document.activeElement!, event)
  expect(layerCount()).toBe(2)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  // The native empty-event fallback must reject the document marker,
  // not insert a component or create a history entry.
  await act(async () => {
    fireEvent.paste(stage, {
      clipboardData: { getData: () => '', files: [], types: [] },
    })
  })
  expect(vi.mocked(invoke)).toHaveBeenCalledWith('example_clipboard_marker',
    expect.objectContaining({ request: marker, write: false }))
  expect(screen.getByRole('alert').textContent).toContain('outside the drawing area')
  expect(screen.getAllByRole('button', { name: /Graphic canvas/ })).toHaveLength(componentCount)
  expect(layerCount()).toBe(2)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  fireEvent.paste(stage, {
    clipboardData: {
      getData: (type: string) => type === 'text/plain'
        ? 'orchestrator-example-component:' + marker : '',
      files: [], types: ['text/plain'],
    },
  })
  expect(screen.getByRole('alert').textContent).toContain('outside the drawing area')
  expect(layerCount()).toBe(2)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  fireEvent.click(within(layersPanel()).getByRole('button', { name: 'Rectangle' }))
  fireEvent.pointerDown(stage.querySelector('canvas')!)
  fireEvent.keyDown(document.activeElement!, { key: 'Delete' })
  await waitFor(() => expect(layerCount()).toBe(1))
  fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
  await waitFor(() => expect(layerCount()).toBe(2))
  const grip = document.getElementById('edit-canvas-1')!.querySelector<HTMLButtonElement>('.ex-grip')!
  grip.focus()
  fireEvent.keyDown(grip, { key: 'Delete' })
  await waitFor(() => expect(document.getElementById('edit-canvas-1')).toBeNull())
})

test('same-parent group tools operate inside an entered group and undo restores its children', async () => {
  await openGraphicEditor(snapshotWith([{
    ...rectObject('g-parent', 20, 30),
    shape: { type: 'group', props: { children: [rectObject('g-a', 10, 20), rectObject('g-b', 180, 90)] } },
  }, rectObject('g-outside', 300, 30)]))
  fireEvent.doubleClick(within(layersPanel()).getByRole('button', { name: 'Group' }))
  await waitFor(() => expect(graphicRoot().getAttribute('data-graphic-scope')).toBe('g-parent'))
  act(() => {
    fakeCanvas().active = [sceneLeaf('g-a'), sceneLeaf('g-b'), sceneLeaf('g-outside')]
    fakeCanvas().emit('selection:created')
  })
  expect(within(graphicRoot()).getByRole('alert').textContent).toContain('same group')
  const align = within(graphicRoot()).getByRole<HTMLButtonElement>('button', { name: 'Align left' })
  expect(align.disabled).toBe(false)
  fireEvent.click(align)
  const group = within(graphicRoot()).getAllByRole<HTMLButtonElement>('button', { name: 'Group' })[0]
  expect(group.disabled).toBe(false)
  fireEvent.click(group)
  await waitFor(() => expect(layerCount()).toBe(5))
  fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
  await waitFor(() => expect(layerCount()).toBe(4))
  expect(graphicRoot().getAttribute('data-graphic-scope')).toBe('g-parent')
})

test('Fabric native textarea shares history but does not undo during composition', async () => {
  await openGraphicEditor(snapshot())
  const input = document.createElement('textarea')
  document.body.append(input)
  try {
    const leaf = sceneLeaf('g-text')
    leaf.hiddenTextarea = input
    input.focus()
    act(() => fakeCanvas().emit('text:editing:entered', { target: leaf }))
    leaf.text = 'Changed'
    act(() => fakeCanvas().emit('text:changed', { target: leaf }))
    fireEvent.compositionStart(input)
    fireEvent.keyDown(input, { key: 'z', ctrlKey: true, isComposing: true })
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(false)
    fireEvent.compositionEnd(input)
    fireEvent.keyDown(input, { key: 'z', ctrlKey: true })
    await waitFor(() => expect(sceneLeaf('g-text').text).toBe('Check wiring'))
  } finally {
    input.remove()
  }
})

test('the drawing surface stays bounded on a legal narrow canvas without editing its model', async () => {
  const initial = snapshot()
  const draft = unpack(initial.draft!)
  const block = draft.document.components[0]
  if (block.content.type !== 'graphic-canvas') throw Error('fixture')
  block.content.props.width = 10
  block.content.props.height = 100000
  initial.draft = { ...initial.draft!, document: JSON.stringify(draft.document) }
  await openGraphicEditor(initial)
  const stage = graphicRoot().querySelector<HTMLElement>('.ex-graphic-stage')!
  Object.defineProperty(stage, 'clientWidth', { value: 600, configurable: true })
  act(() => { window.dispatchEvent(new Event('resize')) })
  const bounded = () => {
    const { width, height } = fakeCanvas().dimensions
    const dpr = Math.max(1, window.devicePixelRatio || 1)
    expect(width).toBeGreaterThan(0)
    expect(height).toBeGreaterThan(0)
    expect(Math.ceil(width * dpr)).toBeLessThanOrEqual(4096)
    expect(Math.ceil(height * dpr)).toBeLessThanOrEqual(4096)
    expect(fakeCanvas().zoom).toBeGreaterThan(0)
    expect(height + 1e-9).toBeGreaterThanOrEqual(100000 * fakeCanvas().zoom)
  }
  bounded()
  fireEvent.click(within(graphicRoot()).getByRole('button', { name: 'Zoom in' }))
  bounded()
  expect(within(graphicRoot()).getByRole('status').textContent).toContain('limited')
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  const svg = await screen.findByRole('img', { name: 'Graphic canvas' })
  expect(svg.getAttribute('viewBox')).toBe('0 0 10 100000')
})
