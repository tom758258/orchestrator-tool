import { fireEvent, render, screen, waitFor, within, act } from '@testing-library/react'
import { test, vi, expect } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import Editor from '../src/example/Editor'
import { Viewer } from '../src/example/Viewer'
import { make, unpack, type Snapshot, type Rich } from '../src/example/model'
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
test('reader filters hidden content, numbers headings and searches visible text without showing editing controls', () => {
  const s = snapshot(),
    draft = unpack(s.draft!)
  const title = make('heading'),
    secret = make('heading')
  Object.assign(title.content.props, { text: 'Introduction' })
  Object.assign(secret.content.props, { text: 'Hidden' })
  secret.common = { visible: false }
  draft.document.components = [title, secret]
  render(<Viewer preview view={{ draft, version: s.version }} />)
  fireEvent.click(screen.getByLabelText('Number headings'))
  expect(within(screen.getByRole('navigation')).getByRole('button', { name: '1 Introduction' })).toBeTruthy()
  expect(screen.queryByText(/Hidden/)).toBeNull()
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'Intro' } })
  click('Search')
  expect(screen.getByText('1 / 1')).toBeTruthy()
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
