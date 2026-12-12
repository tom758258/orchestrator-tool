import { fireEvent, render, screen, waitFor, within, act } from '@testing-library/react'
import { test, vi, expect } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import Editor from '../src/example/Editor'
import { Viewer } from '../src/example/Viewer'
import { make, renameAsset, unpack, type Snapshot, type Rich } from '../src/example/model'
import { sanitize, toTip, fromTip, richExtensions } from '../src/example/RichEditor'
import { Editor as TiptapEditor } from '@tiptap/core'

const handlers = vi.hoisted(() => new Map<string, (e: { payload: unknown }) => Promise<void>>())
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, fn: () => Promise<void>) => {
    handlers.set(name, fn)
    return () => handlers.delete(name)
  },
}))
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onCloseRequested: async () => () => {} }) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ message: vi.fn(), confirm: vi.fn() }))
const snapshot = (): Snapshot => ({
  version: { session: 1, revision: 1 },
  saved: true,
  template: null,
  warnings: [],
  draft: {
    manifest: {
      id: 'demo',
      title: 'Demo',
      category: '',
      description: '',
      difficulty: 'beginner',
      tags: [],
      language: 'en',
    },
    files: {},
    document:
      '{"version":1,"identities":[],"components":[{"id":"gap","content":{"type":"spacer","props":{"size":12.0}}}]}',
  },
})
const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }))

test('editor previews and applies a teaching draft, keeps history after apply and cancels back to the applied content', async () => {
  const initial = snapshot()
  const applied = snapshot()
  let request = ''
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return applied
    if (command === 'example_submit') {
      const submission = args as { draft: Snapshot['draft']; request: string }
      request = submission.request
      applied.draft = submission.draft
      applied.version.revision++
    }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  render(<Editor initial={initial} />)
  expect((screen.getByRole('button', { name: 'Cancel' }) as HTMLButtonElement).disabled).toBe(true)
  click('＋ Heading')
  const heading = screen.getByLabelText<HTMLTextAreaElement>('Heading')
  fireEvent.change(heading, { target: { value: '開始操作' } })
  fireEvent.keyDown(heading, { key: 'z', ctrlKey: true })
  expect(heading.value).toBe('Heading')
  fireEvent.keyDown(heading, { key: 'y', ctrlKey: true })
  expect(heading.value).toBe('開始操作')
  fireEvent.compositionStart(heading)
  fireEvent.keyDown(heading, { key: 'z', ctrlKey: true, isComposing: true })
  expect(heading.value).toBe('開始操作')
  fireEvent.compositionEnd(heading)
  click('Preview')
  expect(screen.getByRole('heading', { name: '開始操作' })).toBeTruthy()
  expect(unpack(initial.draft!).document.components).toHaveLength(1)
  click('Edit Example')
  click('Apply')
  await waitFor(() => expect(applied.version.revision).toBe(2))
  await act(async () => handlers.get('example-finish')!({
    payload: { request: 'unrelated', version: applied.version, completed: true, reset: false },
  }))
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(true)
  await act(async () => handlers.get('example-finish')!({
    payload: { request, version: applied.version, completed: true, reset: false },
  }))
  expect(unpack(applied.draft!).document.components).toHaveLength(2)
  click('Undo')
  expect((screen.getByLabelText('Heading') as HTMLTextAreaElement).value).toBe('Heading')
  click('Cancel')
  expect(screen.getByRole('heading', { name: '開始操作' })).toBeTruthy()
})
test('a lost completion can be recovered without reapplying or losing a rejected draft', async () => {
  const initial = snapshot()
  let current = initial
  const writes: string[] = []
  let request = ''
  let finished = false
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return current
    if (command !== 'example_submit') return
    const s = args as { action: string; request: string; draft: Snapshot['draft'] }
    if (s.action === 'status') {
      if (finished && s.request === request) await handlers.get('example-finish')!({
        payload: { request, version: current.version, completed: current !== initial, reset: false },
      })
      return
    }
    request = s.request
    writes.push(s.action)
    if (writes.length === 2) current = { ...initial, version: { session: 1, revision: 2 }, draft: s.draft }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  render(<Editor initial={initial} />)
  const disabled = (name: string) => screen.getByRole<HTMLButtonElement>('button', { name }).disabled
  const refocus = () => act(async () => { fireEvent.focus(window) })
  click('＋ Heading')
  click('Apply')
  await refocus()
  expect(disabled('Apply')).toBe(true)
  finished = true
  await refocus()
  expect(disabled('Apply')).toBe(false)
  expect(disabled('Cancel')).toBe(false)
  click('Apply')
  await refocus()
  expect(disabled('Apply')).toBe(false)
  expect(disabled('Cancel')).toBe(true)
  expect(unpack(current.draft!).document.components).toHaveLength(2)
  expect(writes).toEqual(['apply', 'apply'])
  await act(async () => handlers.get('example-flush')!({ payload: 'next' }))
  expect(writes.at(-1)).toBe('flush')
})

