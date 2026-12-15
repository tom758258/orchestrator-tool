import { fireEvent, render, screen, within } from '@testing-library/react'
import { test, vi, expect } from 'vitest'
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
    constructor(public options: Record<string, unknown> = {}) {}
    set(values: Record<string, unknown>) {
      Object.assign(this, values)
      if ('data' in values) this.data = values.data
      return this
    }
    get(key: string) {
      return key === 'data' ? this.data : undefined
    }
    setCoords() {}
    calcTransformMatrix() {
      return [1, 0, 0, 1, 0, 0]
    }
  }
  class FakeCanvas {
    isDrawingMode = false
    selection = true
    backgroundColor = ''
    freeDrawingBrush: unknown
    objects: FakeObject[] = []
    active: FakeObject[] = []
    on() {}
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
    setDimensions() {}
    setZoom() {}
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
      return { x: 0, y: 0 }
    }
  }
  return {
    Canvas: FakeCanvas,
    Rect: FakeObject,
    Ellipse: FakeObject,
    Line: FakeObject,
    Path: FakeObject,
    Textbox: FakeObject,
    FabricImage: FakeObject,
    ActiveSelection: class extends FakeObject {
      constructor(public objects: FakeObject[]) {
        super()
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

test('viewer renders graphic canvas shapes as read-only SVG with stored transforms', () => {
  const initial = snapshot()
  render(<Viewer view={{ version: initial.version, draft: unpack(initial.draft!) }} preview />)
  const svg = screen.getByRole('img', { name: 'Graphic canvas' })
  expect(svg.getAttribute('viewBox')).toBe('0 0 800 600')
  const rect = svg.querySelector('rect')
  expect(rect?.getAttribute('transform')).toBe('matrix(1 0 0 1 40 30)')
  expect(rect?.getAttribute('fill')).toBe('#93c5fd')
  expect(svg.textContent).toContain('Check wiring')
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
