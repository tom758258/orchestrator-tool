import { fireEvent, render, screen, waitFor, within, act } from '@testing-library/react'
import { test, vi, expect } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import Editor from '../src/example/Editor'
import { Viewer } from '../src/example/Viewer'
import { make, unpack, type Snapshot, type Rich } from '../src/example/model'
import { sanitize, toTip, fromTip } from '../src/example/RichEditor'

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
  expect((screen.getByRole('button', { name: 'Cancel' }) as HTMLButtonElement).disabled).toBe(true)
  click('＋ Heading')
  fireEvent.change(screen.getByLabelText('Heading'), { target: { value: '開始操作' } })
  click('Preview')
  expect(screen.getByRole('heading', { name: '開始操作' })).toBeTruthy()
  expect(unpack(initial.draft!).document.components).toHaveLength(1)
  click('Edit Example')
  click('Apply')
  await waitFor(() => expect(applied.version.revision).toBe(2))
  await act(async () => handlers.get('example-finish')!({ payload: { revision: 2, completed: true } }))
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