test('reader filters hidden content, numbers headings and searches visible text without showing editing controls', () => {
  const s = snapshot(),
    draft = unpack(s.draft!)
  const title = make('heading'),
    secret = make('heading')
  Object.assign(title.content.props, { text: 'Introduction' })
  Object.assign(secret.content.props, { text: 'Hidden' })
  secret.common = { visible: false }
  const code = make('code-block'), attachment = make('file-attachment'), rich = make('rich-text')
  Object.assign(code.content.props, { language: 'SCPI', text: '*IDN?' })
  Object.assign(attachment.content.props, { file: 'assets/manual.bin', label: 'Manual' })
  draft.files['assets/manual.bin'] = { token: 1, size: 3, binding: null }
  Object.assign(rich.content.props, { blocks: [{ type: 'paragraph', props: {
    alignment: 'left', spans: [{ text: 'Reference link', style: { link: 'https://example.org/' } }],
  } }] })
  const table = make('table')
  Object.assign(table.content.props, { headers: ['A', 'B'], rows: [['1', '2'], ['3', '4']] })
  const note = make('callout')
  Object.assign(note.content.props, { text: { blocks: [
    { type: 'paragraph', props: { spans: [{ text: 'Serial' }] } },
    { type: 'paragraph', props: { spans: [{ text: 'Port' }, { text: 'Name', style: { bold: true } }] } },
    { type: 'bullet-list', props: { items: [{ spans: [{ text: 'one' }] }, { spans: [{ text: 'two' }] }] } },
  ] } })
  draft.document.components = [title, secret, code, attachment, rich, table, note]
  render(<Viewer preview view={{ draft, version: s.version }} />)
  fireEvent.click(screen.getByLabelText('Number headings'))
  expect(within(screen.getByRole('navigation')).getByRole('button', { name: '1 Introduction' })).toBeTruthy()
  expect(screen.queryByText(/Hidden/)).toBeNull()
  for (const query of ['Intro', '*IDN?', 'SCPI', 'manual.bin', 'Reference link', 'PortName', 'two']) {
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: query } })
    click('Search')
    expect(screen.getByText('1 / 1')).toBeTruthy()
  }
  for (const query of ['Copy', 'Save As', 'Hidden', 'SerialPort', 'onetwo', 'B1', '12', '23', 'SCPI*IDN?']) {
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: query } })
    click('Search')
    expect(screen.getByText('0', { exact: true })).toBeTruthy()
  }
  expect(screen.queryByRole('button', { name: 'Apply' })).toBeNull()
})
test('rich text conversion retains allowed styles and pasted markup cannot embed remote content', () => {
  const style = {
    bold: true,
    italic: true,
    underline: true,
    strike: true,
    script: 'superscript',
    color: '#113344',
    highlight: '#ffff00',
    font_size: 18,
    link: 'https://example.org/',
  }
  const paragraph = { spans: [{ text: '繁體中文', style }], alignment: 'right' }
  const rich: Rich = {
    blocks: [
      { type: 'paragraph', props: paragraph },
      { type: 'ordered-list', props: { items: [paragraph] } },
    ],
  }
  expect(fromTip(toTip(rich))).toEqual(rich)
  const clean = sanitize(
    '<p onclick="go()"><img src="https://invalid.test"><script>x()</script><b>Keep</b><a href="javascript:go()">text</a><a href="https://example.org/">Link</a></p>',
  )
  expect(clean).toContain('<b>Keep</b>')
  expect(clean).toContain('href="https://example.org/"')
  expect(clean).not.toMatch(/script|onclick|invalid.test|img/)
})


test('a timed-out flush cannot release an outstanding resource upload', async () => {
  const initial = snapshot()
  let resolveUpload!: (value: unknown) => void
  const upload = new Promise((resolve) => { resolveUpload = resolve })
  let submitted: Snapshot['draft'] = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_import') return upload
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const { container } = render(<Editor initial={initial} />)
  const file = new File(['abc'], 'data.bin')
  Object.defineProperty(file, 'arrayBuffer', { value: async () => new Uint8Array([97, 98, 99]).buffer })
  fireEvent.drop(container.querySelector('main')!, { dataTransfer: { files: [file] } })
  await waitFor(() => expect(vi.mocked(invoke).mock.calls.some(([c]) => c === 'example_import')).toBe(true))
  await act(async () => handlers.get('example-flush')!({ payload: 'timed-out' }))
  await act(async () => handlers.get('example-finish')!({
    payload: { request: 'timed-out', version: initial.version, completed: false, reset: false },
  }))
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(true)
  await act(async () => resolveUpload({ token: 2, size: 3, binding: null }))
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false)
  click('Apply')
  await waitFor(() => expect(submitted?.files['assets/1-data.bin']?.token).toBe(2))
  expect(unpack(submitted!).document.components.some((b) =>
    b.content.type === 'file-attachment' && b.content.props.file === 'assets/1-data.bin',
  )).toBe(true)
})
test('failed insertion releases an uploaded file without losing current or copied resources', async () => {
  const initial = snapshot(), draft = unpack(initial.draft!)
  initial.version = { session: 77, revision: 1 }
  const attachment = make('file-attachment')
  Object.assign(attachment.content.props, { file: 'assets/keep.bin' })
  draft.files['assets/keep.bin'] = { token: 1, size: 3, binding: null }
  let parent = make('column')
  parent.common = { name: 'Deepest container' }
  for (let depth = 1; depth < 20; depth++) {
    const column = make('column')
    Object.assign(column.content.props, { children: [parent] })
    parent = column
  }
  draft.document.components = [attachment, parent]
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  let token = 1
  let submitted: Snapshot['draft'] = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_import') return { token: ++token, size: 3, binding: null }
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const { container } = render(<Editor initial={initial} />)
  click('Attachment')
  click('Copy')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  click('Deepest container')
  const file = new File(['abc'], 'data.bin')
  Object.defineProperty(file, 'arrayBuffer', { value: async () => new Uint8Array([97, 98, 99]).buffer })
  const drop = () => fireEvent.drop(container.querySelector('main')!, { dataTransfer: { files: [file] } })
  drop()
  await waitFor(() => expect(screen.getByRole('alert')).toBeTruthy())
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Cancel' }).disabled).toBe(true)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('example_retain', {
    version: initial.version, through: 2, tokens: [1],
  }))
  for (let attempt = 0; attempt < 2; attempt++) {
    click('Paste')
    expect(screen.getByRole('alert')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Deepest container', current: true })).toBeTruthy()
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  }
  click('Attachment')
  click('Paste')
  expect(screen.getAllByRole('button', { name: 'Attachment' })).toHaveLength(2)
  click('Undo')
  click('Attachment')
  drop()
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(false))
  click('Undo')
  click('Redo')
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  expect(unpack(submitted!).files).toEqual({
    'assets/keep.bin': { token: 1, size: 3, binding: null },
    'assets/1-data.bin': { token: 3, size: 3, binding: null },
  })
  expect(unpack(submitted!).document.components).toHaveLength(3)
})

test('reader restores the selected search hit when moving to another window', () => {
  localStorage.removeItem('example-reading-1')
  const s = snapshot(), draft = unpack(s.draft!)
  const first = make('heading'), second = make('heading')
  Object.assign(first.content.props, { text: 'match one' })
  Object.assign(second.content.props, { text: 'match two' })
  draft.document.components = [first, second]
  const view = { draft, version: s.version }
  const mounted = render(<Viewer view={view} />)
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'match' } })
  click('Search')
  click('Search')
  expect(screen.getByText('2 / 2')).toBeTruthy()
  mounted.unmount()
  const restored = render(<Viewer view={view} />)
  expect(screen.getByRole<HTMLInputElement>('searchbox').value).toBe('match')
  expect(screen.getByText('2 / 2')).toBeTruthy()
  expect(screen.getByRole('heading', { name: 'match two' }).closest('[data-component]')?.classList.contains('ex-hit')).toBe(true)
  click('Search')
  expect(screen.getByText('1 / 2')).toBeTruthy()
  restored.rerender(<Viewer view={{ draft: { ...draft, document: { ...draft.document, components: [second] } }, version: { ...s.version, revision: 2 } }} />)
  expect(screen.getByText('0 / 1')).toBeTruthy()
  click('Search')
  expect(screen.getByText('1 / 1')).toBeTruthy()
  restored.unmount()
  localStorage.removeItem('example-reading-1')
})
test('allowed pasted CSS becomes typed rich text, while unrelated styles cannot enter the editor', () => {
  const html = '<p style="text-align:right"><span style="color:rgb(17,51,68);font-size:12pt;background-color:#ffff00;font-weight:bold;font-style:italic;text-decoration:underline line-through;vertical-align:super;background-image:url(https://invalid.test/a.png)">繁體中文</span></p>'
  const clean = sanitize(html)
  expect(clean).not.toMatch(/background-image|invalid.test|url\(/)
  const editor = new TiptapEditor({ extensions: richExtensions(), content: clean })
  try {
    const rich = fromTip(editor.getJSON())
    expect(rich.blocks[0]).toMatchObject({
      type: 'paragraph',
      props: { alignment: 'right', spans: [{ text: '繁體中文', style: {
        bold: true, italic: true, underline: true, strike: true, script: 'superscript',
        color: '#113344', highlight: '#ffff00', font_size: 16,
      } }] },
    })
  } finally {
    editor.destroy()
  }
})

test('pasting a copied attachment after rename submits one resource and a new component ID', async () => {
  const initial = snapshot()
  const draft = unpack(initial.draft!)
  const attachment = make('file-attachment')
  Object.assign(attachment.content.props, { file: 'assets/a.bin' })
  draft.document.components = [attachment]
  draft.files['assets/a.bin'] = { token: 15, size: 3, binding: null }
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  let submitted: Snapshot['draft'] = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  render(<Editor initial={initial} />)
  click('Attachment')
  click('Copy')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  click('Resources')
  fireEvent.change(screen.getByDisplayValue('assets/a.bin'), { target: { value: 'assets/b.bin' } })
  click('Rename')
  click('Resources')
  click('Paste')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  click('Undo')
  click('Redo')
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const result = unpack(submitted!)
  expect(result.files).toEqual({ 'assets/b.bin': { token: 15, size: 3, binding: null } })
  expect(result.document.components).toHaveLength(2)
  expect(result.document.components.map((b) => b.content.props)).toEqual([
    { file: 'assets/b.bin', label: '' },
    { file: 'assets/b.bin', label: '' },
  ])
  expect(new Set(result.document.components.map((b) => b.id)).size).toBe(2)
})

test('chapter buttons and contents preserve explicit selection when scrolling cannot move further', () => {
  localStorage.removeItem('example-reading-1')
  const s = snapshot(), draft = unpack(s.draft!)
  draft.document.components = ['One', 'Two', 'Three'].map((text) => {
    const heading = make('heading')
    Object.assign(heading.content.props, { text })
    return heading
  })
  const view = { draft, version: s.version }
  const mounted = render(<Viewer view={view} />)
  const toc = (name: string) => within(screen.getByRole('navigation')).getByRole('button', { name })
  const viewport = mounted.container.querySelector<HTMLElement>('.ex-document')!
  // jsdom has no layout. Model a viewport whose scroll position is clamped.
  Object.defineProperty(viewport, 'scrollTop', { configurable: true, get: () => 0, set: () => {} })
  fireEvent.click(toc('One'))
  expect(toc('One').getAttribute('aria-current')).toBe('true')
  click('Next chapter')
  fireEvent.scroll(viewport)
  expect(toc('Two').getAttribute('aria-current')).toBe('true')
  click('Next chapter')
  fireEvent.scroll(viewport)
  expect(toc('Three').getAttribute('aria-current')).toBe('true')
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Next chapter' }).disabled).toBe(true)
  click('Previous chapter')
  expect(toc('Two').getAttribute('aria-current')).toBe('true')
  mounted.unmount()
  const restored = render(<Viewer view={view} />)
  expect(toc('Two').getAttribute('aria-current')).toBe('true')
  const scroll = restored.container.querySelector<HTMLElement>('.ex-document')!
  scroll.scrollTop += 100
  fireEvent.scroll(scroll)
  expect(toc('Three').getAttribute('aria-current')).toBe('true')
  restored.unmount()
  localStorage.removeItem('example-reading-1')
})

test('image preview requests the renamed key even when the immutable token is unchanged', () => {
  const s = snapshot(), draft = unpack(s.draft!)
  const image = make('image')
  Object.assign(image.content.props, { asset: 'assets/a.png' })
  draft.document.components = [image]
  draft.files['assets/a.png'] = { token: 15, size: 3, binding: null }
  vi.stubGlobal('IntersectionObserver', class {
    constructor(private callback: (entries: { isIntersecting: boolean }[]) => void) {}
    observe() { this.callback([{ isIntersecting: true }]) }
    disconnect() {}
  })
  vi.mocked(invoke).mockImplementation(() => new Promise<never>(() => {}))
  const mounted = render(<Viewer preview view={{ draft, version: s.version }} />)
  expect(invoke).toHaveBeenCalledWith('example_image', { token: 15, version: s.version, key: 'assets/a.png' })
  const renamed = structuredClone(draft)
  renameAsset(renamed, 'assets/a.png', 'assets/b.png')
  mounted.rerender(<Viewer preview view={{ draft: renamed, version: s.version }} />)
  expect(invoke).toHaveBeenCalledWith('example_image', { token: 15, version: s.version, key: 'assets/b.png' })
})

test('pasting a copied image whose resource is now an attachment uses a fresh clipboard token', async () => {
  const initial = snapshot(), draft = unpack(initial.draft!)
  const image = make('image')
  Object.assign(image.content.props, { asset: 'assets/a.png' })
  draft.document.components = [image]
  draft.files['assets/a.png'] = { token: 15, size: 3, binding: null }
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  let submitted: Snapshot['draft'] = null
  vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_clipboard' && (args as { tokens: number[] | null }).tokens === null)
      return { 15: { token: 16, size: 3, binding: null } }
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  render(<Editor initial={initial} />)
  click('Image')
  click('Copy')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  click('Delete')
  click('Resources')
  fireEvent.change(screen.getByDisplayValue('assets/a.png'), { target: { value: 'assets/a.bin' } })
  click('Rename')
  click('Resources')
  click('Paste')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const result = unpack(submitted!)
  expect(result.files).toEqual({
    'assets/a.bin': { token: 15, size: 3, binding: null },
    'assets/1-a.png': { token: 16, size: 3, binding: null },
  })
  expect(result.document.components).toHaveLength(1)
  expect(result.document.components[0].id).not.toBe(image.id)
  expect(result.document.components[0].content.props).toMatchObject({ asset: 'assets/1-a.png' })
})
