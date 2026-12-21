import { fireEvent, render, screen, waitFor, within, act } from '@testing-library/react'
import { useState } from 'react'
import { test, vi, expect } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import Editor from '../src/example/Editor'
import Child from '../src/example/Child'
import { I18nProvider, useI18n } from '../src/i18n/I18nProvider'
import { emitTo } from '@tauri-apps/api/event'
import { confirm, message } from '@tauri-apps/plugin-dialog'
import { Viewer } from '../src/example/Viewer'
import { make, readingKey, renameAsset, unpack, type ReferenceView, type Snapshot, type Rich } from '../src/example/model'
import RichEditor, { sanitize, toTip, fromTip, richExtensions } from '../src/example/RichEditor'
import { Editor as TiptapEditor } from '@tiptap/core'
import { clipboardMarker } from '../src/example/clipboard'
import { addBackgroundChartPanel, addChartPanel, chartPanelToSavedChart } from '../src/chartPanels'
import { readableReference, overviewStepText } from '../src/example/referenceModel'
import { translate } from '../src/i18n'
import { stepLabel } from '../src/stepPresets'

const rejectOnce = vi.hoisted(() => new Set<string>())
const handlers = vi.hoisted(() => new Map<string, (e: { payload: unknown }) => Promise<void>>())
const closeRequest = vi.hoisted(() => ({ current: undefined as undefined | ((e: { preventDefault: () => void }) => Promise<void>) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({
  emitTo: vi.fn(async () => {}),
  listen: async (name: string, fn: () => Promise<void>) => {
    if (rejectOnce.delete(name)) throw Error('Registration failed')
    handlers.set(name, fn)
    return () => { if (handlers.get(name) === fn) handlers.delete(name) }
  },
}))
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    onCloseRequested: async (handler: NonNullable<typeof closeRequest.current>) => {
      if (rejectOnce.delete('close')) throw Error('Registration failed')
      closeRequest.current = handler
      return () => { if (closeRequest.current === handler) closeRequest.current = undefined }
    },
  }),
}))
vi.mock('@tauri-apps/plugin-dialog', () => ({ message: vi.fn(), confirm: vi.fn() }))
const snapshot = (): Snapshot => ({
  version: { session: 1, revision: 1 },
  reading_id: 'test-reading',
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

// 01/06/17: Auto Follow moved into Reading settings; open the menu first
// (existing tests only knew the toolbar checkbox, which no longer exists).
const autoFollowToggle = () => {
  if (!screen.queryByRole('checkbox', { name: 'Auto Follow' }))
    fireEvent.click(screen.getByRole('button', { name: 'Reading settings' }))
  return screen.getByRole<HTMLInputElement>('checkbox', { name: 'Auto Follow' })
}

test('Chart Reference offers saved Charts with valid sources and preserves an existing unavailable target', async () => {
  const initial = snapshot()
  const draft = unpack(initial.draft!)
  const chart = make('chart-reference')
  if (chart.content.type !== 'chart-reference') throw Error('Expected Chart Reference')
  chart.common = { name: 'Original teaching' }
  chart.content.props.chart_id = 'chart-voltage'
  draft.document.components = [chart]
  const panels = addChartPanel(addChartPanel([], 'Main', ['Voltage']), 'Main', ['Current'])
  const charts = panels.map((panel, index) => chartPanelToSavedChart({ ...panel,
    persistentId: index === 0 ? 'chart-voltage' : 'chart-current', title: index === 0 ? 'Measured voltage' : 'Measured current',
  }))
  charts.push(chartPanelToSavedChart({ ...addBackgroundChartPanel(panels, 'capture', 'frequency').at(-1)!,
    persistentId: 'chart-capture', title: 'Captured frequency',
  }))
  const references = (names: string[], measurement = 'renamed-frequency'): ReferenceView => ({
    identities: [],
    template: {
      name: 'Example', tool_instances: [{ id: 'scope', tool: 'scopes', setup: {} }],
      backgrounds: [{ id: 'capture', tool_instance_id: 'scope', live_monitor: false, limit_count: null,
        scopes_measurements: [{ id: measurement, channel: 1, item: 'frequency' }] }],
      workflow: {
        interaction: { enabled: false, max_active_command_status: 1, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps: names.map((name, index) => ({
          id: `output-${index}`, type: 'output', name, page: 'Main', value: { source: 'literal', value: 1 },
        })),
      }, output_views: { charts },
    },
  })
  let current = { ...initial, draft: { ...draft, document: JSON.stringify(draft.document) }, reference_view: references(['Renamed voltage']) }
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return current
  })
  render(<Editor initial={current} />)
  const relink = () => screen.getByRole<HTMLSelectElement>('combobox', { name: 'Relink target' })
  fireEvent.click(await screen.findByRole('button', { name: 'Original teaching' }))
  expect(relink().value).toBe('chart-voltage')
  expect([...relink().options].map(option => [option.value, option.disabled])).toEqual([['chart-voltage', true]])
  click('＋ Chart reference')
  expect(screen.getByRole('alert').textContent).toMatch(/Run the Workflow.*Chart.*Output/)

  const updateSources = async (names: string[], measurement?: string) => {
    current = { ...current, reference_view: references(names, measurement) }
    await act(async () => handlers.get('example-references')!({ payload: current.version }))
  }
  await updateSources(['Renamed voltage', 'Current'])
  expect([...relink().options].map(option => [option.value, option.disabled]))
    .toEqual([['chart-voltage', true], ['chart-current', false]])
  click('＋ Chart reference')
  expect(relink().value).toBe('chart-current')
  await updateSources(['Voltage', 'Current'], 'frequency')
  click('Original teaching')
  expect(relink().value).toBe('chart-voltage')
  expect([...relink().options].map(option => [option.value, option.disabled]))
    .toEqual([['chart-voltage', false], ['chart-current', false], ['chart-capture', false]])
})

test.each([['en', 'ja'], ['ja', 'zh-TW']])('editor keeps the saved document language (%s) and validates custom codes', async (language, nextLanguage) => {
  const initial = snapshot()
  initial.draft!.manifest.language = language
  vi.mocked(invoke).mockClear().mockImplementation(async (command) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command !== 'example_submit') throw Error(command)
  })
  render(<Editor initial={initial} />)
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  const languageSelect = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Language' })
  const custom = () => screen.getByRole<HTMLInputElement>('textbox', { name: 'Language code' })
  expect(languageSelect.value).toBe(language === 'en' ? 'en' : 'custom')
  if (language === 'ja') expect(custom().value).toBe('ja')
  expect(screen.getByText('Required title shown in the library and reader.')).toBeTruthy()
  fireEvent.change(languageSelect, { target: { value: 'zh-TW' } })
  expect(screen.queryByRole('textbox', { name: 'Language code' })).toBeNull()
  click('Undo')
  expect(languageSelect.value).toBe(language === 'en' ? 'en' : 'custom')
  click('Redo')
  expect(languageSelect.value).toBe('zh-TW')

  fireEvent.change(languageSelect, { target: { value: 'custom' } })
  click('Save Example')
  expect(custom().getAttribute('aria-invalid')).toBe('true')
  expect(screen.getByRole('alert').textContent).toContain('Enter a language code')
  fireEvent.change(custom(), { target: { value: 'ja--JP' } })
  click('Save Example')
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'example_submit')).toHaveLength(0)
  fireEvent.focus(custom())
  fireEvent.change(custom(), { target: { value: 'en' } })
  fireEvent.change(custom(), { target: { value: 'en-GB' } })
  expect(custom().value).toBe('en-GB')
  fireEvent.blur(custom())
  if (nextLanguage === 'ja') fireEvent.change(custom(), { target: { value: 'ja' } })
  else fireEvent.change(languageSelect, { target: { value: nextLanguage } })
  click('Save Example')
  expect(invoke).toHaveBeenCalledWith('example_submit', expect.objectContaining({
    action: 'save', draft: expect.objectContaining({
      manifest: expect.objectContaining({ language: nextLanguage }),
    }),
  }))
})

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
  await screen.findByRole('button', { name: 'Apply' })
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
  // Candidate updates within one composition share a transaction; a new
  // composition starts another, even within the ordinary grouping window.
  fireEvent.compositionStart(heading)
  fireEvent.change(heading, { target: { value: 't' } })
  fireEvent.change(heading, { target: { value: '台' } })
  fireEvent.compositionEnd(heading)
  fireEvent.compositionStart(heading)
  fireEvent.change(heading, { target: { value: '台灣' } })
  fireEvent.compositionEnd(heading)
  click('Undo')
  expect(heading.value).toBe('台')
  click('Redo')
  expect(heading.value).toBe('台灣')
  click('Undo')
  click('Undo')
  expect(heading.value).toBe('開始操作')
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
test.each(['example-finish', 'close'])('editor waits for %s registration and retry restores draft protection', async (event) => {
  const initial = snapshot()
  rejectOnce.add(event)
  const writes: string[] = []
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_submit') {
      const { action, request } = args as { action: string; request: string }
      writes.push(action)
      await handlers.get('example-finish')!({
        payload: { request, version: initial.version, completed: false, reset: false },
      })
    }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  render(<Editor initial={initial} />)
  await screen.findByRole('alert')
  expect(screen.queryByRole('button', { name: '＋ Heading' })).toBeNull()
  click('Retry')
  await screen.findByRole('button', { name: 'Apply' })
  click('＋ Heading')
  await act(async () => { click('Apply') })
  await act(async () => handlers.get('example-flush')!({ payload: 'flush' }))
  expect(writes).toEqual(['apply', 'flush'])
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  const preventDefault = vi.fn()
  await act(async () => closeRequest.current!({ preventDefault }))
  expect(preventDefault).toHaveBeenCalledOnce()
  expect(screen.getByLabelText('Heading')).toBeTruthy()
  click('Undo')
  expect(screen.queryByLabelText('Heading')).toBeNull()
})

test('late run reads and duplicate events preserve editing history, focus recovers a missed stop', async () => {
  const initial = snapshot()
  let resolve!: (active: boolean) => void
  const delayed = new Promise<boolean>((done) => { resolve = done })
  let first = true
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === 'example_snapshot') return initial
    if (command === 'example_running') {
      if (first) { first = false; return delayed }
      return false
    }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  render(<Editor initial={initial} />)
  await waitFor(() => expect(first).toBe(false))
  const running = () => act(async () => handlers.get('example-running')!({ payload: true }))
  await running()
  await act(async () => resolve(false))
  const disabled = (name: string) => screen.getByRole<HTMLButtonElement>('button', { name }).disabled
  expect(disabled('Apply')).toBe(true)
  click('＋ Heading')
  await running()
  expect(disabled('Undo')).toBe(false)
  await act(async () => { fireEvent.focus(window) })
  expect(disabled('Apply')).toBe(false)
  expect(disabled('Undo')).toBe(true)
  expect(screen.getByLabelText('Heading')).toBeTruthy()
  click('＋ Spacer')
  await act(async () => handlers.get('example-references')!({ payload: initial.version }))
  expect(disabled('Undo')).toBe(false)
})

test.each([false, true])('a lost completion can be recovered without reapplying or losing a rejected draft (submit reply lost: %s)', async (loseReply) => {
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
    if (loseReply) throw Error('Submit reply unavailable')
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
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
  finished = false
  await act(async () => handlers.get('example-flush')!({ payload: 'next' }))
  expect(writes.at(-1)).toBe('flush')
  expect(disabled('Apply')).toBe(true)
  await refocus()
  expect(disabled('Apply')).toBe(true)
  finished = true
  await refocus()
  expect(disabled('Apply')).toBe(false)
  expect(writes).toEqual(['apply', 'apply', 'flush'])
})

test('reader filters hidden content, keeps author headings and searches visible text without showing editing controls', () => {
  const s = snapshot(),
    draft = unpack(s.draft!)
  const title = make('heading'),
    secret = make('heading')
  Object.assign(title.content.props, { text: '2. Introduction' })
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
  const key = readingKey(s.reading_id)
  localStorage.setItem(key, JSON.stringify({ query: '', anchor: title.id, offset: 0, collapsed: [], numbered: true, toc: true }))
  render(<Viewer readingId={s.reading_id} view={{ draft, version: s.version }} />)
  expect(screen.queryByLabelText('Number headings')).toBeNull()
  expect(within(screen.getByRole('navigation')).getByRole('button', { name: '2. Introduction' })).toBeTruthy()
  expect(screen.getByRole('heading', { name: '2. Introduction' })).toBeTruthy()
  localStorage.removeItem(key)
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
  await screen.findByRole('button', { name: 'Apply' })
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
test('pending resource cleanup blocks a session switch, releases on cancel or error and preserves other files', async () => {
  const initial = snapshot()
  const draft = unpack(initial.draft!)
  const unusedKey = 'assets/unused.bin'
  const keptKey = 'assets/keep.bin'
  const executionKey = 'resources/send.bin'
  draft.files = {
    [unusedKey]: { token: 1, size: 3, binding: null },
    [keptKey]: { token: 2, size: 3, binding: null },
    [executionKey]: { token: 3, size: 3, binding: 3 },
  }
  const attachment = make('file-attachment')
  Object.assign(attachment.content.props, { file: keptKey })
  draft.document.components.push(attachment)
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  let current = initial
  const submissions: { request: string; draft: Snapshot['draft'] }[] = []
  let closed = false
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return current
    if (command === 'example_submit') submissions.push(args as (typeof submissions)[number])
    if (command === 'example_close') closed = true
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  click('＋ Heading')
  click('Resources')
  const disabled = (name: string) => screen.getByRole<HTMLButtonElement>('button', { name }).disabled
  const clean = () => click('Remove unused (1)')

  // A main-window Load/New/Save uses this same flush handshake.
  let answer!: (value: boolean) => void
  vi.mocked(confirm).mockReturnValueOnce(new Promise<boolean>((resolve) => { answer = resolve }))
  clean()
  for (const name of ['Apply', 'Save Example', 'Cancel', 'Undo']) expect(disabled(name)).toBe(true)
  await act(async () => handlers.get('example-flush')!({ payload: 'switch-during-clean' }))
  await act(async () => handlers.get('example-finish')!({
    payload: { request: 'switch-during-clean', version: initial.version, completed: false, reset: false },
  }))
  const preventDefault = vi.fn()
  await act(async () => closeRequest.current!({ preventDefault }))
  expect(preventDefault).toHaveBeenCalledOnce()
  expect(closed).toBe(false)
  expect(submissions).toHaveLength(0)
  // Run notifications must not unlock a pending resource confirmation.
  await act(async () => handlers.get('example-running')!({ payload: true }))
  await act(async () => handlers.get('example-running')!({ payload: false }))
  expect(disabled('Apply')).toBe(true)
  await act(async () => answer(false))
  expect(disabled('Apply')).toBe(false)
  expect(disabled('Cancel')).toBe(false)
  expect(screen.getByDisplayValue(unusedKey)).toBeTruthy()

  vi.mocked(confirm).mockRejectedValueOnce(Error('Confirmation failed'))
  clean()
  expect((await screen.findByRole('alert')).textContent).toContain('Confirmation failed')
  expect(disabled('Apply')).toBe(false)
  expect(screen.getByDisplayValue(unusedKey)).toBeTruthy()

  vi.mocked(confirm).mockResolvedValueOnce(true)
  clean()
  await waitFor(() => expect(screen.queryByDisplayValue(unusedKey)).toBeNull())
  expect(screen.getByDisplayValue(keptKey)).toBeTruthy()
  expect(screen.getByDisplayValue(executionKey)).toBeTruthy()
  click('Undo')
  expect(screen.getByDisplayValue(unusedKey)).toBeTruthy()
  click('Redo')
  expect(screen.queryByDisplayValue(unusedKey)).toBeNull()

  // The next flush succeeds and a different Example can reuse the same key.
  await act(async () => handlers.get('example-flush')!({ payload: 'switch-after-clean' }))
  expect(submissions).toHaveLength(1)
  expect(submissions[0].request).toBe('switch-after-clean')
  expect(submissions[0].draft!.files).toEqual({
    [keptKey]: draft.files[keptKey],
    [executionKey]: draft.files[executionKey],
  })
  current = snapshot()
  current.version = { session: initial.version.session + 1, revision: initial.version.revision + 1 }
  current.draft!.files[unusedKey] = { token: 9, size: 4, binding: null }
  await act(async () => handlers.get('example-finish')!({
    payload: { request: 'switch-after-clean', version: current.version, completed: true, reset: true },
  }))
  click('Resources')
  expect(screen.getByDisplayValue(unusedKey)).toBeTruthy()
  expect(disabled('Cancel')).toBe(true)
  await act(async () => handlers.get('example-flush')!({ payload: 'verify-new-example' }))
  expect(submissions[1]).toMatchObject({ request: 'verify-new-example', draft: null })
})

test('failed native close preserves redo and copied attachment for the next apply', async () => {
  const initial = snapshot()
  let submitted: Snapshot['draft'] = null
  let released = false
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_clipboard_marker') return true
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_import') return { token: 4, size: 1, binding: null }
    if (command === 'example_close') throw Error('Cannot close')
    if (command === 'example_retain' || command === 'example_clipboard') {
      const { tokens, through } = args as { tokens: number[]; through?: number | null }
      if ((through == null || through >= 4) && !tokens.includes(4)) released = true
    }
    if (command === 'example_submit' && !released) submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  const file = new File(['a'], 'a.bin')
  Object.defineProperty(file, 'arrayBuffer', { value: async () => new Uint8Array([97]).buffer })
  await act(async () => { fireEvent.drop(screen.getByRole('main'), { dataTransfer: { files: [file] } }) })
  await act(async () => { click('Copy') })
  click('Undo')
  await act(async () => closeRequest.current!({ preventDefault: () => {} }))
  expect(screen.getByRole('alert').textContent).toContain('Cannot close')
  click('Redo')
  await act(async () => { click('Paste') })
  click('Apply')
  expect(submitted!.files['assets/1-a.bin'].token).toBe(4)
  expect(unpack(submitted!).document.components.filter(b => b.content.type === 'file-attachment')).toHaveLength(2)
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
    if (command === 'example_clipboard_marker') return true
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_import') return { token: ++token, size: 3, binding: null }
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const { container } = render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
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
    await act(async () => { click('Paste') })
    expect(screen.getByRole('alert')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Deepest container', current: true })).toBeTruthy()
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  }
  click('Attachment')
  await act(async () => { click('Paste') })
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
  localStorage.removeItem('example-reading-session-test-reading')
  const s = snapshot(), draft = unpack(s.draft!)
  const first = make('heading'), second = make('heading')
  Object.assign(first.content.props, { text: 'match one' })
  Object.assign(second.content.props, { text: 'match two' })
  draft.document.components = [first, second]
  const view = { draft, version: s.version }
  const mounted = render(<Viewer readingId={s.reading_id} view={view} />)
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'match' } })
  click('Search')
  click('Search')
  expect(screen.getByText('2 / 2')).toBeTruthy()
  mounted.unmount()
  const restored = render(<Viewer readingId={s.reading_id} view={view} />)
  expect(screen.getByRole<HTMLInputElement>('searchbox').value).toBe('match')
  expect(screen.getByText('2 / 2')).toBeTruthy()
  expect(screen.getByRole('heading', { name: 'match two' }).closest('[data-component]')?.classList.contains('ex-hit')).toBe(true)
  click('Search')
  expect(screen.getByText('1 / 2')).toBeTruthy()
  restored.rerender(<Viewer readingId={s.reading_id} view={{ draft: { ...draft, document: { ...draft.document, components: [second] } }, version: { ...s.version, revision: 2 } }} />)
  expect(screen.getByText('0 / 1')).toBeTruthy()
  click('Search')
  expect(screen.getByText('1 / 1')).toBeTruthy()
  restored.unmount()
  // A fresh application may reuse the numeric session and even the same
  // manifest ID, but a different successful open owns a different key.
  const otherId = 'another-reading'
  localStorage.removeItem('example-reading-session-' + otherId)
  const other = render(<Viewer readingId={otherId} view={view} />)
  expect(screen.getByRole<HTMLInputElement>('searchbox').value).toBe('')
  other.unmount()
  localStorage.removeItem('example-reading-session-' + otherId)
  localStorage.removeItem('example-reading-session-test-reading')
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
    if (command === 'example_clipboard_marker') return true
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  click('Attachment')
  click('Copy')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  click('Resources')
  fireEvent.change(screen.getByDisplayValue('assets/a.bin'), { target: { value: 'assets/b.bin' } })
  click('Rename')
  expect(screen.getByDisplayValue('assets/b.bin')).toBeTruthy()
  click('Undo')
  expect(screen.getByDisplayValue('assets/a.bin')).toBeTruthy()
  click('Redo')
  expect(screen.getByDisplayValue('assets/b.bin')).toBeTruthy()
  click('Cancel')
  expect(screen.getByDisplayValue('assets/a.bin')).toBeTruthy()
  fireEvent.change(screen.getByDisplayValue('assets/a.bin'), { target: { value: 'assets/b.bin' } })
  click('Rename')
  click('Resources')
  await act(async () => { click('Paste') })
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

test('an uncertain copy cannot paste a previous session attachment against the replacement clipboard', async () => {
  const makeSession = (session: number, name: string): Snapshot => {
    const s = snapshot()
    const d = unpack(s.draft!)
    const attachment = make('file-attachment')
    Object.assign(attachment.content.props, { file: 'assets/' + name + '.bin', label: name })
    d.document.components = [attachment]
    d.files['assets/' + name + '.bin'] = { token: 1, size: 4, binding: null }
    return { ...s, version: { session, revision: session }, draft: { ...d, document: JSON.stringify(d.document) } }
  }
  const first = makeSession(1, 'first')
  const second = makeSession(2, 'second')
  let current = first
  let owner = ''
  let failCopy = false
  let submitted: Snapshot['draft'] = null
  const pasteRequests: string[] = []
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_clipboard_marker') return true
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return current
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
    if (command === 'example_clipboard') {
      const { request, tokens } = args as { request: string; tokens: number[] | null }
      if (tokens !== null) {
        owner = request
        if (failCopy) throw Error('Copy reply lost')
        return {}
      }
      pasteRequests.push(request)
      if (owner !== request) throw Error('Copy the component again')
      return { 1: { token: 2, size: 4, binding: null } }
    }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const mounted = render(<Editor initial={first} />)
  await screen.findByRole('button', { name: 'Apply' })
  click('Attachment')
  click('Copy')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  const firstRequest = owner
  // The same native editor survives a main-window package replacement.
  // Model a new session in the frontend while preserving its copied block.
  mounted.unmount()
  current = second
  render(<Editor initial={second} />)
  await screen.findByRole('button', { name: 'Apply' })
  click('Attachment')
  failCopy = true
  click('Copy')
  await screen.findByText(/Copy reply lost/)
  expect(owner).not.toBe(firstRequest)
  await act(async () => { click('Paste') })
  expect(pasteRequests).toEqual([])
  expect(screen.getAllByRole('button', { name: 'Attachment' })).toHaveLength(1)
  failCopy = false
  click('Copy')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  await act(async () => { click('Paste') })
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const result = unpack(submitted!)
  expect(result.document.components).toHaveLength(2)
  expect(Object.keys(result.files)).toEqual(['assets/second.bin'])
})

test('component shortcuts respect Resources and Copy restores canvas focus after native work', async () => {
  const initial = snapshot(), draft = unpack(initial.draft!)
  const heading = make('heading'), attachment = make('file-attachment')
  Object.assign(heading.content.props, { text: 'Keep this chapter' })
  Object.assign(attachment.content.props, { file: 'assets/a.bin' })
  draft.document.components = [heading, attachment]
  draft.files['assets/a.bin'] = { token: 1, size: 4, binding: null }
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  let resolveCopy!: (value: unknown) => void
  let copyReply = new Promise((resolve) => { resolveCopy = resolve })
  let submitted: Snapshot['draft'] = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_clipboard_marker') return true
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_clipboard') return copyReply
    if (command === 'example_clipboard_image') return new ArrayBuffer(0)
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const { container } = render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  click('Heading')
  click('Resources')
  const replace = screen.getByRole('button', { name: 'Replace' })
  act(() => replace.focus())
  for (const key of [
    { key: 'Delete' }, { key: 'ArrowDown', altKey: true },
    { key: 'd', ctrlKey: true }, { key: 'c', ctrlKey: true },
  ]) fireEvent.keyDown(replace, key)
  fireEvent.paste(replace, { clipboardData: { files: [], types: [], getData: () => '' } })
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Cancel' }).disabled).toBe(true)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  expect(screen.getByRole('button', { name: 'Replace' })).toBeTruthy()
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'example_clipboard_image')).toHaveLength(0)
  fireEvent.change(screen.getByDisplayValue('assets/a.bin'), { target: { value: 'assets/b.bin' } })
  click('Rename')
  fireEvent.keyDown(screen.getByRole('button', { name: 'Replace' }), { key: 'z', ctrlKey: true })
  expect(screen.getByDisplayValue('assets/a.bin')).toBeTruthy()
  fireEvent.keyDown(screen.getByRole('button', { name: 'Replace' }), { key: 'y', ctrlKey: true })
  expect(screen.getByDisplayValue('assets/b.bin')).toBeTruthy()
  click('Resources')

  const wrapper = container.querySelector<HTMLElement>('#edit-' + heading.id)!
  act(() => wrapper.focus())
  fireEvent.keyDown(wrapper, { key: 'c', ctrlKey: true })
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(true))
  // jsdom does not move focus when inert is set; reproduce that native
  // loss while Copy is outstanding and check the actual returned focus.
  act(() => wrapper.blur())
  expect(document.activeElement).toBe(document.body)
  await act(async () => resolveCopy({}))
  expect(document.activeElement).toBe(wrapper)
  fireEvent.paste(wrapper, { clipboardData: { files: [], types: [], getData: () => '' } })
  await waitFor(() => expect(screen.getAllByRole('button', { name: 'Heading' })).toHaveLength(2))
  const keyboard = (key: string) => fireEvent.keyDown(document.activeElement!, { key, ctrlKey: true })
  expect(document.activeElement?.closest('.ex-editable')).toBeTruthy()
  keyboard('z')
  expect(screen.getAllByRole('button', { name: 'Heading' })).toHaveLength(1)
  keyboard('y')
  expect(screen.getAllByRole('button', { name: 'Heading' })).toHaveLength(2)
  keyboard('z')
  keyboard('y')
  expect(screen.getAllByRole('button', { name: 'Heading' })).toHaveLength(2)
  copyReply = new Promise((resolve) => { resolveCopy = resolve })
  act(() => wrapper.focus())
  fireEvent.keyDown(wrapper, { key: 'c', ctrlKey: true })
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(true))
  const resourcesButton = screen.getByRole('button', { name: 'Resources' })
  act(() => resourcesButton.focus())
  await act(async () => resolveCopy({}))
  expect(document.activeElement).toBe(resourcesButton)
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const result = unpack(submitted!)
  expect(result.document.components.map((b) => b.content.type)).toEqual(['heading', 'heading', 'file-attachment'])
  expect(result.document.components[0].id).toBe(heading.id)
  expect(result.document.components[1].id).not.toBe(heading.id)
  expect(Object.keys(result.files)).toEqual(['assets/b.bin'])
})

test('chapter buttons and contents preserve explicit selection when scrolling cannot move further', () => {
  localStorage.removeItem('example-reading-session-test-reading')
  const s = snapshot(), draft = unpack(s.draft!)
  draft.document.components = ['One', 'Two', 'Three'].map((text) => {
    const heading = make('heading')
    Object.assign(heading.content.props, { text })
    return heading
  })
  const view = { draft, version: s.version }
  const mounted = render(<Viewer readingId={s.reading_id} view={view} />)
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
  const restored = render(<Viewer readingId={s.reading_id} view={view} />)
  expect(toc('Two').getAttribute('aria-current')).toBe('true')
  const scroll = restored.container.querySelector<HTMLElement>('.ex-document')!
  scroll.scrollTop += 100
  fireEvent.scroll(scroll)
  expect(toc('Three').getAttribute('aria-current')).toBe('true')
  restored.unmount()
  localStorage.removeItem('example-reading-session-test-reading')
})

// 01-07/17: the docked toolbar is two shared groups, the width slider is
// replaced by narrow/medium/wide in Reading settings, and changing width
// or Auto Follow must not lose chapter, search, count or scroll position.
// Existing tests covered chapter/search/follow separately, never the
// grouping, the settings menu, or state across width changes.
test('reader toolbar groups controls and reading settings keep reading state', () => {
  localStorage.removeItem('example-reading-session-test-reading')
  const s = snapshot(), draft = unpack(s.draft!)
  draft.document.components = ['Alpha target', 'Beta target', 'Gamma'].map((text) => {
    const heading = make('heading')
    Object.assign(heading.content.props, { text })
    return heading
  })
  const view = { draft, version: s.version }
  function Harness() {
    const [width, setWidth] = useState(440)
    return <aside className="ex-dock" style={{ width }}>
      <Viewer readingId={s.reading_id} view={view} readerWidth={width} onReaderWidth={setWidth}
        tools={<><button type="button">Example Library</button><button type="button">Undock</button><button type="button">Collapse</button></>} />
    </aside>
  }
  const mounted = render(<Harness />)
  const rows = () => Array.from(mounted.container.querySelectorAll<HTMLElement>('.ex-reader-row'))
  const rowButtons = (row: HTMLElement) => within(row).getAllByRole('button').map(button => button.textContent?.trim())
  expect(rows()).toHaveLength(2)
  expect(rowButtons(rows()[0])).toEqual(['Example Library', 'Undock', 'Collapse', 'Reading settings ▾'])
  expect(rowButtons(rows()[1])).toEqual(['Contents', '‹', '›', 'Search'])
  expect(screen.getByRole('button', { name: 'Previous chapter' }).getAttribute('title')).toBe('Previous chapter')
  expect(screen.getByRole('button', { name: 'Next chapter' }).getAttribute('title')).toBe('Next chapter')
  expect(mounted.container.querySelector('input[type="range"]')).toBeNull()

  const toc = (name: string) => within(screen.getByRole('navigation')).getByRole('button', { name })
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'target' } })
  fireEvent.click(screen.getByRole('button', { name: 'Search' }))
  expect(screen.getByText('1 / 2')).toBeTruthy()
  fireEvent.click(toc('Beta target'))
  expect(toc('Beta target').getAttribute('aria-current')).toBe('true')
  const viewport = mounted.container.querySelector<HTMLElement>('.ex-document')!
  // jsdom has no layout. Model the headings so the user scroll below is
  // captured as a real reading anchor inside Beta, as in a browser.
  const headingTops = new Map(draft.document.components.map((block, index) => [block.id, index * 100]))
  for (const block of draft.document.components) {
    const element = mounted.container.querySelector<HTMLElement>(`[data-component="${block.id}"]`)!
    vi.spyOn(element, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(0, headingTops.get(block.id)! - viewport.scrollTop, 360, 40))
  }
  viewport.scrollTop = 110
  fireEvent.scroll(viewport)

  const settings = screen.getByRole<HTMLButtonElement>('button', { name: 'Reading settings' })
  fireEvent.click(settings)
  expect(settings.getAttribute('aria-expanded')).toBe('true')
  const widthSelect = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Reading width' })
  expect(Array.from(widthSelect.options).map(option => [option.value, option.textContent])).toEqual([
    ['360', 'Narrow (360 px)'], ['440', 'Medium (default, 440 px)'], ['720', 'Wide (720 px)'],
  ])
  expect(widthSelect.value).toBe('440')
  expect(screen.getByText(/step, tool, or chart selected in the main window/)).toBeTruthy()
  const dock = mounted.container.querySelector<HTMLElement>('.ex-dock')!
  for (const width of ['720', '360', '440']) {
    fireEvent.change(widthSelect, { target: { value: width } })
    expect(dock.style.width).toBe(width + 'px')
    expect(rowButtons(rows()[0])).toEqual(['Example Library', 'Undock', 'Collapse', 'Reading settings ▾'])
    expect(toc('Beta target').getAttribute('aria-current')).toBe('true')
    expect(screen.getByRole<HTMLInputElement>('searchbox').value).toBe('target')
    expect(screen.getByText('1 / 2')).toBeTruthy()
    expect(viewport.scrollTop).toBe(110)
  }

  // Esc closes and returns focus to the settings button; the choice stays.
  const toggle = autoFollowToggle()
  fireEvent.click(toggle)
  expect(toggle.checked).toBe(false)
  fireEvent.keyDown(toggle, { key: 'Escape' })
  expect(screen.queryByRole('checkbox', { name: 'Auto Follow' })).toBeNull()
  expect(document.activeElement).toBe(settings)
  expect(autoFollowToggle().checked).toBe(false)
  fireEvent.click(autoFollowToggle())
  // Clicking outside closes without changing the choice.
  fireEvent.pointerDown(document.body)
  expect(screen.queryByRole('checkbox', { name: 'Auto Follow' })).toBeNull()
  expect(autoFollowToggle().checked).toBe(true)
  fireEvent.pointerDown(document.body)
  // ArrowDown opens the menu onto its first control for keyboard use.
  settings.focus()
  fireEvent.keyDown(settings, { key: 'ArrowDown' })
  expect(document.activeElement).toBe(screen.getByRole('combobox', { name: 'Reading width' }))
  // Tabbing focus out of the menu closes it too.
  fireEvent.blur(screen.getByRole('combobox', { name: 'Reading width' }),
    { relatedTarget: screen.getByRole('button', { name: 'Contents' }) })
  expect(screen.queryByRole('combobox', { name: 'Reading width' })).toBeNull()

  // Contents and chapter arrows still work after using the settings.
  fireEvent.click(screen.getByRole('button', { name: 'Contents' }))
  expect(screen.queryByRole('navigation')).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Contents' }))
  fireEvent.click(screen.getByRole('button', { name: 'Next chapter' }))
  expect(toc('Gamma').getAttribute('aria-current')).toBe('true')
  fireEvent.click(screen.getByRole('button', { name: 'Previous chapter' }))
  expect(toc('Beta target').getAttribute('aria-current')).toBe('true')
  mounted.unmount()
  localStorage.removeItem('example-reading-session-test-reading')
})

// 05: switching width deep inside a long block keeps the same content
// at the top and round-trips. The toolbar test above only compared
// chapter/search/count with a 50px scroll, which cannot see a reflow
// skip: applying the pre-reflow pixel offset after the block shrinks
// lands in the next block. jsdom has no layout, so model the block
// height per width (1000px at 360, 400px at 720) and assert the top
// edge stays at the same fraction through the block.
test('width switch deep in a long block keeps the reading content', () => {
  localStorage.removeItem('example-reading-session-test-reading')
  const s = snapshot(), draft = unpack(s.draft!)
  const heading = make('heading')
  Object.assign(heading.content.props, { text: 'Chapter' })
  const body = make('rich-text')
  draft.document.components = [heading, body]
  const view = { draft, version: s.version }
  function Harness() {
    const [width, setWidth] = useState(360)
    return <aside className="ex-dock" style={{ width }}>
      <Viewer readingId={s.reading_id} view={view} readerWidth={width} onReaderWidth={setWidth}
        tools={<button type="button">Example Library</button>} />
    </aside>
  }
  const mounted = render(<Harness />)
  const viewport = mounted.container.querySelector<HTMLElement>('.ex-document')!
  const block = mounted.container.querySelector<HTMLElement>(`[data-component="${body.id}"]`)!
  const contentTop = 100
  const height = () => mounted.container.querySelector<HTMLElement>('.ex-dock')!.style.width === '720px' ? 400 : 1000
  vi.spyOn(viewport, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, 0, 360, 600))
  vi.spyOn(block, 'getBoundingClientRect').mockImplementation(() =>
    new DOMRect(0, contentTop - viewport.scrollTop, 360, height()))
  // Reading 85% through the block at 360px.
  viewport.scrollTop = contentTop + 850
  fireEvent.scroll(viewport)
  const fractionAtTop = () => (viewport.scrollTop - contentTop) / height()
  expect(fractionAtTop()).toBeCloseTo(0.85)
  fireEvent.click(screen.getByRole('button', { name: 'Reading settings' }))
  const widthSelect = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Reading width' })
  fireEvent.change(widthSelect, { target: { value: '720' } })
  // Same content, not the same 850px (which would be past the block).
  expect(fractionAtTop()).toBeCloseTo(0.85)
  fireEvent.change(widthSelect, { target: { value: '360' } })
  expect(fractionAtTop()).toBeCloseTo(0.85)
  expect(viewport.scrollTop).toBeCloseTo(contentTop + 850)
  mounted.unmount()
  localStorage.removeItem('example-reading-session-test-reading')
})


// 05/15/34: the stored anchor is canonical. Restores (contents toggle,
// width change) must not recapture over it: capture is not the exact
// inverse of restore at another width, in a between-block gap, or
// under a scroll clamp, so recapturing drifts the position a line per
// round trip and loses a clamped anchor entirely. jsdom has no layout
// or caret geometry, so model block geometry and the scroll clamp per
// width; real character geometry is covered by Playwright measurement.
test('reading anchor is idempotent across gaps, width round trips and scroll clamps', () => {
  localStorage.removeItem('example-reading-session-test-reading')
  const s = snapshot(), draft = unpack(s.draft!)
  const chapter = make('heading'), body = make('rich-text'), next = make('heading'), tail = make('rich-text')
  Object.assign(chapter.content.props, { text: 'Chapter' })
  Object.assign(next.content.props, { text: 'Next' })
  draft.document.components = [chapter, body, next, tail]
  const view = { draft, version: s.version }
  function Harness() {
    const [width, setWidth] = useState(440)
    return <aside className="ex-dock" style={{ width }}>
      <Viewer readingId={s.reading_id} view={view} readerWidth={width} onReaderWidth={setWidth}
        tools={<button type="button">Example Library</button>} />
    </aside>
  }
  const mounted = render(<Harness />)
  const viewport = mounted.container.querySelector<HTMLElement>('.ex-document')!
  const width = () => parseInt(mounted.container.querySelector<HTMLElement>('.ex-dock')!.style.width)
  // [contentTop, height] per block at each width; the body reflows.
  const layout = (id: string): [number, number] => {
    const bodyHeight = width() === 720 ? 400 : width() === 360 ? 1400 : 1000
    const tailHeight = width() === 720 ? 200 : 1000
    if (id === chapter.id) return [0, 40]
    if (id === body.id) return [50, bodyHeight]
    if (id === next.id) return [70 + bodyHeight, 40]
    return [120 + bodyHeight, tailHeight]
  }
  const total = () => { const [top, height] = layout(tail.id); return top + height }
  let scroll = 0
  Object.defineProperty(viewport, 'scrollTop', { configurable: true,
    get: () => scroll,
    set: (value: number) => { scroll = Math.min(Math.max(0, value), Math.max(0, total() - 600)) } })
  vi.spyOn(viewport, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, 0, width(), 600))
  for (const block of draft.document.components) {
    const element = mounted.container.querySelector<HTMLElement>(`[data-component="${block.id}"]`)!
    vi.spyOn(element, 'getBoundingClientRect').mockImplementation(() => {
      const [top, height] = layout(block.id)
      return new DOMRect(0, top - viewport.scrollTop, width(), height)
    })
  }
  const stored = () => JSON.parse(localStorage.getItem('example-reading-session-test-reading')!)
  const userScroll = (value: number) => { viewport.scrollTop = value; fireEvent.scroll(viewport) }
  fireEvent.click(screen.getByRole('button', { name: 'Reading settings' }))
  const widthSelect = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Reading width' })
  const setWidth = (value: string) => fireEvent.change(widthSelect, { target: { value } })

  // Parked in the 20px gap above Next: the gap is the position, not
  // Next's first line, and contents toggles do not move it.
  userScroll(1060)
  expect(stored()).toMatchObject({ anchor: next.id, offset: -10 })
  expect(stored().fraction).toBeUndefined()
  expect(stored().charIndex).toBeUndefined()
  for (let i = 0; i < 2; i++) {
    fireEvent.click(screen.getByRole('button', { name: 'Contents' }))
    expect(viewport.scrollTop).toBe(1060)
    fireEvent.click(screen.getByRole('button', { name: 'Contents' }))
    expect(viewport.scrollTop).toBe(1060)
  }
  // Wide clamps the restore (document shorter than the anchor depth);
  // the clamped position must not overwrite the anchor, and returning
  // finds the gap again. Narrow keeps the same gap above Next.
  setWidth('720')
  expect(viewport.scrollTop).toBe(120)
  expect(stored()).toMatchObject({ anchor: next.id, offset: -10 })
  setWidth('440')
  expect(viewport.scrollTop).toBe(1060)
  setWidth('360')
  expect(viewport.scrollTop).toBe(1460)
  setWidth('440')
  expect(viewport.scrollTop).toBe(1060)

  // Deep in the body: repeated width round trips accumulate no drift.
  userScroll(550)
  expect(stored()).toMatchObject({ anchor: body.id, fraction: 0.5 })
  for (let i = 0; i < 3; i++) {
    setWidth('360'); expect(viewport.scrollTop).toBe(750)
    setWidth('720'); expect(viewport.scrollTop).toBe(120)
    expect(stored()).toMatchObject({ anchor: body.id, fraction: 0.5 })
    setWidth('440'); expect(viewport.scrollTop).toBe(550)
  }

  // Bottom at narrow, clamped at wide, restored at narrow; top is
  // symmetric.
  setWidth('360')
  userScroll(99999)
  expect(viewport.scrollTop).toBe(1920)
  expect(stored().anchor).toBe(tail.id)
  setWidth('720')
  expect(viewport.scrollTop).toBe(120)
  expect(stored().anchor).toBe(tail.id)
  setWidth('360')
  expect(viewport.scrollTop).toBe(1920)
  userScroll(0)
  setWidth('720'); expect(viewport.scrollTop).toBe(0)
  setWidth('360'); expect(viewport.scrollTop).toBe(0)
  setWidth('440')

  // Explicit navigation anchors the target itself, with no leftover
  // fraction or character index from the previous position.
  fireEvent.click(within(screen.getByRole('navigation')).getByRole('button', { name: 'Next' }))
  expect(viewport.scrollTop).toBe(1064)
  expect(stored()).toMatchObject({ anchor: next.id, offset: -6 })
  expect(stored().fraction).toBeUndefined()
  expect(stored().charIndex).toBeUndefined()
  fireEvent.click(screen.getByRole('button', { name: 'Contents' }))
  fireEvent.click(screen.getByRole('button', { name: 'Contents' }))
  expect(viewport.scrollTop).toBe(1064)
  setWidth('720'); expect(stored()).toMatchObject({ anchor: next.id, offset: -6 })
  setWidth('440'); expect(viewport.scrollTop).toBe(1064)
  mounted.unmount()
  localStorage.removeItem('example-reading-session-test-reading')
})

// 34: a capture inside a picture placeholder records the fraction
// through the placeholder and applies it to the real image, a width
// change while it loads cannot overwrite it with placeholder geometry,
// explicit navigation is not pulled back by the late load, and a failed
// picture leaves a stable anchor. jsdom geometry is modelled as above.
test('picture placeholder anchor survives width change, navigation and failure', async () => {
  const s = snapshot(), draft = unpack(s.draft!)
  const image = make('image'), heading = make('heading'), body = make('rich-text')
  Object.assign(image.content.props, { asset: 'assets/a.png', caption: 'Tall image' })
  Object.assign(heading.content.props, { text: 'Destination' })
  draft.document.components = [image, heading, body]
  draft.files['assets/a.png'] = { token: 15, size: 3, binding: null }
  const key = 'example-reading-session-test-reading'
  localStorage.removeItem(key)
  vi.stubGlobal('IntersectionObserver', class {
    constructor(private callback: IntersectionObserverCallback) {}
    observe() { this.callback([{ isIntersecting: true } as IntersectionObserverEntry], this as unknown as IntersectionObserver) }
    disconnect() {}
  })
  vi.stubGlobal('URL', Object.assign(class extends URL {}, {
    createObjectURL: vi.fn(() => 'blob:test-image'), revokeObjectURL: vi.fn(),
  }))
  let resolveImage: (bytes: ArrayBuffer) => void = () => {}
  let failImage = false
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command !== 'example_image') return undefined
    if (failImage) throw Error('image load failed')
    return new Promise<ArrayBuffer>((resolve) => { resolveImage = resolve })
  })
  function Harness({ revision }: { revision: number }) {
    const [width, setWidth] = useState(440)
    return <aside className="ex-dock" style={{ width }}>
      <Viewer readingId={s.reading_id} view={{ draft, version: { ...s.version, revision } }}
        readerWidth={width} onReaderWidth={setWidth} />
    </aside>
  }
  const mounted = render(<Harness revision={1} />)
  try {
    const viewport = mounted.container.querySelector<HTMLElement>('.ex-document')!
    const loaded = () => { const img = mounted.container.querySelector<HTMLImageElement>('[data-component="' + image.id + '"] img'); return !!img && img.style.position !== 'absolute' }
    const geometry = (id: string): [number, number] => id === image.id
      ? [100, loaded() ? 1060 : 60]
      : id === heading.id ? [loaded() ? 1160 : 160, 40] : [loaded() ? 1210 : 210, 400]
    vi.spyOn(viewport, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, 0, 440, 600))
    for (const block of draft.document.components) {
      const element = mounted.container.querySelector<HTMLElement>(`[data-component="${block.id}"]`)!
      vi.spyOn(element, 'getBoundingClientRect').mockImplementation(() => {
        const [top, height] = geometry(block.id)
        return new DOMRect(0, top - viewport.scrollTop, 440, height)
      })
    }
    const picture = mounted.container.querySelector<HTMLElement>('[data-example-picture]')!
    vi.spyOn(picture, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(0, 100 - viewport.scrollTop, 440, loaded() ? 1000 : 20))
    const stored = () => JSON.parse(localStorage.getItem(key)!)
    const settleImage = async () => {
      await act(async () => resolveImage(new ArrayBuffer(4)))
      const img = await screen.findByRole('img', { name: 'Tall image' })
      vi.spyOn(img, 'getBoundingClientRect').mockImplementation(() =>
        new DOMRect(0, 100 - viewport.scrollTop, 440, 1000))
      fireEvent.load(img)
    }

    // Scroll to the middle of the placeholder, then change width while
    // it is still loading: neither capture may replace the fraction.
    viewport.scrollTop = 110
    fireEvent.scroll(viewport)
    expect(stored()).toMatchObject({ anchor: image.id, imageFraction: 0.5 })
    fireEvent.click(screen.getByRole('button', { name: 'Reading settings' }))
    fireEvent.change(screen.getByRole('combobox', { name: 'Reading width' }), { target: { value: '720' } })
    expect(stored()).toMatchObject({ anchor: image.id, imageFraction: 0.5 })
    await settleImage()
    expect(viewport.scrollTop).toBeCloseTo(600)
    expect(stored()).toMatchObject({ anchor: image.id, imageFraction: 0.5 })

    // A new revision reloads the picture; navigating to Destination
    // before it settles is preserved through the expansion.
    mounted.rerender(<Harness revision={2} />)
    fireEvent.click(within(screen.getByRole('navigation')).getByRole('button', { name: 'Destination' }))
    expect(viewport.scrollTop).toBe(154)
    expect(stored()).toMatchObject({ anchor: heading.id, offset: -6 })
    await settleImage()
    expect(viewport.scrollTop).toBeCloseTo(1154)
    expect(stored()).toMatchObject({ anchor: heading.id, offset: -6 })

    // Failure: the stored image anchor stays put across contents
    // toggles instead of being recaptured from the error placeholder.
    mounted.unmount()
    localStorage.setItem(key, JSON.stringify({
      query: '', anchor: image.id, offset: 600, imageFraction: 0.5, collapsed: [], toc: true,
    }))
    const failed = render(<Harness revision={3} />)
    await act(async () => resolveImage(new ArrayBuffer(4)))
    fireEvent.error(await screen.findByRole('img', { name: 'Tall image' }))
    await screen.findByRole('alert')
    const failedViewport = failed.container.querySelector<HTMLElement>('.ex-document')!
    const failedBlock = failed.container.querySelector<HTMLElement>(`[data-component="${image.id}"]`)!
    vi.spyOn(failedBlock, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(0, 100 - failedViewport.scrollTop, 440, 60))
    fireEvent.click(screen.getByRole('button', { name: 'Contents' }))
    const afterToggle = failedViewport.scrollTop
    fireEvent.click(screen.getByRole('button', { name: 'Contents' }))
    expect(failedViewport.scrollTop).toBe(afterToggle)
    expect(stored()).toMatchObject({ anchor: image.id, imageFraction: 0.5 })
    failed.unmount()
  } finally {
    mounted.unmount()
    localStorage.removeItem(key)
  }
})

// 05/15/34: a browser clamp is not a user scroll. When the document
// shrinks below the reading position (taller viewport, wider reflow
// while an end picture is still loading), the clamp scroll event can
// arrive before any resize callback; it must keep the canonical anchor
// and the pending picture restore, and returning to the earlier size
// must restore the anchor. A genuine scroll to the bottom (limit
// unchanged) still captures. jsdom has no layout, so model geometry,
// the scroll limit and ResizeObserver; event ordering against a real
// browser is covered by Playwright measurement.
test('layout clamp keeps anchor and pending picture, genuine scroll still captures', async () => {
  const s = snapshot(), draft = unpack(s.draft!)
  const heading = make('heading'), body = make('rich-text'), tail = make('rich-text')
  Object.assign(heading.content.props, { text: 'Chapter' })
  draft.document.components = [heading, body, tail]
  const key = 'example-reading-session-test-reading'
  localStorage.removeItem(key)
  let resize: ResizeObserverCallback = () => {}
  vi.stubGlobal('ResizeObserver', class {
    constructor(callback: ResizeObserverCallback) { resize = callback }
    observe() {}
    disconnect() {}
  })
  const fireResize = (width: number, height: number) =>
    act(() => resize([{ contentRect: { width, height } } as ResizeObserverEntry], {} as ResizeObserver))
  try {
    const mounted = render(<Viewer readingId={s.reading_id} view={{ draft, version: s.version }} />)
    const viewport = mounted.container.querySelector<HTMLElement>('.ex-document')!
    let clientHeight = 600
    const total = 1470
    let scroll = 0
    Object.defineProperty(viewport, 'scrollTop', { configurable: true,
      get: () => scroll,
      set: (value: number) => { scroll = Math.min(Math.max(0, value), Math.max(0, total - clientHeight)) } })
    Object.defineProperty(viewport, 'scrollHeight', { configurable: true, get: () => total })
    Object.defineProperty(viewport, 'clientHeight', { configurable: true, get: () => clientHeight })
    const geometry = (id: string): [number, number] =>
      id === heading.id ? [0, 40] : id === body.id ? [50, 1000] : [1050, 420]
    vi.spyOn(viewport, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, 0, 440, clientHeight))
    for (const block of draft.document.components) {
      const element = mounted.container.querySelector<HTMLElement>(`[data-component="${block.id}"]`)!
      vi.spyOn(element, 'getBoundingClientRect').mockImplementation(() => {
        const [top, height] = geometry(block.id)
        return new DOMRect(0, top - viewport.scrollTop, 440, height)
      })
    }
    const stored = () => JSON.parse(localStorage.getItem(key)!)
    const userScroll = (value: number) => { viewport.scrollTop = value; fireEvent.scroll(viewport) }
    fireResize(440, 600)
    userScroll(870)
    expect(stored()).toMatchObject({ anchor: body.id, fraction: 0.82 })
    // Taller viewport: the browser clamps to the new limit and its
    // scroll event arrives before the resize callback.
    clientHeight = 900
    viewport.scrollTop = viewport.scrollTop
    expect(viewport.scrollTop).toBe(570)
    fireEvent.scroll(viewport)
    expect(stored()).toMatchObject({ anchor: body.id, fraction: 0.82 })
    fireResize(440, 900)
    expect(stored()).toMatchObject({ anchor: body.id, fraction: 0.82 })
    // Returning to the earlier height restores the anchor instead of
    // staying at the clamped position.
    clientHeight = 600
    fireResize(440, 600)
    expect(viewport.scrollTop).toBe(870)
    // Genuine scrolling still captures, including to the bottom.
    userScroll(200)
    expect(stored()).toMatchObject({ anchor: body.id, fraction: 0.15 })
    userScroll(870)
    expect(stored()).toMatchObject({ anchor: body.id, fraction: 0.82 })
    mounted.unmount()

    // Pending end picture: widening reflows the text shorter and the
    // clamp must not cancel the picture restore or overwrite its
    // anchor with the text the clamp left at the top.
    const imageDraft = unpack(s.draft!)
    const text = make('rich-text'), image = make('image')
    Object.assign(image.content.props, { asset: 'assets/a.png', caption: 'End image' })
    imageDraft.document.components = [text, image]
    imageDraft.files['assets/a.png'] = { token: 15, size: 3, binding: null }
    localStorage.setItem(key, JSON.stringify({
      query: '', anchor: image.id, offset: 400, imageFraction: 0.38, collapsed: [], toc: true,
    }))
    vi.stubGlobal('IntersectionObserver', class {
      constructor(private callback: IntersectionObserverCallback) {}
      observe() { this.callback([{ isIntersecting: true } as IntersectionObserverEntry], this as unknown as IntersectionObserver) }
      disconnect() {}
    })
    vi.stubGlobal('URL', Object.assign(class extends URL {}, {
      createObjectURL: vi.fn(() => 'blob:test-image'), revokeObjectURL: vi.fn(),
    }))
    let resolveImage: (bytes: ArrayBuffer) => void = () => {}
    vi.mocked(invoke).mockImplementation(async (command) => {
      if (command !== 'example_image') return undefined
      return new Promise<ArrayBuffer>((resolve) => { resolveImage = resolve })
    })
    function Harness() {
      const [width, setWidth] = useState(360)
      return <aside className="ex-dock" style={{ width }}>
        <Viewer readingId={s.reading_id} view={{ draft: imageDraft, version: s.version }}
          readerWidth={width} onReaderWidth={setWidth} />
      </aside>
    }
    const pending = render(<Harness />)
    const pendingViewport = pending.container.querySelector<HTMLElement>('.ex-document')!
    const dockWidth = () => parseInt(pending.container.querySelector<HTMLElement>('.ex-dock')!.style.width)
    const loaded = () => { const img = pending.container.querySelector<HTMLImageElement>('img'); return !!img && img.style.position !== 'absolute' }
    const textHeight = () => dockWidth() === 720 ? 400 : 1000
    const imageTop = () => textHeight() + 50
    const pendingTotal = () => imageTop() + (loaded() ? 1060 : 60)
    let pendingScroll = 0
    Object.defineProperty(pendingViewport, 'scrollTop', { configurable: true,
      get: () => pendingScroll,
      set: (value: number) => { pendingScroll = Math.min(Math.max(0, value), Math.max(0, pendingTotal() - 300)) } })
    Object.defineProperty(pendingViewport, 'scrollHeight', { configurable: true, get: () => pendingTotal() })
    Object.defineProperty(pendingViewport, 'clientHeight', { configurable: true, get: () => 300 })
    vi.spyOn(pendingViewport, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, 0, dockWidth(), 300))
    for (const block of imageDraft.document.components) {
      const element = pending.container.querySelector<HTMLElement>(`[data-component="${block.id}"]`)!
      vi.spyOn(element, 'getBoundingClientRect').mockImplementation(() => block.id === text.id
        ? new DOMRect(0, -pendingViewport.scrollTop, dockWidth(), textHeight())
        : new DOMRect(0, imageTop() - pendingViewport.scrollTop, dockWidth(), loaded() ? 1060 : 60))
    }
    // Remount restore is pending and clamped at the placeholder limit
    // (contents toggle re-runs the restore now that geometry exists).
    fireEvent.click(screen.getByRole('button', { name: 'Contents' }))
    pendingViewport.scrollTop = pendingViewport.scrollTop
    fireEvent.scroll(pendingViewport)
    expect(stored()).toMatchObject({ anchor: image.id, imageFraction: 0.38 })
    // Input that cannot displace the viewport (parked at the
    // placeholder limit: horizontal wheel, wheel-down, End and other
    // downward keys, a touch tap, pressing the scrollbar) must not
    // cancel the pending restore; only an actual displacement or
    // explicit navigation does. jsdom has no real scrolling, so the
    // inputs are dispatched without a following scroll event, as a
    // browser at the limit produces none; the decode assertion below
    // proves the restore survived.
    fireEvent.wheel(pendingViewport, { deltaX: 600, deltaY: 0 })
    fireEvent.wheel(pendingViewport, { deltaY: 600 })
    for (const key of ['End', 'ArrowDown', 'PageDown', ' '])
      fireEvent.keyDown(pendingViewport, { key })
    fireEvent.touchStart(pendingViewport, { touches: [{ clientY: 100 }] })
    fireEvent.touchEnd(pendingViewport)
    fireEvent.pointerDown(pendingViewport)
    expect(stored()).toMatchObject({ anchor: image.id, imageFraction: 0.38 })
    fireEvent.click(screen.getByRole('button', { name: 'Reading settings' }))
    fireEvent.change(screen.getByRole('combobox', { name: 'Reading width' }), { target: { value: '720' } })
    // The wider reflow clamps the viewport; its scroll event must not
    // cancel the pending restore.
    pendingViewport.scrollTop = pendingViewport.scrollTop
    fireEvent.scroll(pendingViewport)
    expect(stored()).toMatchObject({ anchor: image.id, imageFraction: 0.38 })
    await act(async () => resolveImage(new ArrayBuffer(4)))
    const img = await screen.findByRole('img', { name: 'End image' })
    vi.spyOn(img, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(0, imageTop() - pendingViewport.scrollTop, dockWidth(), 1000))
    fireEvent.load(img)
    expect(pendingViewport.scrollTop).toBeCloseTo(imageTop() + 380)
    expect(stored()).toMatchObject({ anchor: image.id, imageFraction: 0.38 })
    pending.unmount()
  } finally {
    delete (globalThis as { ResizeObserver?: unknown }).ResizeObserver
    localStorage.removeItem(key)
  }
})

// 05/15/34: genuine input that can displace the viewport, immediately
// followed by a layout shrink whose clamp is the only scroll event,
// still cancels the pending picture restore: that displacement is the
// reader's, so the visible content is captured and the settled picture
// must not pull them back. jsdom has no layout or real input
// scrolling, so geometry, the clamp and event ordering are modelled;
// real-browser input is covered by Playwright measurement.
test('displacing input then layout clamp cancels pending picture restore', async () => {
  const s = snapshot(), draft = unpack(s.draft!)
  const text = make('rich-text'), image = make('image')
  Object.assign(image.content.props, { asset: 'assets/a.png', caption: 'End image' })
  draft.document.components = [text, image]
  draft.files['assets/a.png'] = { token: 15, size: 3, binding: null }
  const key = 'example-reading-session-test-reading'
  localStorage.setItem(key, JSON.stringify({
    query: '', anchor: image.id, offset: 400, imageFraction: 0.38, collapsed: [], toc: true,
  }))
  vi.stubGlobal('IntersectionObserver', class {
    constructor(private callback: IntersectionObserverCallback) {}
    observe() { this.callback([{ isIntersecting: true } as IntersectionObserverEntry], this as unknown as IntersectionObserver) }
    disconnect() {}
  })
  vi.stubGlobal('URL', Object.assign(class extends URL {}, {
    createObjectURL: vi.fn(() => 'blob:test-image'), revokeObjectURL: vi.fn(),
  }))
  let resolveImage: (bytes: ArrayBuffer) => void = () => {}
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command !== 'example_image') return undefined
    return new Promise<ArrayBuffer>((resolve) => { resolveImage = resolve })
  })
  function Harness() {
    const [width, setWidth] = useState(360)
    return <aside className="ex-dock" style={{ width }}>
      <Viewer readingId={s.reading_id} view={{ draft, version: s.version }}
        readerWidth={width} onReaderWidth={setWidth} />
    </aside>
  }
  const mounted = render(<Harness />)
  try {
    const viewport = mounted.container.querySelector<HTMLElement>('.ex-document')!
    const dockWidth = () => parseInt(mounted.container.querySelector<HTMLElement>('.ex-dock')!.style.width)
    const loaded = () => { const img = mounted.container.querySelector<HTMLImageElement>('img'); return !!img && img.style.position !== 'absolute' }
    const textHeight = () => dockWidth() === 720 ? 400 : 1000
    const imageTop = () => textHeight() + 50
    const total = () => imageTop() + (loaded() ? 1060 : 60)
    let scroll = 0
    Object.defineProperty(viewport, 'scrollTop', { configurable: true,
      get: () => scroll,
      set: (value: number) => { scroll = Math.min(Math.max(0, value), Math.max(0, total() - 300)) } })
    Object.defineProperty(viewport, 'scrollHeight', { configurable: true, get: () => total() })
    Object.defineProperty(viewport, 'clientHeight', { configurable: true, get: () => 300 })
    vi.spyOn(viewport, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, 0, dockWidth(), 300))
    for (const block of draft.document.components) {
      const element = mounted.container.querySelector<HTMLElement>(`[data-component="${block.id}"]`)!
      vi.spyOn(element, 'getBoundingClientRect').mockImplementation(() => block.id === text.id
        ? new DOMRect(0, -viewport.scrollTop, dockWidth(), textHeight())
        : new DOMRect(0, imageTop() - viewport.scrollTop, dockWidth(), loaded() ? 1060 : 60))
    }
    const stored = () => JSON.parse(localStorage.getItem(key)!)
    fireEvent.click(screen.getByRole('button', { name: 'Contents' }))
    viewport.scrollTop = viewport.scrollTop
    fireEvent.scroll(viewport)
    expect(stored()).toMatchObject({ anchor: image.id, imageFraction: 0.38 })
    // Wheel up can displace from the placeholder limit; the wider
    // reflow then clamps before any wheel scroll event arrives.
    fireEvent.wheel(viewport, { deltaY: -600 })
    fireEvent.click(screen.getByRole('button', { name: 'Reading settings' }))
    fireEvent.change(screen.getByRole('combobox', { name: 'Reading width' }), { target: { value: '720' } })
    viewport.scrollTop = viewport.scrollTop
    fireEvent.scroll(viewport)
    expect(stored().anchor).toBe(text.id)
    const chosen = viewport.scrollTop
    await act(async () => resolveImage(new ArrayBuffer(4)))
    const img = await screen.findByRole('img', { name: 'End image' })
    vi.spyOn(img, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(0, imageTop() - viewport.scrollTop, dockWidth(), 1000))
    fireEvent.load(img)
    expect(viewport.scrollTop).toBe(chosen)
    expect(stored().anchor).toBe(text.id)
  } finally {
    mounted.unmount()
    localStorage.removeItem(key)
  }
})

// 08/09: preview shows only contents/chapter/search, and the Traditional
// Chinese toolbar/settings use the localized labels at the same places.
test('reader preview and Traditional Chinese toolbar show only applicable controls', () => {
  const s = snapshot(), draft = unpack(s.draft!)
  const heading = make('heading')
  Object.assign(heading.content.props, { text: 'Chapter' })
  draft.document.components = [heading]
  const view = { draft, version: s.version }
  const preview = render(<Viewer preview view={view} />)
  expect(preview.container.querySelectorAll('.ex-reader-row')).toHaveLength(1)
  for (const name of ['Example Library', 'Undock', 'Collapse', 'Dock', 'Reading settings'])
    expect(screen.queryByRole('button', { name })).toBeNull()
  expect(screen.getByRole('button', { name: 'Contents' })).toBeTruthy()
  expect(screen.getByRole('searchbox')).toBeTruthy()
  preview.unmount()

  const zh = render(<I18nProvider initialLanguage="zh-TW"><Viewer view={view} readerWidth={440} onReaderWidth={() => {}}
    tools={<><button type="button">範例庫</button><button type="button">獨立視窗</button><button type="button">收合</button></>} /></I18nProvider>)
  fireEvent.click(screen.getByRole('button', { name: '閱讀設定' }))
  const widthSelect = screen.getByRole<HTMLSelectElement>('combobox', { name: '閱讀寬度' })
  expect(Array.from(widthSelect.options).map(option => option.textContent))
    .toEqual(['窄（360 px）', '中（預設，440 px）', '寬（720 px）'])
  expect(screen.getByRole<HTMLInputElement>('checkbox', { name: '自動跟隨' }).checked).toBe(true)
  expect(screen.getByText(/依主畫面選取的步驟、工具或圖表/)).toBeTruthy()
  expect(screen.getByRole('button', { name: '目錄' })).toBeTruthy()
  expect(screen.getByRole('button', { name: '上一章' })).toBeTruthy()
  expect(screen.getByRole('button', { name: '下一章' })).toBeTruthy()
  zh.unmount()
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
    if (command === 'example_clipboard_marker') return true
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_clipboard' && (args as { tokens: number[] | null }).tokens === null)
      return { 15: { token: 16, size: 3, binding: null } }
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  click('Image')
  click('Copy')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  click('Delete')
  click('Resources')
  fireEvent.change(screen.getByDisplayValue('assets/a.png'), { target: { value: 'assets/a.bin' } })
  click('Rename')
  click('Resources')
  await act(async () => { click('Paste') })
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


test.each(['rich-text', 'callout'] as const)('typing a complete font size in %s preserves selected content and one Undo transaction', async (kind) => {
  const initial = snapshot(), draft = unpack(initial.draft!)
  const block = make(kind)
  const link = 'https://example.test/'
  const rich: Rich = { blocks: [{ type: 'paragraph', props: {
    alignment: 'left', spans: [{ text: '繁體中文', style: { link, font_size: 16 } }],
  } }] }
  Object.assign(block.content.props, kind === 'callout' ? { text: rich } : rich)
  draft.document.components = [block]
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  let submitted: Snapshot['draft'] = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const { container } = render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  click(kind === 'callout' ? 'Callout' : 'Rich text')
  const size = await screen.findByTitle<HTMLInputElement>('Font size')
  // Use Tiptap's public selection command to establish the same selected
  // text in jsdom, where native mouse selections have no geometry.
  const content = container.querySelector<HTMLElement>('.tiptap')! as HTMLElement & { editor: TiptapEditor }
  const editor = content.editor
  act(() => { editor.commands.setTextSelection({ from: 1, to: 5 }) })
  act(() => size.focus())
  fireEvent.change(size, { target: { value: '2' } })
  expect(document.activeElement).toBe(size)
  fireEvent.change(size, { target: { value: '24' } })
  expect(document.activeElement).toBe(size)
  expect(content.textContent).toBe('繁體中文')
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  if (kind === 'rich-text') fireEvent.keyDown(size, { key: 'Enter' })
  else act(() => size.blur())
  const spans = () => fromTip(editor.getJSON()).blocks[0].props
  expect(spans()).toMatchObject({ spans: [{ text: '繁體中文', style: { font_size: 24, link } }] })
  click('Undo')
  await waitFor(() => expect(spans()).toMatchObject({ spans: [{ text: '繁體中文', style: { font_size: 16, link } }] }))
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  click('Redo')
  await waitFor(() => expect(spans()).toMatchObject({ spans: [{ text: '繁體中文', style: { font_size: 24, link } }] }))
  if (kind === 'callout') {
    act(() => { editor.commands.setTextSelection({ from: 1, to: 5 }) })
    act(() => size.focus())
    fireEvent.change(size, { target: { value: '32' } })
    // A native main-window flush must include an unblurred font field.
    await act(async () => handlers.get('example-flush')!({ payload: 'font-flush' }))
  } else click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const props = unpack(submitted!).document.components[0].content.props
  expect(kind === 'callout' ? (props as { text: Rich }).text : props).toMatchObject({
    blocks: [{ props: { spans: [{ text: '繁體中文', style: { font_size: kind === 'callout' ? 32 : 24, link } }] } }],
  })
})

test.each(['event', 'native'] as const)('image paste through %s data uses the ordinary asset transaction', async (source) => {
  const initial = snapshot(), draft = unpack(initial.draft!)
  const text = make('rich-text')
  Object.assign(text.content.props, { blocks: [{ type: 'paragraph', props: { alignment: 'left', spans: [{ text: 'Teaching' }] } }] })
  draft.document.components = [text]
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  const bytes = new Uint8Array([137, 80, 78, 71])
  let clipboard = new ArrayBuffer(0)
  let clipboardRejected = false
  let submitted: Snapshot['draft'] = null
  vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_clipboard_image') {
      if (clipboardRejected) throw Error('File size limit')
      return clipboard
    }
    if (command === 'example_import') return { token: 1, size: bytes.length, binding: null }
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  const { container } = render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  click('Rich text')
  await screen.findByTitle('Font size')
  const target = container.querySelector<HTMLElement>('.tiptap')!
  act(() => target.focus())
  const paste = (files: File[]) => fireEvent.paste(target, { clipboardData: { files, types: [], getData: () => '' } })
  // A native empty clipboard in a rich-text body cannot paste an old
  // internal component or create a phantom resource.
  paste([])
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'example_import')).toHaveLength(0)
  if (source === 'native') {
    clipboardRejected = true
    paste([])
    await screen.findByText(/File size limit/)
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
    clipboardRejected = false
    clipboard = bytes.buffer
    paste([])
  } else {
    const file = new File([bytes], 'pasted', { type: 'image/png' })
    Object.defineProperty(file, 'arrayBuffer', { value: async () => bytes.buffer })
    paste([file])
  }
  await waitFor(() => expect(screen.getByRole('button', { name: 'Image' })).toBeTruthy())
  const imports = vi.mocked(invoke).mock.calls.filter(([command]) => command === 'example_import')
  expect(imports).toHaveLength(1)
  expect(imports[0][1]).toEqual(bytes)
  // Do not direct the event to a hand-picked image wrapper. The completed
  // import must leave actual focus in the editor, even after unlocking.
  expect(document.activeElement?.closest('.ex-editable')).toBeTruthy()
  const keyboard = (key: string) => fireEvent.keyDown(document.activeElement!, { key, ctrlKey: true })
  keyboard('d')
  expect(screen.getAllByRole('button', { name: 'Image' })).toHaveLength(2)
  keyboard('z')
  expect(screen.getAllByRole('button', { name: 'Image' })).toHaveLength(1)
  keyboard('z')
  expect(screen.queryByRole('button', { name: 'Image' })).toBeNull()
  keyboard('y')
  expect(screen.getByRole('button', { name: 'Image' })).toBeTruthy()
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const result = unpack(submitted!)
  expect(result.document.components).toHaveLength(2)
  expect(result.document.components[0].content.props).toMatchObject({ blocks: [{ props: { spans: [{ text: 'Teaching' }] } }] })
  const key = Object.keys(result.files)[0]
  expect(key).toMatch(/\.png$/)
  expect(result.document.components[1].content.props).toMatchObject({ asset: key })
  expect(result.files[key]).toEqual({ token: 1, size: 4, binding: null })
})

test.each(['rich-text', 'callout'] as const)('mixed image MIME preserves valid text in %s', async (kind) => {
  const initial = snapshot(), draft = unpack(initial.draft!)
  const block = make(kind)
  const rich: Rich = { blocks: [{ type: 'paragraph', props: {
    alignment: 'left', spans: [{ text: 'Teaching' }],
  } }] }
  Object.assign(block.content.props, kind === 'callout' ? { text: rich } : rich)
  draft.document.components = [block]
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  let submitted: Snapshot['draft'] = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_clipboard_image') return new ArrayBuffer(0)
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const { container } = render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  click(kind === 'callout' ? 'Callout' : 'Rich text')
  await screen.findByTitle('Font size')
  const target = container.querySelector<HTMLElement>('.tiptap')! as HTMLElement & { editor: TiptapEditor }
  const selectAll = () => act(() => { target.editor.commands.setTextSelection({ from: 1, to: 9 }) })
  const paste = (files: File[], html: string) => fireEvent.paste(target, { clipboardData: {
    files, types: ['text/plain', 'text/html', 'image/png'],
    getData: (type: string) => type === 'text/html' ? html : type === 'text/plain' ? '繁體中文' : '',
  } })
  selectAll()
  paste([], '<p><strong>繁體中文</strong></p>')
  await waitFor(() => expect(target.textContent).toBe('繁體中文'))
  expect(target.querySelector('strong')?.textContent).toBe('繁體中文')
  click('Undo')
  await waitFor(() => expect(target.textContent).toBe('Teaching'))
  selectAll()
  paste([], '<img src="https://example.test/image.png">')
  await waitFor(() => expect(target.textContent).toBe('繁體中文'))
  click('Undo')
  await waitFor(() => expect(target.textContent).toBe('Teaching'))
  selectAll()
  paste([new File(['image'], 'pasted.png', { type: 'image/png' })], '<p><strong>繁體中文</strong></p>')
  await waitFor(() => expect(target.textContent).toBe('繁體中文'))
  expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'example_clipboard_image' || cmd === 'example_import')).toHaveLength(0)
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const result = unpack(submitted!)
  expect(result.document.components).toHaveLength(1)
  expect(result.files).toEqual({})
  const props = result.document.components[0].content.props
  expect(kind === 'callout' ? (props as { text: Rich }).text : props).toMatchObject({
    blocks: [{ props: { spans: [{ text: '繁體中文', style: { bold: true } }] } }],
  })
})

test('component copy replaces an old OS image and external copies invalidate it', async () => {
  const initial = snapshot(), draft = unpack(initial.draft!)
  const heading = make('heading')
  Object.assign(heading.content.props, { text: 'Original heading' })
  draft.document.components = [heading]
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  const png = new Uint8Array([137, 80, 78, 71])
  let osMarker = ''
  let osImage = png.buffer
  let submitted: Snapshot['draft'] = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_clipboard') return {}
    if (command === 'example_clipboard_marker') {
      const { request, write } = args as { request: string; write: boolean }
      if (write) {
        osMarker = request
        osImage = new ArrayBuffer(0)
      }
      return osMarker === request
    }
    if (command === 'example_clipboard_image') return osImage
    if (command === 'example_import') return { token: 1, size: png.length, binding: null }
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const { container } = render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  click('Heading')
  const wrapper = container.querySelector<HTMLElement>('#edit-' + heading.id)!
  const emptyPaste = () => fireEvent.paste(wrapper, { clipboardData: { files: [], types: [], getData: () => '' } })
  await act(async () => { fireEvent.keyDown(wrapper, { key: 'c', ctrlKey: true }) })
  expect(osMarker).not.toBe('')
  fireEvent.paste(wrapper, { clipboardData: {
    files: [], types: ['text/plain'], getData: (type: string) => type === 'text/plain' ? clipboardMarker(osMarker) : '',
  } })
  await waitFor(() => expect(screen.getAllByRole('button', { name: 'Heading' })).toHaveLength(2))
  expect(screen.queryByRole('button', { name: 'Image' })).toBeNull()
  click('Undo')
  emptyPaste()
  await waitFor(() => expect(screen.getAllByRole('button', { name: 'Heading' })).toHaveLength(2))
  click('Undo')
  osMarker = ''
  osImage = png.buffer
  emptyPaste()
  await waitFor(() => expect(screen.getByRole('button', { name: 'Image' })).toBeTruthy())
  expect(screen.getAllByRole('button', { name: 'Heading' })).toHaveLength(1)
  click('Undo')
  await act(async () => { click('Paste') })
  expect(screen.getAllByRole('button', { name: 'Heading' })).toHaveLength(1)
  expect(screen.queryByRole('button', { name: 'Image' })).toBeNull()
  fireEvent.paste(wrapper, { clipboardData: {
    files: [], types: ['text/plain'], getData: (type: string) => type === 'text/plain' ? 'external text' : '',
  } })
  expect(screen.getAllByRole('button', { name: 'Heading' })).toHaveLength(1)
  expect(screen.getByRole('alert').textContent).toContain('Copy it again')
  act(() => wrapper.focus())
  await act(async () => { fireEvent.keyDown(document.activeElement!, { key: 'c', ctrlKey: true }) })
  expect(screen.queryByRole('alert')).toBeNull()
  click('Redo')
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const result = unpack(submitted!)
  expect(result.document.components.map((b) => b.content.type)).toEqual(['heading', 'image'])
  expect(Object.values(result.files)).toEqual([{ token: 1, size: png.length, binding: null }])
})


test('independent layout fields undo separately while one continuous field edit stays grouped', async () => {
  const initial = snapshot(), draft = unpack(initial.draft!)
  const row = make('row')
  Object.assign(row.content.props, { widths: [1, 1], children: [make('spacer'), make('spacer')] })
  row.common = { margin: { top: 0, right: 0, bottom: 0, left: 0 }, padding: { top: 0, right: 0, bottom: 0, left: 0 },
    border: { width: 0, radius: 0, color: '#94a3b8' } }
  draft.document.components = [row]
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  let submitted: Snapshot['draft'] = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
  })
  const { container } = render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  act(() => container.querySelector<HTMLElement>('#edit-' + row.id)!.focus())
  const field = (label: string, root: HTMLElement = container) => within(root).getByLabelText<HTMLInputElement>(label, { exact: true })
  const change = (input: HTMLInputElement, value: string) => fireEvent.change(input, { target: { value } })
  const keyboard = (key: string) => fireEvent.keyDown(document.activeElement!, { key, ctrlKey: true })
  const check = (first: HTMLInputElement, second: HTMLInputElement, a: string, b: string) => {
    const originalA = first.value, originalB = second.value
    act(() => first.focus())
    change(first, a)
    act(() => second.focus())
    change(second, b)
    keyboard('z')
    expect(first.value).toBe(a)
    expect(second.value).toBe(originalB)
    keyboard('z')
    expect(first.value).toBe(originalA)
    keyboard('y')
    keyboard('y')
    expect(first.value).toBe(a)
    expect(second.value).toBe(b)
  }
  const first = field('Width ratio 1'), second = field('Width ratio 2')
  check(first, second, '2', '3')
  for (const name of ['Margin', 'Padding', 'Border']) {
    const detail = Array.from(container.querySelectorAll('details')).find(el => el.querySelector('summary')?.textContent === name)!
    act(() => { detail.open = true })
    check(field(name === 'Border' ? 'Width' : 'Top', detail), field(name === 'Border' ? 'Radius' : 'Right', detail), '4', '5')
  }
  act(() => first.focus())
  change(first, '6')
  change(first, '67')
  keyboard('z')
  expect(first.value).toBe('2')
  keyboard('y')
  expect(first.value).toBe('67')
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const result = unpack(submitted!).document.components[0]
  expect(result.content.props).toMatchObject({ widths: [67, 3] })
  expect(result.common).toMatchObject({ margin: { top: 4, right: 5 }, padding: { top: 4, right: 5 }, border: { width: 4, radius: 5 } })
})

test('editing adjacent text preserves a fractional font size', () => {
  const rich: Rich = { blocks: [{ type: 'paragraph', props: { alignment: 'left', spans: [
    { text: 'Keep', style: { font_size: 16.875 } }, { text: 'next', style: {} },
  ] } }] }
  const editor = new TiptapEditor({ extensions: richExtensions(), content: toTip(rich) })
  try {
    editor.commands.setTextSelection(editor.state.doc.content.size - 1)
    editor.commands.insertContent('!')
    expect(fromTip(editor.getJSON()).blocks[0].props).toMatchObject({
      spans: [{ text: 'Keep', style: { font_size: 16.875 } }, { text: 'next!' }],
    })
  } finally {
    editor.destroy()
  }
})

test('mixed pasted lists preserve order and kind in the editor and preview without permitting nested items', () => {
  const html = '<ul><li><b>Parent</b><ol><li style="text-align:right">First</li><li><p style="text-align:right">Second</p></li></ol></li><li>Tail</li></ul>'
  const editor = new TiptapEditor({
    extensions: richExtensions(),
    content: '<p></p>',
    editorProps: { transformPastedHTML: sanitize, handleScrollToSelection: () => true },
  })
  let rich: Rich
  try {
    editor.view.pasteHTML(html, new Event('paste') as ClipboardEvent)
    rich = fromTip(editor.getJSON())
    const lists = rich.blocks.flatMap((block) => block.type === 'paragraph' ? [] : [{
      type: block.type, items: block.props.items.map((p) => p.spans.map((span) => span.text).join('')),
    }])
    expect(lists).toEqual([
      { type: 'bullet-list', items: ['Parent'] },
      { type: 'ordered-list', items: ['First', 'Second'] },
      { type: 'bullet-list', items: ['Tail'] },
    ])
    expect(rich.blocks.find((block) => block.type === 'bullet-list')).toMatchObject({
      type: 'bullet-list', props: { items: [{ spans: [{ text: 'Parent', style: { bold: true } }] }] },
    })
    expect(rich.blocks.find((block) => block.type === 'ordered-list')).toMatchObject({
      props: { items: [{ alignment: 'right' }, { alignment: 'right' }] },
    })
    expect(editor.view.dom.querySelector('li ul,li ol')).toBeNull()
    expect(fromTip(toTip(rich))).toEqual(rich)
    let second = 0
    editor.state.doc.descendants((node, pos) => { if (node.isText && node.text === 'Second') second = pos + 1 })
    expect(second).toBeGreaterThan(0)
    editor.commands.setTextSelection(second)
    editor.commands.keyboardShortcut('Tab')
    expect(fromTip(editor.getJSON())).toEqual(rich)
  } finally {
    editor.destroy()
  }
  const s = snapshot(), draft = unpack(s.draft!)
  const block = make('callout')
  Object.assign(block.content.props, { text: rich! })
  draft.document.components = [block]
  render(<Viewer preview view={{ draft, version: s.version }} />)
  expect(screen.getAllByRole('list').map((list) => [list.tagName, list.textContent])).toEqual([
    ['UL', 'Parent'], ['OL', 'FirstSecond'], ['UL', 'Tail'],
  ])
})

test('detached reader recovers snapshots and Dock errors without losing the active reading state', async () => {
  localStorage.removeItem('example-reading-session-test-reading')
  localStorage.setItem('orchestrator-tool.locale', 'en')
  localStorage.setItem('orchestrator-tool.theme', 'light')
  let mediaChanged: (() => void) | undefined
  const media = {
    matches: false,
    addEventListener: (_type: string, listener: () => void) => { mediaChanged = listener },
    removeEventListener: () => {},
  }
  vi.stubGlobal('matchMedia', () => media)
  const old = snapshot(), draft = unpack(old.draft!)
  const first = make('heading'), second = make('heading')
  Object.assign(first.content.props, { text: 'match one' })
  Object.assign(second.content.props, { text: 'match two' })
  draft.document.components = [first, second]
  old.draft!.document = JSON.stringify(draft.document)
  let current = old, snapshotFails = true, dockFails = true
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === 'example_snapshot') {
      if (snapshotFails) throw Error('snapshot temporarily unavailable')
      return current
    }
    if (command === 'example_close' && dockFails) throw Error('dock temporarily unavailable')
  })
  const mounted = render(<I18nProvider windowLabel="example-viewer"><Child editor={false} /></I18nProvider>)
  try {
    expect((await screen.findByRole('alert')).textContent).toContain('snapshot temporarily unavailable')
    snapshotFails = false
    click('Retry')
    const search = await screen.findByRole<HTMLInputElement>('searchbox')
    fireEvent.change(search, { target: { value: 'match' } })
    click('Search')
    click('Search')
    expect(screen.getByText('2 / 2')).toBeTruthy()

    snapshotFails = true
    await act(async () => handlers.get('example-update')!({ payload: current.version }))
    expect((await screen.findByRole('alert')).textContent).toContain('snapshot temporarily unavailable')
    expect(screen.getByRole('searchbox')).toBe(search)
    expect(search.value).toBe('match')
    snapshotFails = false
    Object.assign(second.content.props, { text: 'match revised' })
    current = { ...old, version: { session: 1, revision: 2 },
      draft: { ...old.draft!, document: JSON.stringify(draft.document) } }
    await act(async () => { fireEvent.focus(window) })
    expect(await screen.findByRole('heading', { name: 'match revised' })).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.getByText('2 / 2')).toBeTruthy()

    current = old
    await act(async () => handlers.get('example-update')!({ payload: old.version }))
    expect(screen.getByRole('heading', { name: 'match revised' })).toBeTruthy()
    await act(async () => handlers.get('example-locale')!({ payload: 'zh-TW' }))
    expect(screen.getByRole('button', { name: '停駐' })).toBeTruthy()
    expect(screen.getByRole('searchbox')).toBe(search)
    expect(screen.getByText('2 / 2')).toBeTruthy()
    await act(async () => handlers.get('example-theme')!({ payload: 'dark' }))
    expect(document.documentElement.dataset.theme).toBe('dark')
    await act(async () => handlers.get('example-theme')!({ payload: 'system' }))
    expect(document.documentElement.dataset.theme).toBe('light')
    media.matches = true
    act(() => mediaChanged?.())
    expect(document.documentElement.dataset.theme).toBe('dark')
    click('停駐')
    expect((await screen.findByRole('alert')).textContent).toContain('dock temporarily unavailable')
    expect(screen.getByRole('searchbox')).toBe(search)
    dockFails = false
    click('停駐')
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull())
    await act(async () => handlers.get('example-locale')!({ payload: 'en' }))
    expect(screen.getByRole('button', { name: 'Dock' })).toBeTruthy()
    expect(search.value).toBe('match')
  } finally {
    mounted.unmount()
    localStorage.removeItem('example-reading-session-test-reading')
    localStorage.removeItem('orchestrator-tool.locale')
    localStorage.removeItem('orchestrator-tool.theme')
  }
})

test('editor survives a snapshot error and follows the main language without discarding drafts or history', async () => {
  localStorage.setItem('orchestrator-tool.locale', 'en')
  const initial = snapshot()
  let snapshotFails = false
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') {
      if (snapshotFails) throw Error('editor snapshot unavailable')
      return initial
    }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  vi.mocked(emitTo).mockClear()
  vi.mocked(emitTo).mockImplementation(async (target, event, payload) => {
    if (target === 'example-editor') await handlers.get(event)?.({ payload })
  })
  function MainLanguage() {
    const { locale, setLocale } = useI18n()
    return <button onClick={() => setLocale(locale === 'en' ? 'zh-TW' : 'en')}>Switch language</button>
  }
  const mounted = render(<>
    <I18nProvider initialLanguage="en" windowLabel="main"><MainLanguage /></I18nProvider>
    <I18nProvider windowLabel="example-editor"><Child editor /></I18nProvider>
  </>)
  try {
    await screen.findByRole('button', { name: '＋ Heading' })
    await act(async () => {})
    click('＋ Heading')
    const input = screen.getByLabelText<HTMLTextAreaElement>('Heading')
    fireEvent.change(input, { target: { value: '未套用教學' } })
    snapshotFails = true
    await act(async () => handlers.get('example-update')!({ payload: initial.version }))
    expect((await screen.findByRole('alert')).textContent).toContain('editor snapshot unavailable')
    expect(screen.getByLabelText('Heading')).toBe(input)
    snapshotFails = false
    click('Retry')
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull())
    click('Switch language')
    expect(emitTo).toHaveBeenCalledWith('example-editor', 'example-locale', 'zh-TW')
    expect(emitTo).toHaveBeenCalledWith('example-viewer', 'example-locale', 'zh-TW')
    expect(await screen.findByRole('button', { name: '套用' })).toBeTruthy()
    expect(screen.getByLabelText('標題')).toBe(input)
    expect(input.value).toBe('未套用教學')
    click('復原')
    expect(input.value).toBe('Heading')
    click('重做')
    expect(input.value).toBe('未套用教學')
    vi.mocked(message).mockResolvedValueOnce('Cancel')
    await act(async () => closeRequest.current!({ preventDefault: () => {} }))
    expect(message).toHaveBeenCalledWith(expect.any(String), {
      buttons: { yes: '套用', no: '捨棄', cancel: '取消' },
    })
    expect(input.value).toBe('未套用教學')
    click('Switch language')
    expect(await screen.findByRole('button', { name: 'Apply' })).toBeTruthy()
    expect(screen.getByLabelText('Heading')).toBe(input)
    expect(input.value).toBe('未套用教學')
  } finally {
    mounted.unmount()
    localStorage.removeItem('orchestrator-tool.locale')
  }
})

test('the native picture picker returns keyboard focus to the imported component', async () => {
  const initial = snapshot()
  let webviewFocused = true
  vi.spyOn(document, 'hasFocus').mockImplementation(() => webviewFocused)
  vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => { webviewFocused = false })
  vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} })
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return initial
    if (command === 'example_import') return { token: 1, size: 4, binding: null }
    if (command === 'example_picker_focus') webviewFocused = true
  })

  render(<Editor initial={initial} />)
  const add = await screen.findByRole('button', { name: '＋ Image' })
  act(() => add.focus())
  fireEvent.click(add)
  expect(document.hasFocus()).toBe(false)
  const picker = document.querySelector<HTMLInputElement>('input[type="file"]')!
  const file = new File(['png'], 'sample.png', { type: 'image/png' })
  Object.defineProperty(file, 'arrayBuffer', { value: async () => new Uint8Array([137, 80, 78, 71]).buffer })
  fireEvent.change(picker, { target: { files: [file] } })

  await screen.findByRole('button', { name: 'Image' })
  expect(document.hasFocus()).toBe(true)
  expect(document.activeElement?.closest('.ex-editable')).toBeTruthy()
  const keyboard = (key: string) => fireEvent.keyDown(document.activeElement!, { key, ctrlKey: true })
  keyboard('d')
  expect(screen.getAllByRole('button', { name: 'Image' })).toHaveLength(2)
  keyboard('z')
  expect(screen.getAllByRole('button', { name: 'Image' })).toHaveLength(1)
  keyboard('z')
  expect(screen.queryByRole('button', { name: 'Image' })).toBeNull()
})

// Control only the native picker response; the rendered Editor, version
// handshake, resource manager and draft submission use product code.
test('file picker results belong to the initiating document and selection', async () => {
  const initial = snapshot()
  let current = initial
  const uploads: unknown[] = []
  let submitted: Snapshot['draft'] = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_submit') submitted = (args as { draft: Snapshot['draft'] }).draft
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return current
    if (command === 'example_import') {
      uploads.push(args)
      return { token: 99, size: 3, binding: null }
    }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {})
  const { unmount } = render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  const picker = () => document.body.querySelector<HTMLInputElement>('input[type="file"]')!
  const file = new File(['abc'], 'old.bin')
  Object.defineProperty(file, 'arrayBuffer', { value: async () => new Uint8Array([97, 98, 99]).buffer })
  const deliver = (input: HTMLInputElement) => act(async () => {
    fireEvent.change(input, { target: { files: [file] } })
  })
  async function switchTo(session: number) {
    const request = 'switch-' + session
    await act(async () => handlers.get('example-flush')!({ payload: request }))
    current = { ...snapshot(), version: { session, revision: session } }
    current.draft!.files['assets/keep.bin'] = { token: session, size: 3, binding: null }
    await act(async () => handlers.get('example-finish')!({
      payload: { request, version: current.version, completed: true, reset: true },
    }))
  }
  click('＋ Attachment')
  const old = picker()
  await switchTo(2)
  await deliver(old)
  expect(uploads).toHaveLength(0)

  click('Resources')
  click('Add file')
  const oldResource = picker()
  await switchTo(3)
  await deliver(oldResource)
  expect(uploads).toHaveLength(0)

  click('Resources')
  click('Replace')
  const oldReplace = picker()
  fireEvent.change(screen.getByDisplayValue('assets/keep.bin'), { target: { value: 'assets/renamed.bin' } })
  click('Rename')
  await deliver(oldReplace)
  expect(uploads).toHaveLength(0)
  expect(screen.getByDisplayValue('assets/renamed.bin')).toBeTruthy()
  click('Resources')

  click('＋ Attachment')
  const cancelled = picker()
  fireEvent(cancelled, new Event('cancel'))
  click('＋ Attachment')
  const fresh = picker()
  expect(fresh).not.toBe(cancelled)
  await deliver(cancelled)
  expect(uploads).toHaveLength(0)
  await deliver(fresh)
  await waitFor(() => expect(uploads).toHaveLength(1))
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const result = unpack(submitted!)
  expect(result.files).toEqual({
    'assets/renamed.bin': { token: 3, size: 3, binding: null },
    'assets/1-old.bin': { token: 99, size: 3, binding: null },
  })
  expect(result.document.components.filter((b) => b.content.type === 'file-attachment')).toHaveLength(1)
  unmount()
})

test('superscript and subscript replace each other in the actual rich text schema', () => {
  const editor = new TiptapEditor({ extensions: richExtensions(), content: '<p>Demo文字</p>' })
  try {
    editor.commands.selectAll()
    editor.commands.toggleMark('superscript')
    editor.commands.toggleMark('subscript')
    expect(fromTip(editor.getJSON()).blocks[0]).toMatchObject({
      props: { spans: [{ text: 'Demo文字', style: { script: 'subscript' } }] },
    })
    editor.commands.toggleMark('superscript')
    expect(fromTip(editor.getJSON()).blocks[0]).toMatchObject({
      props: { spans: [{ text: 'Demo文字', style: { script: 'superscript' } }] },
    })
    editor.commands.toggleMark('superscript')
    expect(fromTip(editor.getJSON()).blocks[0]).toMatchObject({
      props: { spans: [{ text: 'Demo文字', style: {} }] },
    })
  } finally {
    editor.destroy()
  }
})


test('image placeholders and errors do not change searchable document content', async () => {
  const s = snapshot(), draft = unpack(s.draft!)
  const image = make('image'), captioned = make('image')
  Object.assign(image.content.props, { asset: 'assets/needle.png' })
  Object.assign(captioned.content.props, { asset: 'assets/caption.png', caption: 'Teaching caption' })
  draft.document.components = [image, captioned]
  draft.files['assets/needle.png'] = { token: 1, size: 3, binding: null }
  draft.files['assets/caption.png'] = { token: 2, size: 3, binding: null }
  let resolveImage!: (value: ArrayBuffer) => void
  const reply = new Promise<ArrayBuffer>(resolve => { resolveImage = resolve })
  vi.stubGlobal('IntersectionObserver', class {
    constructor(private callback: IntersectionObserverCallback) {}
    observe() { this.callback([{ isIntersecting: true } as IntersectionObserverEntry], this as unknown as IntersectionObserver) }
    disconnect() {}
  })
  vi.stubGlobal('URL', Object.assign(class extends URL {}, {
    createObjectURL: vi.fn(() => 'blob:test-image'), revokeObjectURL: vi.fn(),
  }))
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_image') {
      if ((args as { token: number }).token === 1) return reply
      throw Error('temporary decode error')
    }
  })
  render(<Viewer preview view={{ draft, version: s.version }} />)
  const search = (query: string, result: string) => {
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: query } })
    click('Search')
    expect(screen.getByText(result, { exact: true })).toBeTruthy()
  }
  search('needle', '0')
  search('Teaching caption', '1 / 1')
  await screen.findByRole('alert')
  search('temporary decode error', '0')
  await act(async () => resolveImage(new ArrayBuffer(4)))
  fireEvent.load(await screen.findByRole('img', { name: 'assets/needle.png' }))
  search('needle', '0')
  search('Teaching caption', '1 / 1')
})

test('a stored image anchor waits for the picture and never overrides subsequent navigation', async () => {
  const s = snapshot(), draft = unpack(s.draft!)
  const image = make('image')
  Object.assign(image.content.props, { asset: 'assets/a.png', caption: 'Tall image' })
  draft.document.components = [image]
  draft.files['assets/a.png'] = { token: 15, size: 3, binding: null }
  const key = 'example-reading-session-test-reading'
  localStorage.setItem(key, JSON.stringify({
    query: '', anchor: image.id, offset: 700, imageFraction: 0.5,
    collapsed: [], numbered: false, toc: true,
  }))
  vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} })
  vi.stubGlobal('URL', Object.assign(class extends URL {}, {
    createObjectURL: vi.fn(() => 'blob:test-image'), revokeObjectURL: vi.fn(),
  }))
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === 'example_image') return new ArrayBuffer(4)
  })
  const mounted = render(<Viewer readingId={s.reading_id} view={{ draft, version: s.version }} />)
  try {
    const img = await screen.findByRole('img', { name: 'Tall image' })
    expect(invoke).toHaveBeenCalledWith('example_image', { token: 15, version: s.version, key: 'assets/a.png' })
    expect(JSON.parse(localStorage.getItem(key)!).imageFraction).toBe(0.5)
    const viewport = mounted.container.querySelector<HTMLElement>('.ex-document')!
    const block = img.closest<HTMLElement>('[data-component]')!
    // jsdom has no layout. Model the loaded image at its new rendered size.
    const rect = () => new DOMRect(0, 100 - viewport.scrollTop, 320, 1000)
    vi.spyOn(img, 'getBoundingClientRect').mockImplementation(rect)
    vi.spyOn(block, 'getBoundingClientRect').mockImplementation(rect)
    fireEvent.load(img)
    expect(viewport.scrollTop).toBeCloseTo(600)
    expect(JSON.parse(localStorage.getItem(key)!).imageFraction).toBeCloseTo(0.5)

    mounted.rerender(<Viewer readingId={s.reading_id} view={{ draft, version: { ...s.version, revision: 2 } }} />)
    const reloaded = await screen.findByRole('img', { name: 'Tall image' })
    fireEvent.wheel(viewport)
    viewport.scrollTop = 10
    fireEvent.scroll(viewport)
    fireEvent.load(reloaded)
    expect(viewport.scrollTop).toBe(10)
  } finally {
    mounted.unmount()
    localStorage.removeItem(key)
  }
})

test.each(['above', 'both-sides', 'page-start', 'preview-start'] as const)('decoded image layout preserves reading position: %s', async (scenario) => {
  const s = snapshot(), draft = unpack(s.draft!)
  const image = make('image'), heading = make('heading'), beforeImage = make('rich-text')
  Object.assign(image.content.props, { asset: 'assets/a.png', caption: 'Tall image' })
  Object.assign(heading.content.props, { text: 'Destination' })
  draft.document.components = scenario === 'both-sides' ? [beforeImage, image, heading] : [image, heading]
  draft.files['assets/a.png'] = { token: 15, size: 3, binding: null }
  const key = 'example-reading-session-test-reading'
  localStorage.removeItem(key)
  vi.stubGlobal('IntersectionObserver', class {
    constructor(private callback: IntersectionObserverCallback) {}
    observe() { this.callback([{ isIntersecting: true } as IntersectionObserverEntry], this as unknown as IntersectionObserver) }
    disconnect() {}
  })
  vi.stubGlobal('URL', Object.assign(class extends URL {}, {
    createObjectURL: vi.fn(() => 'blob:test-image'), revokeObjectURL: vi.fn(),
  }))
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === 'example_image') return new ArrayBuffer(4)
  })
  const mounted = render(<Viewer readingId={s.reading_id} view={{ draft, version: s.version }} preview={scenario === 'preview-start'} />)
  try {
    const img = await screen.findByRole('img', { name: 'Tall image' })
    const viewport = mounted.container.querySelector<HTMLElement>('.ex-document')!
    const target = screen.getByRole('heading', { name: 'Destination' }).closest<HTMLElement>('[data-component]')!
    vi.spyOn(viewport, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, 0, 320, 854))
    // Model browser geometry while the image is out of flow and after it expands.
    vi.spyOn(target, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(0, (img.style.position === 'absolute' ? 100 : 1460) - viewport.scrollTop, 320, 36))
    if (scenario === 'both-sides') {
      const preceding = mounted.container.querySelector<HTMLElement>('[data-component="' + beforeImage.id + '"]')!
      vi.spyOn(preceding, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, -100, 320, 130))
    }
    const atStart = scenario === 'page-start' || scenario === 'preview-start'
    viewport.scrollTop = atStart ? 0 : 20
    fireEvent.scroll(viewport)
    const before = target.getBoundingClientRect().top
    fireEvent.load(img)
    if (atStart) expect(viewport.scrollTop).toBe(0)
    else {
      expect(target.getBoundingClientRect().top).toBeCloseTo(before)
      expect(viewport.scrollTop).toBeCloseTo(1380)
    }
  } finally {
    mounted.unmount()
    localStorage.removeItem(key)
  }
})

test.each(['paragraph', 'ordered-list'] as const)('rich text alignment in %s follows edits and external history restoration', async (kind) => {
  const paragraph = { alignment: 'right', spans: [{ text: 'Right' }] }
  const right: Rich = { blocks: [kind === 'paragraph'
    ? { type: 'paragraph', props: paragraph }
    : { type: 'ordered-list', props: { items: [paragraph] } }] }
  const alignment = (rich: Rich) => {
    const block = rich.blocks[0]
    return block.type === 'paragraph' ? block.props.alignment : block.props.items[0].alignment
  }
  const changed = vi.fn<(value: Rich) => void>()
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const mounted = render(<RichEditor value={right} onChange={changed} />)
  const select = await screen.findByLabelText<HTMLSelectElement>('Alignment')
  expect(select.value).toBe('right')
  fireEvent.change(select, { target: { value: 'center' } })
  expect(select.value).toBe('center')
  expect(alignment(changed.mock.calls.at(-1)![0])).toBe('center')
  const centered = changed.mock.calls.at(-1)![0]
  mounted.rerender(<RichEditor value={centered} onChange={changed} />)
  mounted.rerender(<RichEditor value={right} onChange={changed} />)
  await waitFor(() => expect(select.value).toBe('right'))
  mounted.rerender(<RichEditor value={centered} onChange={changed} />)
  await waitFor(() => expect(select.value).toBe('center'))
  mounted.rerender(<RichEditor value={right} onChange={changed} />)
  await waitFor(() => expect(select.value).toBe('right'))
  changed.mockClear()
  fireEvent.change(select, { target: { value: 'center' } })
  expect(alignment(changed.mock.calls.at(-1)![0])).toBe('center')
})

test('Step Reference follows current identity while keeping author notes and explicit navigation', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const block = make('step-reference')
  if (block.content.type !== 'step-reference') throw Error('Expected Step Reference')
  block.content.props.identity = 'step-a'
  block.content.props.fields = ['position', 'name', 'name']
  block.content.props.note = 'Author teaching note'
  draft.document.components = [block]
  const locate = vi.fn()
  const references: import('../src/example/model').ReferenceView = {
    template: {
      name: 'Example',
      tool_instances: [],
      workflow: {
        interaction: { enabled: false, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps: [{ type: 'wait', id: 'old', duration_ms: 10 }],
      },
    },
    identities: [{ id: 'step-a', kind: 'step', target: 'old' }],
  }
  const view = { draft, version: s.version, references, locate }
  const mounted = render(<Viewer view={view} />)
  expect(screen.getByText('Author teaching note')).toBeTruthy()
  expect(screen.getByText('Wait')).toBeTruthy()
  expect(mounted.container.textContent).not.toContain('old')
  expect(Array.from(mounted.container.querySelectorAll('dt'), term => term.textContent)).toEqual(['Position', 'Name'])
  expect(block.content.props.fields).toEqual(['position', 'name', 'name'])
  click('Go to Workflow Step')
  expect(locate).toHaveBeenCalledWith({ kind: 'step', id: 'step-a' })
  mounted.rerender(<Viewer view={{ ...view, references: { ...references, identities: [{ id: 'step-a', kind: 'step', deleted_target: 'old' }] } }} />)
  expect(screen.getByText('Reference unavailable: old')).toBeTruthy()
  expect(screen.getByText('Author teaching note')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Go to Workflow Step' })).toBeNull()
})

// B01/B02/B05/B12/B15: Auto Follow now defaults on for a fresh opening
// (the old test asserted opt-in), an explicit opt-out stops it without
// queueing, re-enabling does not replay, and stale session/revision or
// unmatched requests never move the reader. A future-revision request is
// held only until its own revision arrives.
test('Auto Follow defaults on and selects visible references without following stale revisions', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const first = make('step-reference')
  const second = make('step-reference')
  const hidden = make('step-reference')
  for (const block of [first, second, hidden]) {
    if (block.content.type !== 'step-reference') throw Error('Expected Step Reference')
    block.content.props.identity = 'step-a'
  }
  hidden.common = { visible: false }
  const firstHeading = make('heading'), secondHeading = make('heading')
  Object.assign(firstHeading.content.props, { text: 'First reference' })
  Object.assign(secondHeading.content.props, { text: 'Second reference' })
  draft.document.components = [hidden, firstHeading, first, secondHeading, second]
  const view = { draft, version: s.version }
  const request = (sequence: number, identity = 'step-a', version = s.version) =>
    ({ version, kind: 'step' as const, identity, sequence })
  const mounted = render(<Viewer view={view} />)
  const toggle = autoFollowToggle()
  const chapter = (name: string) => screen.getByRole('button', { name }).getAttribute('aria-current')
  expect(toggle.checked).toBe(true)
  mounted.rerender(<Viewer view={view} follow={request(1)} />)
  const choices = () => screen.getByRole<HTMLSelectElement>('combobox', { name: 'Other references' })
  expect(Array.from(choices().options).map(option => option.value)).toEqual(['', first.id, second.id])
  expect(chapter('First reference')).toBe('true')
  fireEvent.change(choices(), { target: { value: second.id } })
  expect(chapter('Second reference')).toBe('true')

  // Opting out stops following and does not queue the missed request:
  // turning it back on must not replay sequence 2.
  fireEvent.click(toggle)
  expect(toggle.checked).toBe(false)
  mounted.rerender(<Viewer view={view} follow={request(2)} />)
  expect(chapter('Second reference')).toBe('true')
  expect(screen.queryByLabelText('Other references')).toBeNull()
  fireEvent.click(toggle)
  expect(chapter('Second reference')).toBe('true')
  mounted.rerender(<Viewer view={view} follow={request(3)} />)
  expect(chapter('First reference')).toBe('true')

  // Stale revision, unknown identity, and stale session leave the
  // reading position where it is; unknown also clears the switcher.
  mounted.rerender(<Viewer view={view} follow={request(4, 'unknown', { ...s.version, revision: 0 })} />)
  expect(screen.getByLabelText('Other references')).toBeTruthy()
  expect(chapter('First reference')).toBe('true')
  mounted.rerender(<Viewer view={view} follow={request(5, 'unknown')} />)
  expect(screen.queryByLabelText('Other references')).toBeNull()
  expect(chapter('First reference')).toBe('true')

  const nextVersion = { ...s.version, revision: s.version.revision + 1 }
  const pending = request(6, 'step-a', nextVersion)
  mounted.rerender(<Viewer view={view} follow={pending} />)
  expect(screen.queryByLabelText('Other references')).toBeNull()
  mounted.rerender(<Viewer view={{ ...view, version: nextVersion }} follow={pending} />)
  expect(screen.getByLabelText('Other references')).toBeTruthy()
  expect(chapter('First reference')).toBe('true')
  mounted.rerender(<Viewer view={{ ...view, version: nextVersion }} follow={request(7, 'unknown', nextVersion)} />)
  mounted.rerender(<Viewer view={{ ...view, version: nextVersion }} follow={pending} />)
  expect(screen.queryByLabelText('Other references')).toBeNull()
  mounted.rerender(<Viewer view={{ ...view, version: nextVersion }} follow={request(8, 'step-a', { ...nextVersion, session: 0 })} />)
  expect(screen.queryByLabelText('Other references')).toBeNull()
  expect(chapter('First reference')).toBe('true')
  mounted.unmount()
})

// B01/B03/B15 at the reading-session layer: a stored explicit opt-out is
// restored for the same opening (collapse/dock/detach remounts), a stored
// session without the field defaults on, and a new reading session (a new
// successful opening) defaults on again. Existing tests only checked
// search/position restoration, never the follow choice.
test('Auto Follow choice is restored within one opening and defaults on for a new session', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const view = { draft, version: s.version }
  const stored = (extra: object) => JSON.stringify(
    { query: '', anchor: '', offset: 0, collapsed: [], toc: true, ...extra })
  const keys = ['follow-a', 'follow-b', 'follow-c'].map(id => readingKey(id))
  try {
    localStorage.setItem(keys[0], stored({ autoFollow: false }))
    localStorage.setItem(keys[1], stored({}))
    const first = render(<Viewer readingId="follow-a" view={view} />)
    expect(autoFollowToggle().checked).toBe(false)
    first.unmount()
    const legacy = render(<Viewer readingId="follow-b" view={view} />)
    expect(autoFollowToggle().checked).toBe(true)
    fireEvent.click(autoFollowToggle())
    legacy.unmount()
    const restored = render(<Viewer readingId="follow-b" view={view} />)
    expect(autoFollowToggle().checked).toBe(false)
    restored.unmount()
    const reopened = render(<Viewer readingId="follow-c" view={view} />)
    expect(autoFollowToggle().checked).toBe(true)
    reopened.unmount()
  } finally {
    keys.forEach(key => localStorage.removeItem(key))
  }
})

// B04/B06/B12: Tool and Chart references follow by their own identity
// (Tool identity / saved Chart ID), never by a same-named Step identity.
// Hidden references are skipped, the first visible match wins, the
// switcher reaches the others, and preview never follows or queues.
test('Auto Follow matches tool and chart identities and skips hidden references', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const heading = (text: string) => {
    const block = make('heading')
    Object.assign(block.content.props, { text })
    return block
  }
  const stepRef = (identity: string) => {
    const block = make('step-reference')
    if (block.content.type !== 'step-reference') throw Error('Expected Step Reference')
    block.content.props.identity = identity
    return block
  }
  const toolRef = (identity: string, hidden = false) => {
    const block = make('tool-reference')
    if (block.content.type !== 'tool-reference') throw Error('Expected Tool Reference')
    block.content.props.identity = identity
    if (hidden) block.common = { visible: false }
    return block
  }
  const chartRef = (chartId: string) => {
    const block = make('chart-reference')
    if (block.content.type !== 'chart-reference') throw Error('Expected Chart Reference')
    block.content.props.chart_id = chartId
    return block
  }
  const toolFirst = toolRef('shared'), toolSecond = toolRef('shared')
  const chartFirst = chartRef('shared-chart'), chartSecond = chartRef('shared-chart')
  draft.document.components = [
    heading('Step collision'), stepRef('shared'),
    heading('Tool first'), toolRef('shared', true), toolFirst,
    heading('Tool second'), toolSecond,
    heading('Step chart collision'), stepRef('shared-chart'),
    // A reference under a hidden parent is not a visible match either.
    { ...make('panel'), common: { visible: false },
      content: { type: 'panel', props: { title: '', children: [chartRef('shared-chart')] } } },
    heading('Chart first'), chartFirst,
    heading('Chart second'), chartSecond,
  ]
  const chart = { ...addChartPanel([], 'Main', ['Voltage'])[0], persistentId: 'shared-chart' }
  const references: ReferenceView = {
    template: { name: 'Example', tool_instances: [],
      workflow: { interaction: { enabled: false, max_active_command_status: 4096,
        buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } }, steps: [] },
      output_views: { charts: [chartPanelToSavedChart(chart)] } },
    identities: [],
  }
  const view = { draft, version: s.version, references }
  const request = (sequence: number, kind: 'step' | 'tool' | 'chart', identity: string) =>
    ({ version: s.version, kind, identity, sequence })
  const mounted = render(<Viewer view={view} />)
  const chapter = (name: string) => screen.getByRole('button', { name }).getAttribute('aria-current')
  const choices = () => screen.getByRole<HTMLSelectElement>('combobox', { name: 'Other references' })

  mounted.rerender(<Viewer view={view} follow={request(1, 'tool', 'shared')} />)
  expect(chapter('Tool first')).toBe('true')
  expect(Array.from(choices().options).map(option => option.value)).toEqual(['', toolFirst.id, toolSecond.id])
  expect(Array.from(choices().options).map(option => option.textContent))
    .toEqual(['Other references', 'Tool reference 1', 'Tool reference 2'])
  fireEvent.change(choices(), { target: { value: toolSecond.id } })
  expect(chapter('Tool second')).toBe('true')

  mounted.rerender(<Viewer view={view} follow={request(2, 'chart', 'shared-chart')} />)
  expect(chapter('Chart first')).toBe('true')
  expect(Array.from(choices().options).map(option => option.value)).toEqual(['', chartFirst.id, chartSecond.id])
  expect(Array.from(choices().options).map(option => option.textContent))
    .toEqual(['Other references', 'Chart reference 1', 'Chart reference 2'])
  fireEvent.change(choices(), { target: { value: chartSecond.id } })
  expect(chapter('Chart second')).toBe('true')

  mounted.rerender(<Viewer view={view} follow={request(3, 'step', 'shared')} />)
  expect(chapter('Step collision')).toBe('true')
  expect(screen.queryByLabelText('Other references')).toBeNull()

  mounted.rerender(<Viewer view={view} follow={request(4, 'tool', 'missing')} />)
  expect(chapter('Step collision')).toBe('true')

  // Preview ignores the request and marks it seen, so leaving preview
  // with the same request does not jump either.
  mounted.rerender(<Viewer preview view={view} follow={request(5, 'tool', 'shared')} />)
  expect(screen.queryByRole('checkbox', { name: 'Auto Follow' })).toBeNull()
  expect(screen.queryByRole('button', { name: 'Reading settings' })).toBeNull()
  expect(chapter('Step collision')).toBe('true')
  mounted.rerender(<Viewer view={view} follow={request(5, 'tool', 'shared')} />)
  expect(chapter('Step collision')).toBe('true')
  mounted.unmount()
})

// B07/B09/B14 in the detached reader: a follow event moves the reader,
// a stale-session event does not, and reader navigation (Go to Tool)
// only asks the main window to move without moving the reader itself.
test('detached reader follows current-session events and keeps its place on reader navigation', async () => {
  localStorage.removeItem('example-reading-session-test-reading')
  const s = snapshot(), draft = unpack(s.draft!)
  const heading = (text: string) => {
    const block = make('heading')
    Object.assign(block.content.props, { text })
    return block
  }
  const tool = make('tool-reference')
  if (tool.content.type !== 'tool-reference') throw Error('Expected Tool Reference')
  tool.content.props.identity = 'tool-a'
  tool.content.props.fields = ['name']
  draft.document.components = [heading('Tool teaching'), tool, heading('Later reading')]
  s.draft!.document = JSON.stringify(draft.document)
  const references: ReferenceView = {
    template: { name: 'Example', tool_instances: [{ id: 'supply', tool: 'powers', setup: {} }],
      workflow: { interaction: { enabled: false, max_active_command_status: 4096,
          buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } }, steps: [] } },
    identities: [{ id: 'tool-a', kind: 'tool', target: 'supply' }],
  }
  const current = { ...s, reference_view: references }
  const located: unknown[] = []
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_snapshot') return current
    if (command === 'example_locate') located.push(args)
  })
  const mounted = render(<I18nProvider windowLabel="example-viewer"><Child editor={false} /></I18nProvider>)
  try {
    // 09/17: the detached reader keeps Auto Follow (with its explanation)
    // and Dock, but no library, width, collapse or undock controls.
    await screen.findByRole('button', { name: 'Reading settings' })
    expect(screen.getByRole('button', { name: 'Dock' })).toBeTruthy()
    for (const name of ['Example Library', 'Collapse', 'Undock'])
      expect(screen.queryByRole('button', { name })).toBeNull()
    const toggle = autoFollowToggle()
    expect(screen.queryByRole('combobox', { name: 'Reading width' })).toBeNull()
    expect(screen.getByText(/step, tool, or chart selected in the main window/)).toBeTruthy()
    expect(toggle.checked).toBe(true)
    const chapter = (name: string) => screen.getByRole('button', { name }).getAttribute('aria-current')
    fireEvent.click(screen.getByRole('button', { name: 'Later reading' }))
    expect(chapter('Later reading')).toBe('true')
    await act(async () => handlers.get('example-follow')!({
      payload: { version: { session: 0, revision: 1 }, kind: 'tool', identity: 'tool-a', sequence: 1 },
    }))
    expect(chapter('Later reading')).toBe('true')
    await act(async () => handlers.get('example-follow')!({
      payload: { version: s.version, kind: 'tool', identity: 'tool-a', sequence: 2 },
    }))
    expect(chapter('Tool teaching')).toBe('true')
    fireEvent.click(screen.getByRole('button', { name: 'Later reading' }))
    click('Go to Tool Settings')
    await waitFor(() => expect(located).toEqual([
      { version: s.version, target: { kind: 'tool', id: 'tool-a' } },
    ]))
    expect(chapter('Later reading')).toBe('true')
    expect(toggle.checked).toBe(true)
  } finally {
    mounted.unmount()
    localStorage.removeItem('example-reading-session-test-reading')
  }
})


// B07/B08: reading step 5 and navigating from the teaching (detailed
// reference or overview) to step 3 only asks the main window to move;
// the reader stays on step 5 with follow still enabled. The main-window
// side of this direction is covered in app-run.test.tsx.
test('reader navigation to an earlier step keeps the current reading chapter', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const heading = (text: string) => {
    const block = make('heading')
    Object.assign(block.content.props, { text })
    return block
  }
  const stepRef = (identity: string) => {
    const block = make('step-reference')
    if (block.content.type !== 'step-reference') throw Error('Expected Step Reference')
    block.content.props.identity = identity
    block.content.props.fields = ['name']
    return block
  }
  const overview = make('workflow-overview')
  if (overview.content.type !== 'workflow-overview') throw Error('Expected Workflow Overview')
  overview.content.props.roots = ['step-3']
  draft.document.components = [
    heading('Overview'), overview,
    heading('Step 3 teaching'), stepRef('step-3'),
    heading('Step 5 teaching'), stepRef('step-5'),
  ]
  const references: ReferenceView = {
    template: { name: 'Example', tool_instances: [],
      workflow: { interaction: { enabled: false, max_active_command_status: 4096,
          buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps: [{ type: 'wait', id: 's3', duration_ms: 3 }, { type: 'wait', id: 's5', duration_ms: 5 }] } },
    identities: [
      { id: 'step-3', kind: 'step', target: 's3' },
      { id: 'step-5', kind: 'step', target: 's5' },
    ],
  }
  const locate = vi.fn()
  render(<Viewer view={{ draft, version: s.version, references, locate }} />)
  const chapter = (name: string) => screen.getByRole('button', { name }).getAttribute('aria-current')
  fireEvent.click(screen.getByRole('button', { name: 'Step 5 teaching' }))
  expect(chapter('Step 5 teaching')).toBe('true')
  fireEvent.click(screen.getAllByRole('button', { name: 'Go to Workflow Step' })[0])
  expect(locate).toHaveBeenCalledWith({ kind: 'step', id: 'step-3' })
  expect(chapter('Step 5 teaching')).toBe('true')
  fireEvent.click(screen.getByRole('button', { name: /^Go to Workflow Step: / }))
  expect(locate).toHaveBeenCalledTimes(2)
  expect(chapter('Step 5 teaching')).toBe('true')
  expect(autoFollowToggle().checked).toBe(true)
})

test('Workflow Overview keeps selected sections in current Workflow order, including nested branches and unavailable roots', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const overview = make('workflow-overview')
  if (overview.content.type !== 'workflow-overview') throw Error('Expected Workflow Overview')
  overview.content.props.roots = ['step-b', 'step-a', 'step-deleted']
  overview.content.props.note = 'Keep this teaching note'
  draft.document.components = [overview]
  const a: import('../src/workflow').WorkflowStep = {
    id: 'a', type: 'if', left: { source: 'literal', value: 1 }, operator: 'equal', right: { source: 'literal', value: 1 },
    then_steps: [{ id: 'loop', type: 'for', variable: 'i', range: { start: '0', stop: '1', step: '1' },
      steps: [{ id: 'inside', type: 'wait', duration_ms: 10 }] }],
    else_steps: [{ id: 'otherwise', type: 'while', left: { source: 'literal', value: 1 }, operator: 'equal',
      right: { source: 'literal', value: 0 }, max_iterations: 1, steps: [{ id: 'else-wait', type: 'wait', duration_ms: 10 }] }],
  }
  const b: import('../src/workflow').WorkflowStep = { id: 'b', type: 'wait', duration_ms: 20 }
  const references: import('../src/example/model').ReferenceView = {
    template: { name: 'Example', tool_instances: [], workflow: {
      interaction: { enabled: false, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } },
      steps: [a, b],
    } },
    identities: [
      { id: 'step-a', kind: 'step', target: 'a' },
      { id: 'step-b', kind: 'step', target: 'b' },
      { id: 'step-deleted', kind: 'step', deleted_target: 'deleted' },
    ],
  }
  const view = { draft, version: s.version, references }
  const mounted = render(<Viewer view={view} />)
  const orderedSteps = () => screen.getAllByRole('listitem').map(item => item.querySelector(':scope > strong')?.textContent)
  expect(orderedSteps()).toEqual([
    '1 · If / Else — Fixed value 1 == Fixed value 1',
    '1.IF.1 · For i = 0..1',
    '1.IF.1.1 · Wait — 10 ms',
    '1.ELSE.1 · While loop — Fixed value 1 == Fixed value 0 · Max iterations: 1',
    '1.ELSE.1.1 · Wait — 10 ms',
    '2 · Wait — 20 ms',
  ])
  expect(screen.queryByRole('button', { name: /Go to Workflow Step/ })).toBeNull()
  expect(screen.getByText('Reference unavailable: deleted')).toBeTruthy()
  expect(screen.getByText('Keep this teaching note')).toBeTruthy()
  mounted.rerender(<Viewer view={{ ...view, references: { ...references, template: {
    ...references.template, workflow: { ...references.template.workflow, steps: [b, a] },
  } } }} />)
  expect(orderedSteps()).toEqual([
    '1 · Wait — 20 ms',
    '2 · If / Else — Fixed value 1 == Fixed value 1',
    '2.IF.1 · For i = 0..1',
    '2.IF.1.1 · Wait — 10 ms',
    '2.ELSE.1 · While loop — Fixed value 1 == Fixed value 0 · Max iterations: 1',
    '2.ELSE.1.1 · Wait — 10 ms',
  ])
  expect(screen.getByText('Keep this teaching note')).toBeTruthy()
})



// A01-A04, A10: custom teaching titles replace the localized component
// name (exactly one title), blank titles fall back per language, and
// the teaching order is title, author note, selected fields,
// navigation, expected result. Existing tests only checked that notes
// and fields appear somewhere.
test('teaching titles replace the component name and author notes precede selected fields', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const step = make('step-reference'), tool = make('tool-reference')
  const chart = make('chart-reference'), overview = make('workflow-overview')
  if (step.content.type !== 'step-reference' || tool.content.type !== 'tool-reference' ||
      chart.content.type !== 'chart-reference' || overview.content.type !== 'workflow-overview')
    throw Error('Expected references')
  Object.assign(step.content.props, { identity: 'step-a', fields: ['name'], note: 'Step why',
    teaching_title: 'Set <the> supply & "check" it' })
  Object.assign(tool.content.props, { identity: 'tool-a', fields: ['name'], note: 'Tool why',
    teaching_title: 'Meet the supply' })
  Object.assign(chart.content.props, { chart_id: 'chart-a', fields: ['title'], note: 'Chart why',
    teaching_title: 'Read the chart', expected_text: 'A flat line' })
  Object.assign(overview.content.props, { roots: [], note: 'Overview why', teaching_title: 'The whole flow' })
  draft.document.components = [step, tool, chart, overview]
  const panel = { ...addChartPanel([], 'Main', ['Voltage'])[0], persistentId: 'chart-a', title: 'Voltage chart' }
  const references: ReferenceView = {
    template: { name: 'Example', tool_instances: [{ id: 'supply', tool: 'powers', setup: {} }],
      output_views: { charts: [chartPanelToSavedChart(panel)] },
      workflow: { interaction: { enabled: false, max_active_command_status: 4096,
          buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps: [{ type: 'wait', id: 'w1', duration_ms: 10 },
          { type: 'output', id: 'o1', name: 'Voltage', page: 'Main', value: { source: 'literal', value: 3 } }] } },
    identities: [{ id: 'step-a', kind: 'step', target: 'w1' }, { id: 'tool-a', kind: 'tool', target: 'supply' }],
  }
  const locate = vi.fn()
  const view = { draft, version: s.version, references, locate }
  const mounted = render(<Viewer view={view} />)
  const text = mounted.container.textContent ?? ''
  for (const title of ['Set <the> supply & "check" it', 'Meet the supply', 'Read the chart', 'The whole flow'])
    expect(text).toContain(title)
  for (const fallback of ['Step reference', 'Tool reference', 'Chart reference', 'Workflow overview'])
    expect(text).not.toContain(fallback)
  const order = ['Set <the> supply', 'Step why', 'Name', 'Go to Workflow Step',
    'Meet the supply', 'Tool why', 'Powers', 'Go to Tool Settings',
    'Read the chart', 'Chart why', 'Voltage chart', 'Go to Chart', 'Expected result', 'A flat line',
    'The whole flow', 'Overview why', '1 · Wait']
  const positions = order.map(part => text.indexOf(part))
  expect(positions.every((position, index) => position >= 0 && (index === 0 || position > positions[index - 1]))).toBe(true)
  click('Go to Tool Settings')
  expect(locate).toHaveBeenCalledWith({ kind: 'tool', id: 'tool-a' })
  click('Go to Chart')
  expect(locate).toHaveBeenCalledWith({ kind: 'chart', id: 'chart-a' })

  // Blank or absent titles and notes fall back or disappear entirely,
  // and an empty field selection leaves no empty list.
  step.content.props.teaching_title = ' \t\n '
  step.content.props.note = '  \n\u0085\uFEFF '
  chart.content.props.expected_text = '\u0085\uFEFF'
  step.content.props.fields = []
  tool.content.props.teaching_title = ''
  delete chart.content.props.teaching_title
  delete overview.content.props.teaching_title
  mounted.rerender(<Viewer view={{ ...view }} />)
  const blankText = mounted.container.textContent ?? ''
  for (const fallback of ['Step reference', 'Tool reference', 'Chart reference', 'Workflow overview'])
    expect(blankText).toContain(fallback)
  expect(blankText).not.toMatch(/[\u0085\uFEFF]/)
  expect(blankText).not.toContain('Expected result')
  expect(mounted.container.querySelectorAll('.ex-panel dl')).toHaveLength(2)
  // Every reference type x absent/empty/whitespace/padded title.
  const fallbacks = ['Step reference', 'Tool reference', 'Chart reference', 'Workflow overview']
  const propsList = [step.content.props, tool.content.props, chart.content.props, overview.content.props]
  for (const [index, props] of propsList.entries()) {
    const variants = [
      [undefined, fallbacks[index]], ['', fallbacks[index]],
      [' \t\n\u00a0\u3000', fallbacks[index]], ['\u0085\uFEFF', fallbacks[index]],
      ['\u0085Padded title\uFEFF', 'Padded title'],
    ]
    for (const [variant, expected] of variants) {
      if (variant === undefined) delete props.teaching_title
      else props.teaching_title = variant
      mounted.rerender(<Viewer view={{ ...view }} />)
      const titles = Array.from(mounted.container.querySelectorAll('.ex-panel > strong'))
        .map(node => node.textContent)
      expect(titles[index]).toBe(expected)
    }
    delete props.teaching_title
  }
  mounted.unmount()
  const zh = render(<I18nProvider initialLanguage="zh-TW"><Viewer view={view} /></I18nProvider>)
  for (const fallback of ['步驟引用', '工具引用', '圖表引用', '流程概覽'])
    expect(zh.container.textContent).toContain(fallback)
})

// A05-A09, A14: the overview summary comes from the first visible,
// resolving, non-blank Step Reference in document order; hidden
// parents, blank and unresolved references never supply one, and the
// detailed reference does not repeat it.
test('workflow overview shows the first visible valid step summary under each step', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const ref = (identity: string, summary?: string) => {
    const block = make('step-reference')
    if (block.content.type !== 'step-reference') throw Error('Expected Step Reference')
    block.content.props.identity = identity
    block.content.props.fields = ['name']
    if (summary !== undefined) block.content.props.step_summary = summary
    return block
  }
  const hiddenPanel = make('panel')
  if (hiddenPanel.content.type !== 'panel') throw Error('Expected Panel')
  hiddenPanel.common = { visible: false }
  hiddenPanel.content.props.children = [ref('step-a', 'Hidden summary')]
  const column = make('column')
  if (column.content.type !== 'column') throw Error('Expected Column')
  column.content.props.children = [ref('step-inside', 'Nested summary')]
  const overview = make('workflow-overview'), scoped = make('workflow-overview')
  if (overview.content.type !== 'workflow-overview' || scoped.content.type !== 'workflow-overview')
    throw Error('Expected Workflow Overview')
  scoped.content.props.roots = ['step-branch']
  const hiddenSelf = ref('step-a', 'Self-hidden summary')
  hiddenSelf.common = { visible: false }
  draft.document.components = [
    hiddenPanel,
    hiddenSelf,
    ref('step-a', '\u0085\uFEFF'),
    ref('step-a', '\uFEFFFirst visible summary\u0085'),
    ref('step-a', 'Later summary'),
    column,
    ref('step-branch', 'Branch summary'),
    ref('step-other', 'Else summary'),
    ref('step-loop', 'Loop summary'),
    ref('step-nested', 'Inside loop summary'),
    ref('step-gone', 'Deleted summary'),
    ref('step-unknown', 'Unknown summary'),
    overview,
    scoped,
  ]
  const wait = (id: string): import('../src/workflow').WorkflowStep => ({ type: 'wait', id, duration_ms: 10 })
  const steps: import('../src/workflow').WorkflowStep[] = [
    wait('a'),
    { id: 'branch', type: 'if', left: { source: 'literal', value: 1 }, operator: 'equal',
      right: { source: 'literal', value: 1 }, then_steps: [wait('inside')], else_steps: [wait('other')] },
    { id: 'loop', type: 'for', variable: 'i', range: { start: '0', stop: '1', step: '1' }, steps: [wait('nested')] },
    wait('gone'),
  ]
  const identities: ReferenceView['identities'] = [
    { id: 'step-a', kind: 'step', target: 'a' },
    { id: 'step-branch', kind: 'step', target: 'branch' },
    { id: 'step-inside', kind: 'step', target: 'inside' },
    { id: 'step-other', kind: 'step', target: 'other' },
    { id: 'step-loop', kind: 'step', target: 'loop' },
    { id: 'step-nested', kind: 'step', target: 'nested' },
    // The original Step was deleted and a new Step reuses its ID; the
    // tombstone must not bind the deleted summary to the new Step.
    { id: 'step-gone', kind: 'step', deleted_target: 'gone' },
    { id: 'step-new', kind: 'step', target: 'gone' },
  ]
  const template = { name: 'Example', tool_instances: [], workflow: {
    interaction: { enabled: false, max_active_command_status: 4096,
      buffer: { enabled: false, mode: 'fifo' as const, overflow_policy: 'fail-run' as const } },
    steps,
  } }
  const locate = vi.fn()
  const view = { draft, version: s.version, references: { template, identities }, locate }
  const mounted = render(<Viewer view={view} />)
  const text = mounted.container.textContent ?? ''
  expect(text.match(/First visible summary/g)).toHaveLength(1)
  for (const absent of ['Hidden summary', 'Self-hidden summary', 'Later summary', 'Deleted summary', 'Unknown summary'])
    expect(text).not.toContain(absent)
  for (const present of ['Nested summary', 'Branch summary', 'Else summary', 'Loop summary', 'Inside loop summary'])
    expect(text).toContain(present)
  // The summary sits below the clickable Step name, which still navigates.
  const firstItem = Array.from(mounted.container.querySelectorAll('li'))
    .find(item => item.textContent?.includes('First visible summary'))!
  expect(firstItem.querySelector(':scope > button')?.textContent).toContain('1 · Wait')
  expect(firstItem.querySelector(':scope > p')?.textContent).toBe('First visible summary')
  fireEvent.click(firstItem.querySelector(':scope > button')!)
  expect(locate).toHaveBeenCalledWith({ kind: 'step', id: 'step-a' })
  // The summary is searchable teaching text.
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'First visible summary' } })
  click('Search')
  expect(screen.getByText('1 / 1')).toBeTruthy()
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: '' } })
  // A Step without any summary keeps the plain overview entry.
  const plainItem = Array.from(mounted.container.querySelectorAll('li'))
    .find(item => item.textContent?.includes('4 · Wait'))!
  expect(plainItem.querySelector(':scope > p')).toBeNull()
  // The scoped overview repeats only its own branch summaries.
  expect(text.match(/Branch summary/g)).toHaveLength(2)
  expect(text.match(/Nested summary/g)).toHaveLength(2)

  // Moving and renaming (identity target change) keeps the summary.
  const movedSteps = [steps[1], steps[2], steps[3], wait('a-renamed')]
  const movedIdentities = identities.map(identity =>
    identity.id === 'step-a' ? { ...identity, target: 'a-renamed' } : identity)
  mounted.rerender(<Viewer view={{ ...view,
    references: { template: { ...template, workflow: { ...template.workflow, steps: movedSteps } },
      identities: movedIdentities } }} />)
  const movedItem = Array.from(mounted.container.querySelectorAll('li'))
    .find(item => item.textContent?.includes('First visible summary'))!
  expect(movedItem.querySelector(':scope > button')?.textContent).toContain('4 · Wait')

  // Deleting the Step removes the summary even though a new Step with
  // the same position and name exists under a fresh identity.
  const deletedIdentities = movedIdentities.map(identity =>
    identity.id === 'step-a' ? { id: 'step-a', kind: 'step' as const, deleted_target: 'a-renamed' } : identity)
    .concat({ id: 'step-recreated', kind: 'step', target: 'a-renamed' })
  mounted.rerender(<Viewer view={{ ...view,
    references: { template: { ...template, workflow: { ...template.workflow, steps: movedSteps } },
      identities: deletedIdentities } }} />)
  expect(mounted.container.textContent).not.toContain('First visible summary')
  expect(mounted.container.textContent).toContain('Reference unavailable: a-renamed')
})

// A11: teaching title and step summary edit in the Inspector, appear
// in Preview, survive Apply, undo/redo, and clearing them omits the
// fields from the submitted document.
test('editor edits teaching title and step summary through preview, apply and undo', async () => {
  const initial = snapshot()
  const draft = unpack(initial.draft!)
  const step = make('step-reference'), overview = make('workflow-overview')
  if (step.content.type !== 'step-reference' || overview.content.type !== 'workflow-overview')
    throw Error('Expected references')
  step.common = { name: 'Step teaching' }
  step.content.props.identity = 'step-a'
  draft.document.components = [step, overview]
  const references: ReferenceView = {
    template: { name: 'Example', tool_instances: [], workflow: {
      interaction: { enabled: false, max_active_command_status: 4096,
        buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } },
      steps: [{ type: 'wait', id: 'w1', duration_ms: 10 }],
    } },
    identities: [{ id: 'step-a', kind: 'step', target: 'w1' }],
  }
  initial.reference_view = references
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  let submitted: Snapshot['draft'] = null
  let request = ''
  let current = initial
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return current
    if (command === 'example_submit') {
      const submission = args as { draft: Snapshot['draft']; request: string }
      submitted = submission.draft
      request = submission.request
      current = { ...current, draft: submitted, version: { ...current.version, revision: current.version.revision + 1 } }
    }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} })
  render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  click('Step teaching')
  const title = () => screen.getByLabelText<HTMLInputElement>('Teaching title')
  const summary = () => screen.getByLabelText<HTMLTextAreaElement>('Step summary')
  expect(title().value).toBe('')
  expect(summary().value).toBe('')
  fireEvent.change(title(), { target: { value: 'Wait for the supply' } })
  fireEvent.change(summary(), { target: { value: 'Let the output settle' } })
  click('Preview')
  expect(screen.getByText('Wait for the supply')).toBeTruthy()
  expect(screen.getByText('Let the output settle')).toBeTruthy()
  click('Edit Example')
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const appliedStep = unpack(submitted!).document.components[0]
  if (appliedStep.content.type !== 'step-reference') throw Error('Expected Step Reference')
  expect(appliedStep.content.props.teaching_title).toBe('Wait for the supply')
  expect(appliedStep.content.props.step_summary).toBe('Let the output settle')
  await act(async () => handlers.get('example-finish')!(
    { payload: { request, version: current.version, completed: true, reset: false } }))
  click('Undo')
  expect(summary().value).toBe('')
  click('Undo')
  expect(title().value).toBe('')
  click('Redo')
  click('Redo')
  expect(title().value).toBe('Wait for the supply')
  expect(summary().value).toBe('Let the output settle')
  // Converting the overview keeps the summary under its Step.
  click('Workflow overview')
  click('Convert to text')
  expect(screen.getByText('1 · Wait — 10 ms')).toBeTruthy()
  expect(screen.getByText('Let the output settle')).toBeTruthy()
  click('Undo')
  click('Step teaching')
  // Clearing both fields omits them from the document entirely.
  fireEvent.change(title(), { target: { value: '' } })
  fireEvent.change(summary(), { target: { value: '' } })
  submitted = null
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  expect(submitted!.document).not.toContain('teaching_title')
  expect(submitted!.document).not.toContain('step_summary')
})

test('Step Reference Bindings includes buffer Count and message output references independently of Arguments', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const block = make('step-reference')
  if (block.content.type !== 'step-reference') throw Error('Expected Step Reference')
  block.content.props.identity = 'step-a'
  block.content.props.fields = ['bindings']
  block.content.props.note = 'Author binding note'
  draft.document.components = [block]
  const view = (step: import('../src/workflow').WorkflowStep) => ({
    draft, version: s.version,
    references: {
      template: { name: 'Example', tool_instances: [], workflow: {
        interaction: { enabled: true, max_active_command_status: 4096, buffer: { enabled: true, mode: 'fifo' as const, overflow_policy: 'fail-run' as const } },
        steps: [step],
      } },
      identities: [{ id: 'step-a', kind: 'step' as const, target: step.id }],
    },
  })
  const buffer = (count: import('../src/inputValue').ExpressionOperandWire): import('../src/workflow').WorkflowStep => ({
    type: 'bg-interaction', id: 'read', background_id: 'background-1', timeout_ms: null,
    operation: { kind: 'get-buffer-data', read_mode: 'peek', selection: { kind: 'count', count } },
  })
  const mounted = render(<Viewer view={view(buffer({ source: 'variable', variable: 'sample-count' }))} />)
  expect(screen.getByText('Bindings')).toBeTruthy()
  expect(screen.getByText('Count: Variable sample-count')).toBeTruthy()
  expect(mounted.container.textContent).not.toContain('"variable"')
  expect(screen.queryByText('Arguments')).toBeNull()
  mounted.rerender(<Viewer view={view(buffer({ source: 'step-output', step_id: 'size', pointer: '/count' }))} />)
  expect(screen.getByText('Count: Reference unavailable: size count')).toBeTruthy()
  expect(screen.queryByText(/sample-count/)).toBeNull()
  mounted.rerender(<Viewer view={view(buffer({ source: 'literal', value: 4 }))} />)
  expect(screen.getByText('Count: Fixed value 4')).toBeTruthy()
  mounted.rerender(<Viewer view={view({ type: 'show-message', id: 'read', target: 'message-1', fields: [
    { kind: 'text', text: 'Plain message', newline: false },
    { kind: 'output', step_id: 'measure', pointer: '/voltage', newline: true },
  ] })} />)
  expect(screen.getByText(/Output: Reference unavailable: measure voltage/)).toBeTruthy()
  expect(screen.queryByText(/Plain message/)).toBeNull()
  mounted.rerender(<Viewer view={view({ type: 'output', id: 'read', page: 'Results', name: 'Value', value: { source: 'variable', variable: 'existing-value' } })} />)
  expect(screen.getByText('Source: Variable existing-value')).toBeTruthy()
  mounted.rerender(<Viewer view={view({ type: 'tool-action', id: 'read', target: 'meters-1', action: 'measure', arguments: {}, bindings: { range: { source: 'variable', variable: 'existing-range' } } })} />)
  expect(screen.getByText('range: Variable existing-range')).toBeTruthy()
  mounted.rerender(<Viewer view={view({ type: 'if', id: 'read', operator: 'equal', left: { source: 'variable', variable: 'condition' }, right: { source: 'literal', value: 1 }, then_steps: [], else_steps: [] })} />)
  expect(screen.getByText('Left: Variable condition')).toBeTruthy()
  expect(screen.getByText('Author binding note')).toBeTruthy()
  block.content.props.fields = ['arguments']
  mounted.rerender(<Viewer view={view(buffer({ source: 'variable', variable: 'sample-count' }))} />)
  expect(screen.getByText('Arguments')).toBeTruthy()
  expect(screen.queryByText('Bindings')).toBeNull()
  expect(screen.getByText('Count: Variable sample-count')).toBeTruthy()
})

test.each(['overview', 'column', 'target-bound column'] as const)('cross-Example paste of %s respects concrete identity references and keeps the destination intact', async kind => {
  const makeSession = (session: number, stepId: string): Snapshot => {
    const s = snapshot()
    return { ...s, version: { session, revision: session }, reference_view: {
      template: { name: 'Example', tool_instances: [], workflow: {
        interaction: { enabled: false, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps: [{ type: 'wait', id: stepId, duration_ms: 10 }],
      } },
      identities: [{ id: 'step-a', kind: 'step', target: stepId }],
    } }
  }
  const first = makeSession(1, 'source-step')
  const source = unpack(first.draft!)
  const overview = make('workflow-overview')
  if (overview.content.type !== 'workflow-overview') throw Error('Expected Workflow Overview')
  overview.content.props.note = 'Copied teaching note'
  overview.common = { name: 'Whole workflow', width: 300 }
  const scoped = make('workflow-overview')
  if (scoped.content.type !== 'workflow-overview') throw Error('Expected Workflow Overview')
  scoped.content.props.roots = ['step-a']
  const column = make('column')
  if (column.content.type !== 'column') throw Error('Expected Column')
  column.common = { name: 'Copied column' }
  column.content.props.children = kind === 'target-bound column' ? [overview, scoped] : [overview]
  const sourceBlock = kind === 'overview' ? overview : column
  source.document.components = [sourceBlock]
  source.document.identities = first.reference_view!.identities
  first.draft = { ...source, document: JSON.stringify(source.document) }
  const second = makeSession(2, 'destination-step')
  const destination = unpack(second.draft!)
  destination.document.identities = second.reference_view!.identities
  second.draft = { ...destination, document: JSON.stringify(destination.document) }
  let current = first
  let owner = ''
  let submitted: Snapshot['draft'] = null
  let request = ''
  const actions: string[] = []
  const imported: string[] = []
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return current
    if (command === 'example_clipboard_marker') return (args as { request: string }).request === owner
    if (command === 'example_clipboard') {
      const { request, tokens } = args as { request: string; tokens: number[] | null }
      if (tokens !== null) { owner = request; return {} }
      if (owner !== request) throw Error('Invalid clipboard request')
      imported.push(request)
      return {}
    }
    if (command === 'example_submit') {
      const submission = args as { action: string; draft: Snapshot['draft']; request: string }
      actions.push(submission.action)
      request = submission.request
      submitted = submission.draft
      current = { ...current, version: { ...current.version, revision: current.version.revision + 1 }, draft: submitted ?? current.draft }
    }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  const firstEditor = render(<Editor initial={first} />)
  await screen.findByRole('button', { name: 'Apply' })
  const name = sourceBlock.common!.name!
  click(name)
  click('Copy')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(false))
  expect(owner).not.toBe('')
  firstEditor.unmount()
  current = second
  render(<Editor initial={second} />)
  await screen.findByRole('button', { name: 'Apply' })
  await act(async () => { click('Paste') })
  if (kind === 'target-bound column') {
    expect((await screen.findByRole('alert')).textContent).toMatch(/identities cannot be matched safely/)
    expect(imported).toEqual([])
    expect(screen.queryByRole('button', { name })).toBeNull()
    expect(screen.getByRole('button', { name: 'Spacer' })).toBeTruthy()
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Undo' }).disabled).toBe(true)
    expect(actions).toEqual([])
    return
  }
  expect(imported).toEqual([owner])
  expect(screen.getByRole('button', { name })).toBeTruthy()
  click('Undo')
  expect(screen.queryByRole('button', { name })).toBeNull()
  click('Redo')
  expect(screen.getByRole('button', { name })).toBeTruthy()
  click('Preview')
  expect(screen.getByText('Copied teaching note')).toBeTruthy()
  expect(screen.getByText(/1 · Wait — 10 ms/)).toBeTruthy()
  expect(screen.queryByText(/source-step|destination-step/)).toBeNull()
  click('Edit Example')
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const result = unpack(submitted!)
  expect(result.document.identities).toEqual(destination.document.identities)
  expect(result.document.components).toHaveLength(2)
  const pasted = result.document.components[1]
  expect(pasted.id).not.toBe(sourceBlock.id)
  const pastedOverview = pasted.content.type === 'column' ? pasted.content.props.children[0] : pasted
  expect(pastedOverview.id).not.toBe(overview.id)
  expect(pastedOverview.common).toEqual(overview.common)
  expect(pastedOverview.content).toEqual(overview.content)
  await act(async () => handlers.get('example-finish')!({ payload: { request, version: current.version, completed: true, reset: false } }))
  await act(async () => { click('Save Example') })
  expect(actions).toEqual(['apply', 'save'])
})


// Exercise the actual authoring transaction; the converted document no longer
// depends on the live Reference projection after Apply or reloading its wire.
test('Reference editing follows current order and Convert preserves selected configuration and author content', async () => {
  const initial = snapshot()
  const draft = unpack(initial.draft!)
  const step = make('step-reference'), tool = make('tool-reference'), chart = make('chart-reference')
  const full = make('workflow-overview'), scoped = make('workflow-overview'), missing = make('step-reference')
  if (step.content.type !== 'step-reference' || tool.content.type !== 'tool-reference' || chart.content.type !== 'chart-reference' ||
      full.content.type !== 'workflow-overview' || scoped.content.type !== 'workflow-overview' || missing.content.type !== 'step-reference') throw Error('Expected references')
  step.common = { name: 'Step teaching' }
  tool.common = { name: 'Tool teaching' }
  chart.common = { name: 'Chart teaching' }
  full.common = { name: 'Whole workflow teaching' }
  scoped.common = { name: 'Selected workflow teaching' }
  missing.common = { name: 'Missing teaching' }
  Object.assign(step.content.props, { identity: 'step-a', fields: ['name', 'position', 'bindings'], note: 'Step author note',
    teaching_title: 'Read the buffer', step_summary: 'Read the buffer purpose' })
  Object.assign(tool.content.props, { identity: 'tool-a', fields: ['setup', 'tool', 'name', 'name'], note: 'Tool author note' })
  Object.assign(chart.content.props, { chart_id: 'chart-a', fields: ['settings', 'source', 'title', 'title'], expected_image: 'assets/result.png', expected_text: 'Expected voltage', note: 'Chart author note' })
  full.content.props.note = 'Full author note'
  Object.assign(scoped.content.props, { roots: ['step-a', 'step-b', 'step-missing'], note: 'Scoped author note' })
  Object.assign(missing.content.props, { identity: 'step-missing', note: 'Missing author note' })
  draft.document.components = [step, tool, chart, full, scoped, missing]
  draft.files['assets/result.png'] = { token: 15, size: 4, binding: null }
  const panel = { ...addChartPanel([], 'Main', ['Voltage'])[0], persistentId: 'chart-a', title: 'Voltage chart' }
  const references: import('../src/example/model').ReferenceView = {
    template: { name: 'Example', tool_instances: [
      { id: 'power-b', tool: 'powers', setup: {} },
      { id: 'power-a', display_name: 'Supply A', tool: 'powers', setup: { protection: { channels: [{ channel: 1, ovp_voltage: 5 }] } } },
    ], output_views: { charts: [chartPanelToSavedChart(panel)] }, workflow: {
      interaction: { enabled: true, max_active_command_status: 4096, buffer: { enabled: true, mode: 'fifo', overflow_policy: 'fail-run' } },
      steps: [
        { type: 'if', id: 'branch', left: { source: 'literal', value: 1 }, right: { source: 'literal', value: 1 }, operator: 'equal',
          then_steps: [{ type: 'wait', id: 'inside', duration_ms: 10 }], else_steps: [] },
        { type: 'bg-interaction', id: 'read', background_id: 'background-1', timeout_ms: null,
          operation: { kind: 'get-buffer-data', read_mode: 'peek', selection: { kind: 'count', count: { source: 'variable', variable: 'sample-count' } } } },
        { type: 'output', id: 'voltage', name: 'Voltage', page: 'Main', value: { source: 'literal', value: 3 } },
      ],
    } },
    identities: [
      { id: 'step-a', kind: 'step', target: 'read' }, { id: 'step-b', kind: 'step', target: 'branch' },
      { id: 'step-inside', kind: 'step', target: 'inside' }, { id: 'step-output', kind: 'step', target: 'voltage' },
      { id: 'step-missing', kind: 'step', deleted_target: 'gone' },
      { id: 'tool-a', kind: 'tool', target: 'power-a' }, { id: 'tool-b', kind: 'tool', target: 'power-b' },
    ],
  }
  draft.document.identities = references.identities
  initial.reference_view = references
  initial.draft = { ...draft, document: JSON.stringify(draft.document) }
  let submitted: Snapshot['draft'] = null
  let request = ''
  let current = initial
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_running') return false
    if (command === 'example_snapshot') return current
    if (command === 'example_submit') {
      const submission = args as { draft: Snapshot['draft']; request: string }
      submitted = submission.draft
      request = submission.request
      current = { ...current, draft: submitted, version: { ...current.version, revision: current.version.revision + 1 } }
    }
  })
  vi.stubGlobal('requestAnimationFrame', () => 0)
  vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} })
  const editor = render(<Editor initial={initial} />)
  await screen.findByRole('button', { name: 'Apply' })
  const properties = () => within(screen.getByRole('heading', { name: 'Properties' }).closest('section')!)
  const relink = () => properties().getByLabelText<HTMLSelectElement>('Relink target')
  click('Step teaching')
  expect(Array.from(relink().options).map(option => option.value)).toEqual(['step-b', 'step-inside', 'step-a', 'step-output'])
  expect(relink().value).toBe('step-a')
  fireEvent.change(relink(), { target: { value: 'step-b' } })
  fireEvent.change(relink(), { target: { value: 'step-a' } })
  const name = () => properties().getByRole('checkbox', { name: 'Name' })
  fireEvent.click(name())
  fireEvent.click(name())
  click('＋ Step reference')
  expect(relink().value).toBe('step-b')
  click('Remove reference')
  click('Tool teaching')
  expect(Array.from(relink().options).map(option => option.value)).toEqual(['tool-b', 'tool-a'])
  expect(relink().value).toBe('tool-a')
  click('Step teaching')
  click('Convert to text')
  click('Undo')
  expect(relink().value).toBe('step-a')
  click('Redo')
  expect(properties().queryByLabelText('Relink target')).toBeNull()
  for (const label of ['Tool teaching', 'Chart teaching', 'Whole workflow teaching', 'Selected workflow teaching', 'Missing teaching']) {
    click(label)
    click('Convert to text')
  }
  click('Apply')
  await waitFor(() => expect(submitted).not.toBeNull())
  const saved = unpack(submitted!)
  expect(saved.document.components.map(block => block.id)).toEqual(draft.document.components.map(block => block.id))
  const textOf = (id: string) => {
    const content = saved.document.components.find(block => block.id === id)!.content
    const rich = content.type === 'column' ? content.props.children[0].content : content
    if (rich.type !== 'rich-text') throw Error('Expected converted rich text')
    return rich.props.blocks.flatMap(block => block.type === 'paragraph' ? block.props.spans.map(span => span.text) : []).join('\n')
  }
  const stepText = textOf(step.id)
  expect(stepText).toContain('Name:')
  expect(stepText.indexOf('Name:')).toBeLessThan(stepText.indexOf('Position:'))
  expect(stepText).toContain('Position: 2')
  expect(stepText).toContain('Bindings: Count: Variable sample-count')
  expect(stepText).not.toContain('"variable"')
  expect(stepText).not.toContain('Arguments:')
  expect(stepText).toContain('Step author note')
  // Convert keeps the teaching order and preserves the summary as
  // author content instead of dropping it with the reference.
  expect(stepText.indexOf('Read the buffer')).toBeLessThan(stepText.indexOf('Step author note'))
  expect(stepText.indexOf('Step author note')).toBeLessThan(stepText.indexOf('Read the buffer purpose'))
  expect(stepText.indexOf('Read the buffer purpose')).toBeLessThan(stepText.indexOf('Name:'))
  expect(textOf(tool.id)).toContain('Supply A · Powers')
  expect(textOf(tool.id)).not.toContain('power-a')
  expect(textOf(tool.id)).toContain('OVP Voltage (V): 5')
  expect(textOf(tool.id)).not.toContain('ovp_voltage')
  expect(textOf(tool.id)).toContain('Tool author note')
  expect(textOf(tool.id).match(/^(Name|Tool|Setup):/gm)).toEqual(['Setup:', 'Tool:', 'Name:'])
  expect(textOf(chart.id)).toContain('Voltage chart')
  expect(textOf(chart.id).match(/^(Title|Source|Settings):/gm)).toEqual(['Settings:', 'Source:', 'Title:'])
  expect(textOf(chart.id)).toContain('Page: Main')
  expect(textOf(chart.id)).toContain('Output field: Voltage (Fixed value 3)')
  expect(textOf(chart.id)).toContain('Chart type: Line')
  expect(textOf(chart.id)).not.toContain('"type"')
  expect(textOf(chart.id)).toContain('Expected voltage')
  expect(textOf(chart.id)).toContain('Chart author note')
  const chartContent = saved.document.components.find(block => block.id === chart.id)!.content
  expect(chartContent.type).toBe('column')
  if (chartContent.type !== 'column') throw Error('Expected image column')
  expect(chartContent.props.children[1].content).toMatchObject({ type: 'image', props: { asset: 'assets/result.png' } })
  expect(saved.files['assets/result.png']).toEqual(draft.files['assets/result.png'])
  for (const overview of [full, scoped]) {
    const text = textOf(overview.id)
    expect(text).toContain('1.IF.1')
    expect(text).toContain('THEN')
    expect(text.indexOf('1 · If / Else')).toBeLessThan(text.indexOf('2 · Get Buffer Data'))
    expect(text).not.toContain('(branch)')
    expect(text).toContain(overview === full ? 'Full author note' : 'Scoped author note')
  }
  expect(textOf(full.id)).toContain('3 · Output — Voltage: Fixed value 3')
  expect(textOf(scoped.id)).not.toContain('3 · Output')
  expect(textOf(scoped.id)).toContain('Reference unavailable: gone')
  expect(textOf(missing.id)).toContain('Reference unavailable: gone')
  expect(textOf(missing.id)).toContain('Missing author note')
  expect(saved.document.identities).toEqual(references.identities)
  await act(async () => handlers.get('example-finish')!({ payload: { request, version: current.version, completed: true, reset: false } }))
  editor.unmount()
  render(<Viewer view={{ draft: saved, version: current.version, references: { ...references, identities: [] } }} />)
  expect(screen.getByText('Step author note')).toBeTruthy()
  expect(screen.getByText('Position: 2')).toBeTruthy()
  expect(screen.getByText('Expected voltage')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Go to Workflow Step' })).toBeNull()
})

test('reader Reference text is readable for tools, steps, charts and unknown nested settings', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const block = (kind: Parameters<typeof make>[0], props: object) => {
    const item = make(kind)
    Object.assign(item.content.props, props)
    return item
  }
  const supply = block('tool-reference', { identity: 'tool-supply', fields: ['name', 'tool', 'setup'] })
  const meter = block('tool-reference', { identity: 'tool-meter', fields: ['name', 'tool', 'setup'] })
  const serial = block('tool-reference', { identity: 'tool-serial', fields: ['name', 'tool', 'setup'] })
  const duplicate = block('tool-reference', { identity: 'tool-dup-a', fields: ['name', 'tool', 'setup'] })
  const unknown = block('tool-reference', { identity: 'tool-unknown', fields: ['name', 'tool', 'setup'] })
  const overview = block('workflow-overview', { roots: [], note: '' })
  const scoped = block('workflow-overview', { roots: ['step-measure'], note: '' })
  const publish = block('step-reference', {
    identity: 'step-publish',
    fields: ['name', 'position', 'type', 'target', 'arguments', 'bindings'],
    note: '',
  })
  const chart = block('chart-reference', {
    chart_id: 'dc-reading', fields: ['title', 'source', 'settings'],
    expected_text: 'Simulated reading may differ from 2.5 V. Confirm output off.', note: '',
  })
  const code = block('code-block', { language: 'hex', text: '41 42 0D 0A' })
  draft.document.components = [supply, meter, serial, duplicate, unknown, overview, scoped, publish, chart, code]
  draft.files['resources/command.bin'] = { token: 7, size: 4, binding: 1 }
  const panel = {
    ...addChartPanel([], 'DC Voltage', ['Voltage (V)'])[0],
    persistentId: 'dc-reading', title: 'DC Voltage', showLegend: false,
    seriesColors: { 'Voltage (V)': '#ff0000' },
  }
  panel.yAxis = { ...panel.yAxis, min: 0 }
  const references: import('../src/example/model').ReferenceView = {
    template: {
      name: 'Example',
      tool_instances: [
        { id: 'supply', tool: 'powers', setup: {} },
        { id: 'dup-a', display_name: 'Supply', tool: 'powers', setup: {} },
        { id: 'dup-b', display_name: 'Supply', tool: 'powers', setup: {} },
        { id: 'meter', tool: 'meters', setup: {
          measurement: 'voltage-dc', range_mode: 'auto', manual_range: null, nplc: 1,
          auto_zero: 'on', dcv_input_impedance: null, current_terminal: null,
        } },
        { id: 'serial', tool: 'serial', setup: {
          transport: 'serial', baud: 115200, data_bits: 8, parity: 'none',
          stop_bits: 1, flow_control: 'none', timeout_ms: 0,
        } },
        { id: 'unknown', tool: 'wavegen', setup: {
          custom: { nested: [0, false, '', null, {}, []], flag: false, count: 0 },
        } as never },
      ],
      output_views: { charts: [chartPanelToSavedChart(panel)] },
      workflow: {
        interaction: { enabled: false, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps: [
          { type: 'tool-action', id: 'set-voltage', target: 'supply', action: 'set-output', arguments: { channel: 1, voltage: 2.5, current: 0.1 } },
          { type: 'tool-action', id: 'enable-output', target: 'supply', action: 'output-on', arguments: { channel: 1 } },
          { type: 'tool-action', id: 'measure-dc', target: 'meter', action: 'measure', arguments: {} },
          { type: 'tool-action', id: 'disable-output', target: 'supply', action: 'output-off', arguments: { channel: 1 } },
          { type: 'output', id: 'publish-voltage', name: 'Voltage (V)', page: 'DC Voltage',
            value: { source: 'step-output', step_id: 'measure-dc', pointer: '/value' } },
          { type: 'tool-action', id: 'send-command', target: 'serial', action: 'send-file', arguments: { path: 'resources/command.bin' } },
          { type: 'output', id: 'publish-count', name: 'Sent bytes', page: 'Serial TX',
            value: { source: 'step-output', step_id: 'send-command', pointer: '/bytes_written' } },
        ],
      },
    },
    identities: [
      { id: 'tool-supply', kind: 'tool', target: 'supply' },
      { id: 'tool-dup-a', kind: 'tool', target: 'dup-a' },
      { id: 'tool-meter', kind: 'tool', target: 'meter' },
      { id: 'tool-serial', kind: 'tool', target: 'serial' },
      { id: 'tool-unknown', kind: 'tool', target: 'unknown' },
      { id: 'step-set', kind: 'step', target: 'set-voltage' },
      { id: 'step-enable', kind: 'step', target: 'enable-output' },
      { id: 'step-measure', kind: 'step', target: 'measure-dc' },
      { id: 'step-disable', kind: 'step', target: 'disable-output' },
      { id: 'step-publish', kind: 'step', target: 'publish-voltage' },
      { id: 'step-send', kind: 'step', target: 'send-command' },
      { id: 'step-count', kind: 'step', target: 'publish-count' },
    ],
  }
  const locate = vi.fn()
  const view = { draft, version: s.version, references, locate }
  const mounted = render(<Viewer view={view} />)
  const textOf = (item: { id: string }) =>
    mounted.container.querySelector(`[data-component="${item.id}"]`)?.textContent ?? ''
  // Powers has no initial setup, so there is no empty setup section; the
  // instance name appears only because other Powers tools exist.
  expect(textOf(supply)).toContain('Powers (supply)')
  expect(textOf(supply)).not.toContain('Setup')
  expect(textOf(duplicate)).toContain('Supply · Powers (dup-a)')
  expect(textOf(meter)).toContain('DC Voltage')
  expect(textOf(meter)).toContain('Auto Range')
  expect(textOf(meter)).toContain('NPLC: 1')
  expect(textOf(meter)).toContain('Auto Zero: On')
  expect(textOf(meter)).toContain('Trigger Mode: Software Trigger')
  expect(textOf(meter)).not.toContain('Current Terminal')
  expect(textOf(meter)).not.toContain('Manual Range')
  expect(textOf(serial)).toContain('Baud Rate: 115200 baud')
  expect(textOf(serial)).toContain('UART I/O Timeout (ms): 0')
  expect(textOf(overview)).toContain('1 · Power Set Output — Powers (supply) · CH1 · Voltage: 2.5 V · Current Limit: 0.1 A')
  expect(textOf(overview)).toContain('2 · Power Output ON — Powers (supply) · CH1')
  expect(textOf(overview)).toContain('3 · Meter Measure')
  expect(textOf(overview)).toContain('4 · Power Output OFF — Powers (supply) · CH1')
  expect(textOf(overview)).toContain('5 · Output — Voltage (V): Value from step 3')
  expect(textOf(overview)).toContain('6 · Serial Send File — File: command.bin (4 bytes)')
  expect(textOf(overview)).toContain('7 · Output — Sent bytes: Bytes Written from step 6')
  // A selected root keeps its real position instead of renumbering from 1.
  expect(textOf(scoped)).toContain('3 · Meter Measure')
  expect(textOf(scoped)).not.toContain('1 · Meter Measure')
  expect(textOf(publish)).toContain('Source: Value from step 3')
  expect(textOf(chart)).toContain('DC Voltage')
  expect(textOf(chart)).toContain('Page: DC Voltage')
  expect(textOf(chart)).toContain('Output field: Voltage (V) (Value from step 3)')
  expect(textOf(chart)).toContain('Chart type: Line')
  expect(textOf(chart)).toContain('Show legend: Off')
  expect(textOf(chart)).toContain('Voltage (V): #ff0000')
  expect(textOf(chart)).toContain('Minimum: 0')
  expect(textOf(chart)).toContain('Simulated reading may differ from 2.5 V. Confirm output off.')
  expect(textOf(code)).toContain('41 42 0D 0A')
  // Unknown nested settings keep zero, off and empty-string values item
  // by item, without dumping the structure or its empty containers.
  expect(textOf(unknown)).toContain('custom')
  expect(textOf(unknown)).toContain('flag: Off')
  expect(textOf(unknown)).toContain('count: 0')
  expect(textOf(unknown)).toContain('(empty string)')
  expect(textOf(unknown)).not.toContain('null')
  expect(mounted.container.textContent).not.toMatch(/"measurement":|"voltage":|set-voltage|measure-dc|send-command/)
  // The step name itself is the focusable locate control, and it is
  // searchable while the locate hint is not.
  fireEvent.click(screen.getByRole('button', { name: /Go to Workflow Step: 1 · Power Set Output/ }))
  expect(locate).toHaveBeenCalledWith({ kind: 'step', id: 'step-set' })
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'Meter Measure' } })
  click('Search')
  expect(screen.getByText('1 / 2')).toBeTruthy()
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'Go to Workflow Step' } })
  click('Search')
  expect(screen.getByText('0', { exact: true })).toBeTruthy()
  mounted.unmount()
  const zh = render(<I18nProvider initialLanguage="zh-TW"><Viewer view={view} /></I18nProvider>)
  const zhText = zh.container.textContent ?? ''
  expect(zhText).toContain('直流電壓')
  expect(zhText).toContain('自動量程')
  expect(zhText).toContain('NPLC: 1')
  expect(zhText).toContain('自動歸零: 開啟（ON）')
  expect(zhText).toContain('軟體觸發')
  expect(zhText).toContain('Powers (supply) · CH1 · 電壓: 2.5 V · 電流上限: 0.1 A')
  expect(zhText).toContain('取第 3 步的數值')
  expect(zhText).toContain('115200 baud')
  expect(zhText).toContain('command.bin (4 個位元組)')
  expect(zhText).toContain('Sent bytes: 取第 6 步的已寫入位元組數')
})

test('reader Reference separates arguments from bindings, identifies same-type tools and shows loop increments', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const block = (kind: Parameters<typeof make>[0], props: object) => {
    const item = make(kind)
    Object.assign(item.content.props, props)
    return item
  }
  const argsOnly = block('step-reference', { identity: 'step-set-a', fields: ['arguments'], note: '' })
  const bindingsOnly = block('step-reference', { identity: 'step-set-a', fields: ['bindings'], note: '' })
  const both = block('step-reference', { identity: 'step-set-a', fields: ['bindings', 'arguments', 'bindings'], note: '' })
  const processBoth = block('step-reference', { identity: 'step-process', fields: ['arguments', 'bindings'], note: '' })
  const orderedTool = block('tool-reference', { identity: 'tool-meter-ext', fields: ['setup', 'tool', 'name', 'setup'], note: '' })
  const tcp = block('tool-reference', { identity: 'tool-tcp', fields: ['setup'], note: '' })
  const overview = block('workflow-overview', { roots: [], note: '' })
  const chart = block('chart-reference', { chart_id: 'empty-axis', fields: ['settings'], note: '' })
  draft.document.components = [argsOnly, bindingsOnly, both, processBoth, orderedTool, tcp, overview, chart]
  const panel = { ...addChartPanel([], 'Main', ['Voltage'])[0], persistentId: 'empty-axis', title: 'Empty axis' }
  panel.xAxis = { ...panel.xAxis, title: '' }
  const references: import('../src/example/model').ReferenceView = {
    template: {
      name: 'Example',
      tool_instances: [
        { id: 'supply-a', display_name: 'Supply A', tool: 'powers', setup: {} },
        { id: 'supply-b', display_name: 'Supply B', tool: 'powers', setup: {} },
        { id: 'meter-ext', tool: 'meters', setup: {
          measurement: 'voltage-dc', range_mode: 'auto', manual_range: null, nplc: 1,
          auto_zero: 'on', dcv_input_impedance: null, current_terminal: null, trigger_mode: 'external',
        } },
        { id: 'tcp', tool: 'serial', setup: { transport: 'tcp', baud: 115200 } as never },
      ],
      output_views: { charts: [chartPanelToSavedChart(panel)] },
      workflow: {
        interaction: { enabled: false, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps: [
          { type: 'tool-action', id: 'set-a', target: 'supply-a', action: 'set-output',
            arguments: { channel: 1, voltage: 2.5, current: 0.1 },
            bindings: { voltage: { source: 'variable', variable: 'target-voltage' } } },
          { type: 'tool-action', id: 'set-b', target: 'supply-b', action: 'set-output',
            arguments: { channel: 1, voltage: 2.5, current: 0.1 } },
          { type: 'string-process', id: 'process', operation: 'trim',
            arguments: { input: { source: 'variable', variable: 'raw-text' } } } as never,
          { type: 'for', id: 'loop-default', variable: 'i', range: { start: '0', stop: '3', step: '1.0' }, steps: [] },
          { type: 'for', id: 'loop-two', variable: 'i', range: { start: '0', stop: '6', step: '2' }, steps: [] },
          { type: 'for', id: 'loop-decimal', variable: 'x', range: { start: '0', stop: '1', step: '0.25' }, steps: [] },
          { type: 'for', id: 'loop-negative', variable: 'x', range: { start: '3', stop: '0', step: '-0.5' }, steps: [] },
          { type: 'for', id: 'loop-exact', variable: 'i', range: { start: '0', stop: '2', step: '1.0000000000000001' }, steps: [] },
          { type: 'for', id: 'loop-plus', variable: 'i', range: { start: '0', stop: '2', step: '+1.00' }, steps: [] },
        ],
      },
    },
    identities: [
      { id: 'step-set-a', kind: 'step', target: 'set-a' },
      { id: 'step-process', kind: 'step', target: 'process' },
      { id: 'tool-meter-ext', kind: 'tool', target: 'meter-ext' },
      { id: 'tool-tcp', kind: 'tool', target: 'tcp' },
    ],
  }
  const view = { draft, version: s.version, references }
  const mounted = render(<Viewer view={view} />)
  const textOf = (item: { id: string }) =>
    mounted.container.querySelector(`[data-component="${item.id}"]`)?.textContent ?? ''
  // Arguments alone never leak the unselected data source, and the
  // stored value is not replaced by the binding.
  expect(textOf(argsOnly)).toContain('Voltage: 2.5 V')
  expect(textOf(argsOnly)).not.toContain('target-voltage')
  expect(textOf(bindingsOnly)).toContain('target-voltage')
  expect(textOf(bindingsOnly)).not.toContain('2.5 V')
  // Both selected: each appears once, in the author's field order.
  expect(textOf(both).match(/target-voltage/g)).toHaveLength(1)
  expect(textOf(both).indexOf('Data Sources')).toBeLessThan(textOf(both).indexOf('Arguments'))
  // Process operands are their own data sources; selecting both fields
  // does not repeat them.
  expect(textOf(processBoth).match(/raw-text/g)).toHaveLength(1)
  // Author field order is preserved and deduplicated (setup, tool, name).
  const orderedLabels = Array.from(
    mounted.container.querySelectorAll(`[data-component="${orderedTool.id}"] dt`),
    node => node.textContent)
  expect(orderedLabels).toEqual(['Setup', 'Tool', 'Name'])
  // An explicit external trigger is never overwritten by the default.
  expect(textOf(orderedTool)).toContain('Trigger Mode: External')
  expect(textOf(orderedTool)).not.toContain('Software Trigger')
  // Serial TCP timeout defaults omitted from the wire are restored.
  expect(textOf(tcp)).toContain('3000')
  expect(textOf(tcp)).toContain('1000')
  // Same parameters on two supplies stay distinguishable by custom name.
  expect(textOf(overview)).toContain('Supply A · Powers')
  expect(textOf(overview)).toContain('Supply B · Powers')
  // Loop increments: default 1 implicit, others exact including decimals.
  expect(textOf(overview)).not.toMatch(/Step 1(?![\d.])/)
  expect(textOf(overview)).toContain('Step 2')
  expect(textOf(overview)).toContain('Step 0.25')
  expect(textOf(overview)).toContain('Step -0.5')
  // Exact decimal equality: 1.0000000000000001 is not the default 1,
  // while +1.00 is.
  expect(textOf(overview)).toContain('Step 1.0000000000000001')
  expect(textOf(overview)).not.toContain('Step +1.00')
  // A custom empty X-axis title is a real setting, shown as empty.
  expect(textOf(chart)).toContain('(empty string)')
  mounted.unmount()
  const zh = render(<I18nProvider initialLanguage="zh-TW"><Viewer view={view} /></I18nProvider>)
  const zhText = zh.container.textContent ?? ''
  expect(zhText).toContain('步進 2')
  expect(zhText).toContain('步進 0.25')
  expect(zhText).toContain('步進 -0.5')
  expect(zhText).toContain('步進 1.0000000000000001')
  expect(zhText).not.toContain('步進 +1.00')
  expect(zhText).not.toMatch(/步進 1(?![\d.])/)
})

test('reader Workflow Overview lists every parameter, all message fields and identifies backgrounds', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const overview = make('workflow-overview')
  draft.document.components = [overview]
  const references: import('../src/example/model').ReferenceView = {
    template: {
      name: 'Example',
      tool_instances: [{ id: 'serial-1', tool: 'serial', setup: {
        transport: 'serial', baud: 115200, data_bits: 8, parity: 'none',
        stop_bits: 1, flow_control: 'none', timeout_ms: 1000,
      } }],
      backgrounds: [
        { id: 'bg-a', tool_instance_id: 'serial-1', live_monitor: false, limit_count: null },
        { id: 'bg-b', tool_instance_id: 'serial-1', live_monitor: false, limit_count: null },
      ],
      workflow: {
        interaction: { enabled: true, max_active_command_status: 4096, buffer: { enabled: true, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps: [
          { type: 'tool-action', id: 'send', target: 'serial-1', action: 'query', arguments: {
            tx_format: 'text', tx_value: 'AT', delimiter_format: 'text', delimiter_value: 'END',
            receive_mode: 'delimiter', max_bytes: 64, fail_on_read_timeout: true, enable_rx_text: true,
          } },
          { type: 'bg-interaction', id: 'bg-send', background_id: 'bg-a', timeout_ms: 1234,
            operation: { kind: 'command', command: 'serial-send', wait_for_completion: false,
              arguments: { tx_format: 'text', tx_value: 'BG', delimiter_format: 'hex', delimiter_value: '0D0A' } } },
          { type: 'background', id: 'worker', background_id: 'bg-b', action: 'worker-on', capture: true },
          { type: 'show-message', id: 'message', target: 'message-1', fields: [
            { kind: 'text', text: '', newline: false },
            { kind: 'text', text: 'Second field', newline: true },
            { kind: 'output', step_id: 'send', pointer: '/tx_bytes', newline: false },
          ] },
          { type: 'assert', id: 'check', left: { source: 'literal', value: 1 }, operator: 'equal',
            right: { source: 'literal', value: 2 }, message: 'Values must match' },
          { type: 'output', id: 'voltage', name: 'Voltage', page: 'Results',
            value: { source: 'literal', value: null },
            time_format: { kind: 'timestamp', include_date: true, include_utc_offset: false } },
          { type: 'output', id: 'elapsed', name: 'Elapsed', page: 'Results',
            value: { source: 'elapsed-time' }, time_format: { kind: 'elapsed-time', format: 'seconds' } },
        ],
      },
    },
    identities: [],
  }
  const view = { draft, version: s.version, references }
  const mounted = render(<Viewer view={view} />)
  const text = mounted.container.textContent ?? ''
  // No parameter tail is truncated, including wait-for-completion and
  // the step timeout at the end of a background command.
  expect(text).not.toContain('…')
  expect(text).toContain('Enable RX Text (UTF-8): On')
  expect(text).toContain('Wait for Completion: Off')
  expect(text).toContain('Step timeout (ms): 1234')
  // Several backgrounds: each background step names its background.
  expect(text).toContain('Background bg-a · Serial')
  expect(text).toContain('Background bg-b · Serial')
  expect(text).toContain('Simultaneous Capture: On')
  // Every message field is listed, keeping the leading empty string.
  expect(text).toContain('Message 1 · (empty string) · Newline after this field: Off · Second field · Newline after this field: On · TX Length (Bytes) from step 1 · Newline after this field: Off')
  expect(text).toContain('Failure message: Values must match')
  expect(text).toContain('Voltage: (no value)')
  expect(text).toContain('Page name: Results')
  expect(text).toContain('Include Date: On')
  expect(text).toContain('Include UTC Offset: Off')
  expect(text).toContain('Time Format: Seconds')
  // A single resolved background needs no prefix; an unresolved one is
  // still named as unavailable instead of looking like the other.
  mounted.rerender(<Viewer view={{ ...view, references: { ...references, template: {
    ...references.template, backgrounds: [references.template.backgrounds![0]],
  } } }} />)
  const single = mounted.container.textContent ?? ''
  expect(single).not.toContain('Background bg-a')
  expect(single).toContain('Reference unavailable: bg-b')
})

test('reader Reference filters setup and chart settings by effective mode and labels generic parameters', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const block = (kind: Parameters<typeof make>[0], props: object) => {
    const item = make(kind)
    Object.assign(item.content.props, props)
    return item
  }
  const meterPlain = block('tool-reference', { identity: 'tool-meter-plain', fields: ['setup'], note: '' })
  const meterCustom = block('tool-reference', { identity: 'tool-meter-custom', fields: ['setup'], note: '' })
  const scopeNormal = block('tool-reference', { identity: 'tool-scope-normal', fields: ['setup'], note: '' })
  const scopeAverage = block('tool-reference', { identity: 'tool-scope-average', fields: ['setup'], note: '' })
  const wavegenSetup = block('tool-reference', { identity: 'tool-wavegen', fields: ['setup'], note: '' })
  const capture = block('step-reference', { identity: 'step-capture', fields: ['arguments', 'bindings'], note: '' })
  const wavegenAction = block('step-reference', { identity: 'step-wavegen', fields: ['arguments'], note: '' })
  const assertBoth = block('step-reference', { identity: 'step-assert', fields: ['arguments', 'bindings'], note: '' })
  const messageBoth = block('step-reference', { identity: 'step-message', fields: ['arguments', 'bindings'], note: '' })
  const bufferRead = block('step-reference', { identity: 'step-buffer', fields: ['arguments'], note: '' })
  const arrayData = block('step-reference', { identity: 'step-array', fields: ['arguments'], note: '' })
  const combo = block('chart-reference', { chart_id: 'combo-chart', fields: ['title', 'settings'], note: '' })
  const histogram = block('chart-reference', { chart_id: 'histogram-chart', fields: ['title', 'settings'], note: '' })
  const untitled = block('chart-reference', { chart_id: 'untitled-chart', fields: ['title', 'settings'], note: '' })
  draft.document.components = [meterPlain, meterCustom, scopeNormal, scopeAverage, wavegenSetup,
    capture, wavegenAction, assertBoth, messageBoth, bufferRead, arrayData, combo, histogram, untitled]
  const comboPanel = {
    ...addChartPanel([], 'Main', ['Voltage'])[0], persistentId: 'combo-chart', title: 'Combo',
    type: 'combo' as const, scatterXOutput: 'Voltage',
    scatter: { display: 'lines' as const, markerSize: 6, lineWidth: 3 },
    line: { series: { Voltage: { markers: true } } },
    showLegend: false, showAllRawData: true, zoom: { enabled: true, showSlider: false },
  }
  const histogramPanel = {
    ...addChartPanel([], 'Main', ['Voltage'])[0], persistentId: 'histogram-chart', title: 'Histogram',
    type: 'histogram' as const, scatterXOutput: 'Voltage',
    scatter: { display: 'lines' as const, markerSize: 6, lineWidth: 3 },
    line: { series: { Voltage: { markers: true } } },
    showLegend: false, showAllRawData: true, zoom: { enabled: true, showSlider: true },
    histogram: { mode: 'count' as const, value: 10, showNormalCurve: true, mean: null, stdDev: null },
  }
  const untitledPanel = {
    ...addChartPanel([], 'Main', ['Voltage'])[0], persistentId: 'untitled-chart', title: '',
    source: { kind: 'background' as const, background_id: 'gone-bg', field: 'value', x_axis: 'elapsed' as const },
    outputs: [],
  }
  const references: import('../src/example/model').ReferenceView = {
    template: {
      name: 'Example',
      tool_instances: [
        { id: 'meter-plain', tool: 'meters', setup: {
          measurement: 'current-dc', range_mode: 'auto', manual_range: null, nplc: 1, auto_zero: 'on',
          dcv_input_impedance: 'auto', current_terminal: 10, trigger_mode: 'software',
          hw_trigger_slope: 'pos', hw_trigger_delay_s: 0.5, sample_count: 5,
          buffer_drain_size: 2, allow_buffer_overflow_risk: true,
        } },
        { id: 'meter-custom', tool: 'meters', setup: {
          measurement: 'voltage-dc', range_mode: 'auto', manual_range: null, nplc: 1, auto_zero: 'on',
          dcv_input_impedance: 'ten-megohm', current_terminal: 3, trigger_mode: 'external-custom',
          hw_trigger_slope: 'neg', hw_trigger_delay_s: 0.25,
          buffer_drain_size: 4, allow_buffer_overflow_risk: true,
        } },
        { id: 'scope-normal', tool: 'scopes', setup: { acquisition: { acquisition_type: 'normal', average_count: 16 } } },
        { id: 'scope-average', tool: 'scopes', setup: { acquisition: { acquisition_type: 'average', average_count: 16 } } },
        { id: 'wavegen-1', tool: 'wavegen', setup: { custom_flag: true, nested: { enabled: false } } as never },
      ],
      backgrounds: [{ id: 'bg-a', tool_instance_id: 'scope-normal', live_monitor: false, limit_count: null }],
      output_views: { charts: [comboPanel, histogramPanel, untitledPanel].map(chartPanelToSavedChart) },
      workflow: {
        interaction: { enabled: true, max_active_command_status: 4096, buffer: { enabled: true, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps: [
          { type: 'tool-action', id: 'capture', target: 'scope-normal', action: 'capture',
            arguments: { channel: [1, 2], points: 1000 },
            bindings: { channel: { source: 'literal', value: [1, 2] } } },
          { type: 'tool-action', id: 'wavegen-set', target: 'wavegen-1', action: 'set-output',
            arguments: { channel: 1, voltage: 3.3, frequency: 1000, amplitude: 2 } },
          { type: 'assert', id: 'check', left: { source: 'variable', variable: 'measured' },
            operator: 'greater-than', right: { source: 'literal', value: 1 }, message: 'Too low' },
          { type: 'show-message', id: 'message', target: 'message-1', fields: [
            { kind: 'text', text: 'Reading', newline: true },
            { kind: 'output', step_id: 'capture', pointer: '/points', newline: false },
          ] },
          { type: 'bg-interaction', id: 'read', background_id: 'bg-a', timeout_ms: null,
            operation: { kind: 'get-buffer-data', read_mode: 'peek', selection: { kind: 'all' } } },
          { type: 'array-process', id: 'array-length', operation: 'length',
            arguments: { input: { source: 'variable', variable: 'samples' } } },
          { type: 'array-process', id: 'array-item', operation: 'get-item',
            arguments: { input: { source: 'step-output', step_id: 'array-length', pointer: '/data' },
              index: { source: 'literal', value: 0 } } },
          { type: 'output', id: 'voltage', name: 'Voltage', page: 'Main', value: { source: 'literal', value: 1 } },
        ],
      },
    },
    identities: [
      { id: 'tool-meter-plain', kind: 'tool', target: 'meter-plain' },
      { id: 'tool-meter-custom', kind: 'tool', target: 'meter-custom' },
      { id: 'tool-scope-normal', kind: 'tool', target: 'scope-normal' },
      { id: 'tool-scope-average', kind: 'tool', target: 'scope-average' },
      { id: 'tool-wavegen', kind: 'tool', target: 'wavegen-1' },
      { id: 'step-capture', kind: 'step', target: 'capture' },
      { id: 'step-wavegen', kind: 'step', target: 'wavegen-set' },
      { id: 'step-assert', kind: 'step', target: 'check' },
      { id: 'step-message', kind: 'step', target: 'message' },
      { id: 'step-buffer', kind: 'step', target: 'read' },
      { id: 'step-array', kind: 'step', target: 'array-item' },
    ],
  }
  const view = { draft, version: s.version, references }
  const mounted = render(<Viewer view={view} />)
  const textOf = (item: { id: string }) =>
    mounted.container.querySelector(`[data-component="${item.id}"]`)?.textContent ?? ''
  // Mode-specific setup fields appear only where they take effect.
  expect(textOf(meterPlain)).toContain('Current Terminal')
  for (const hidden of ['Hardware Trigger Slope', 'Sample Count', 'Buffer Drain Size',
    'Allow Buffer Overflow Risk', 'Input Impedance'])
    expect(textOf(meterPlain)).not.toContain(hidden)
  expect(textOf(meterCustom)).toContain('Hardware Trigger Slope: Negative')
  // The omitted custom-trigger sample count is restored as 1.
  expect(textOf(meterCustom)).toContain('Sample Count: 1')
  expect(textOf(meterCustom)).toContain('Buffer Drain Size')
  expect(textOf(meterCustom)).toContain('Input Impedance: 10 MΩ')
  expect(textOf(meterCustom)).not.toContain('Current Terminal')
  expect(textOf(scopeNormal)).not.toContain('Average Count')
  expect(textOf(scopeAverage)).toContain('Average Count: 16')
  // Unknown setup booleans are switches, not True/False values.
  expect(textOf(wavegenSetup)).toContain('custom_flag: On')
  expect(textOf(wavegenSetup)).toContain('enabled: Off')
  expect(textOf(wavegenSetup)).not.toMatch(/True|False/)
  // Capture channels, including a literal channel binding.
  expect(textOf(capture)).toContain('CH1, CH2')
  expect(textOf(capture)).toContain('Channel: Fixed value CH1, CH2')
  expect(textOf(capture)).toContain('Points: 1000')
  // Generic Wavegen parameters keep labels and units without a handler.
  expect(textOf(wavegenAction)).toContain('CH1')
  expect(textOf(wavegenAction)).toContain('Voltage: 3.3 V')
  expect(textOf(wavegenAction)).toContain('Frequency: 1000 Hz')
  expect(textOf(wavegenAction)).toContain('Amplitude: 2')
  expect(textOf(wavegenAction)).not.toContain('frequency:')
  // Derived Bindings are omitted as a section when Arguments is selected.
  for (const item of [assertBoth, messageBoth]) {
    expect(textOf(item)).toContain('Arguments')
    expect(textOf(item)).not.toContain('Bindings')
  }
  expect(textOf(assertBoth).match(/measured/g)).toHaveLength(1)
  expect(textOf(messageBoth).match(/Points from step 1/g)).toHaveLength(1)
  expect(textOf(bufferRead)).toContain('Read Mode: Peek (keep data)')
  expect(textOf(arrayData)).toContain('Input Array: Data from step 6')
  // Effective settings follow the editor/renderer applicability:
  // scatter and line groups are scatter/line-only, raw data is
  // line-only, zoom supports combo, legend supports combo.
  for (const hidden of ['X source', 'Display:', 'Lines + markers', 'Show All Raw Data'])
    expect(textOf(combo)).not.toContain(hidden)
  expect(textOf(combo)).toContain('Show legend: Off')
  expect(textOf(combo)).toContain('Enable zoom: On')
  expect(textOf(histogram)).toContain('Bins: Count 10')
  expect(textOf(histogram)).toContain('Show normal curve: On')
  for (const hidden of ['X source', 'Display:', 'Lines + markers', 'Show legend',
    'Show All Raw Data', 'Enable zoom'])
    expect(textOf(histogram)).not.toContain(hidden)
  // An untitled chart with a missing background source is not titled by
  // the unavailable reference.
  expect(textOf(untitled)).toContain('Untitled chart')
  expect(textOf(untitled)).not.toContain('Reference unavailable')
  mounted.unmount()
  const zh = render(<I18nProvider initialLanguage="zh-TW"><Viewer view={view} /></I18nProvider>)
  const zhText = zh.container.textContent ?? ''
  expect(zhText).toContain('電壓: 3.3 V')
  expect(zhText).toContain('頻率: 1000 Hz')
  expect(zhText).toContain('振幅: 2')
  expect(zhText).toContain('樣本數: 1')
  expect(zhText).toContain('Peek（保留資料）')
  expect(zhText).toContain('未命名圖表')
  expect(zhText).toContain('取第 6 步的資料')
})

test('reader Reference scopes fields, deduplicates derived sources and filters ineffective parameters', () => {
  const s = snapshot()
  const draft = unpack(s.draft!)
  const block = (kind: Parameters<typeof make>[0], props: object) => {
    const item = make(kind)
    Object.assign(item.content.props, props)
    return item
  }
  const ref = (identity: string, fields: string[]) =>
    block('step-reference', { identity, fields, note: '' })
  const bufferBoth = ref('step-buffer', ['arguments', 'bindings'])
  const bufferArgs = ref('step-buffer', ['arguments'])
  const bufferBindings = ref('step-buffer', ['bindings'])
  const outputArgs = ref('step-output', ['arguments'])
  const outputBoth = ref('step-output', ['name', 'arguments', 'bindings'])
  const messageArgs = ref('step-message', ['arguments'])
  const messageBoth = ref('step-message', ['target', 'arguments', 'bindings'])
  const display = ref('step-display', ['arguments'])
  const receive = ref('step-receive', ['arguments'])
  const load = ref('step-load', ['arguments'])
  const serialTool = block('tool-reference', { identity: 'tool-serial', fields: ['setup'], note: '' })
  const overview = block('workflow-overview', { roots: [], note: '' })
  const combo = block('chart-reference', { chart_id: 'combo-defaults', fields: ['settings'], note: '' })
  const column = block('chart-reference', { chart_id: 'column-marker', fields: ['settings'], note: '' })
  draft.document.components = [bufferBoth, bufferArgs, bufferBindings, outputArgs, outputBoth,
    messageArgs, messageBoth, display, receive, load, serialTool, overview, combo, column]
  const panel = (id: string, type: 'combo' | 'column') => ({
    ...addChartPanel([], 'Main', ['Voltage', 'Current'])[0], persistentId: id, title: id, type,
    outputs: ['Voltage', 'Current'],
    markerStyles: { Voltage: { shape: 'square' as const, size: 7, fillColor: '#111111', borderColor: null } },
  })
  const references: import('../src/example/model').ReferenceView = {
    template: {
      name: 'Example',
      tool_instances: [
        { id: 'scope', tool: 'scopes', setup: {} },
        { id: 'serial', tool: 'serial', setup: { transport: 'serial', baud: 9600 } as never },
        { id: 'load', tool: 'electronicload', setup: {} },
      ],
      backgrounds: [{ id: 'bg-a', tool_instance_id: 'serial', live_monitor: false, limit_count: null }],
      output_views: { charts: [panel('combo-defaults', 'combo'), panel('column-marker', 'column')]
        .map(chartPanelToSavedChart) },
      workflow: {
        interaction: { enabled: true, max_active_command_status: 4096, buffer: { enabled: true, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps: [
          { type: 'bg-interaction', id: 'buffer', background_id: 'bg-a', timeout_ms: null,
            operation: { kind: 'get-buffer-data', read_mode: 'pop',
              selection: { kind: 'count', count: { source: 'variable', variable: 'sample-count' } } } },
          { type: 'output', id: 'output', name: 'Voltage', page: 'Main',
            value: { source: 'variable', variable: 'reading' } },
          { type: 'show-message', id: 'message', target: 'message-2', fields: [
            { kind: 'text', text: 'Hello', newline: true },
            { kind: 'output', step_id: 'output', pointer: '', newline: false },
          ] },
          { type: 'show-message', id: 'message-flat', target: 'message-2', fields: [
            { kind: 'text', text: 'Hello', newline: false },
            { kind: 'output', step_id: 'output', pointer: '', newline: false },
          ] },
          { type: 'tool-action', id: 'display', target: 'scope', action: 'channel-display',
            arguments: { channel: 2, off: true } },
          { type: 'tool-action', id: 'receive', target: 'serial', action: 'receive',
            arguments: { delimiter_value: 'END', expected_bytes: 8 } },
          { type: 'tool-action', id: 'load', target: 'load', action: 'set-load',
            arguments: { mode: 'CW', range: 'low', power: 30, current: 1 } },
        ],
      },
    },
    identities: [
      { id: 'step-buffer', kind: 'step', target: 'buffer' },
      { id: 'step-output', kind: 'step', target: 'output' },
      { id: 'step-message', kind: 'step', target: 'message' },
      { id: 'step-display', kind: 'step', target: 'display' },
      { id: 'step-receive', kind: 'step', target: 'receive' },
      { id: 'step-load', kind: 'step', target: 'load' },
      { id: 'tool-serial', kind: 'tool', target: 'serial' },
    ],
  }
  const view = { draft, version: s.version, references }
  const mounted = render(<Viewer view={view} />)
  const textOf = (item: { id: string }) =>
    mounted.container.querySelector(`[data-component="${item.id}"]`)?.textContent ?? ''
  // Derived Count appears once when both fields are selected, and in
  // each single-field selection on its own.
  expect(textOf(bufferBoth).match(/sample-count/g)).toHaveLength(1)
  expect(textOf(bufferArgs)).toContain('Count: Variable sample-count')
  expect(textOf(bufferBindings)).toContain('Count: Variable sample-count')
  // Arguments alone carries neither the output name nor the message
  // target; adding Name/Target shows each exactly once.
  expect(textOf(outputArgs)).not.toContain('Output name')
  expect(textOf(outputArgs)).toContain('Page name: Main')
  expect(textOf(outputBoth).match(/Voltage/g)).toHaveLength(1)
  expect(textOf(outputBoth).match(/reading/g)).toHaveLength(1)
  expect(textOf(messageArgs)).not.toContain('Message 2')
  expect(textOf(messageBoth).match(/Message 2/g)).toHaveLength(1)
  expect(textOf(messageBoth).match(/Hello/g)).toHaveLength(1)
  // Channel display off:true, Serial mode filtering with restored
  // defaults, and load mode filtering with a readable mode name.
  expect(textOf(display)).toContain('Display: Off')
  expect(textOf(display)).not.toContain('off:')
  expect(textOf(receive)).toContain('Receive Mode: Single Read')
  expect(textOf(receive)).toContain('Max RX Bytes (1–1048576): 1024')
  expect(textOf(receive)).not.toContain('END')
  expect(textOf(receive)).not.toContain('Expected RX Bytes')
  expect(textOf(load)).toContain('Mode: Constant Power (CW)')
  expect(textOf(load)).not.toContain('Range:')
  expect(textOf(load)).not.toContain('Current:')
  // Omitted UART wire defaults are restored in setup.
  expect(textOf(serialTool)).toContain('Data Bits: 8')
  expect(textOf(serialTool)).toContain('Parity: None')
  expect(textOf(serialTool)).toContain('UART I/O Timeout (ms): 1000')
  // Overview distinguishes messages that differ only by newline flags.
  expect(textOf(overview)).toContain('Hello · Newline after this field: On')
  expect(textOf(overview)).toContain('Hello · Newline after this field: Off')
  // Combo default series assignment is shown; markers do not render
  // on a column chart, so their style is not teaching content.
  expect(textOf(combo)).toContain('Voltage: Column · Left Y')
  expect(textOf(combo)).toContain('Current: Line · Right Y')
  expect(textOf(column)).not.toContain('Marker shape')
  mounted.unmount()
  const zh = render(<I18nProvider initialLanguage="zh-TW"><Viewer view={view} /></I18nProvider>)
  const zhText = zh.container.textContent ?? ''
  expect(zhText.match(/sample-count/g)?.length).toBeGreaterThanOrEqual(3)
  expect(zhText).toContain('定功率（CW）')
  expect(zhText).toContain('在此欄位後換行: 開啟（ON）')
  expect(zhText).toContain('資料位元: 8')
})

// Direct readable-text fixtures for the field-scope, visible-control,
// name, number and label matrices. The Viewer tests above cover the
// rendered integration; these probe every matrix cell without mounting
// a document per cell.
type FixtureStep = Record<string, unknown> & { id: string; type: string }
const fixtureTools = [
  { id: 'meter-1', tool: 'meters', setup: {} },
  { id: 'power-1', tool: 'powers', setup: {} },
  { id: 'scope-1', tool: 'scopes', setup: {} },
  { id: 'serial-1', tool: 'serial', setup: { transport: 'serial', baud: 9600 } },
  { id: 'load-1', tool: 'electronicload', setup: {} },
  { id: 'wavegen-1', tool: 'wavegen', setup: {} },
] as never[]
const fixtureView = (steps: FixtureStep[], tools: never[] = fixtureTools,
  backgrounds: never[] = [{ id: 'bg-a', tool_instance_id: 'serial-1', live_monitor: false, limit_count: null }] as never[]) =>
  ({
    template: {
      name: 'Fixture', tool_instances: tools, backgrounds,
      workflow: {
        interaction: { enabled: true, max_active_command_status: 4096, buffer: { enabled: true, mode: 'fifo', overflow_policy: 'fail-run' } },
        steps,
      },
    },
    identities: steps.map(step => ({ id: 'id-' + step.id, kind: 'step', target: step.id })),
  }) as unknown as import('../src/example/model').ReferenceView
const fixtureContext = (view: import('../src/example/model').ReferenceView, locale: 'en' | 'zh-TW' = 'en') => ({
  t: (key: string, params?: Record<string, string | number>) => translate(locale, key, params),
  labelStep: (step: never) => stepLabel(step, view.template.tool_instances, (key, params) => translate(locale, key, params)),
})
const readFixtureStep = (view: import('../src/example/model').ReferenceView, stepId: string,
  fields: string[], locale: 'en' | 'zh-TW' = 'en') => {
  const item = make('step-reference')
  Object.assign(item.content.props, { identity: 'id-' + stepId, fields, note: '' })
  const details = readableReference(item.content as Parameters<typeof readableReference>[0],
    view, fixtureContext(view, locale) as never)
  if ('unavailable' in details) throw Error('Fixture step unavailable: ' + stepId)
  const byKey = new Map(details.fields.map(field =>
    [field.key, field.lines.map(entry => entry.text).join('\n')]))
  return { title: details.title, keys: details.fields.map(field => field.key), byKey,
    text: details.fields.map(field => field.label + ': ' + byKey.get(field.key)).join('\n') }
}

test('reader Serial content makes every control character visible without rewriting author text', () => {
  const query = (id: string, tx: unknown, delimiter: unknown = 'END') => ({
    type: 'tool-action', id, target: 'serial-1', action: 'query',
    arguments: { tx_format: 'text', tx_value: tx, delimiter_format: 'text', delimiter_value: delimiter,
      receive_mode: 'delimiter', max_bytes: 64 },
  })
  const steps: FixtureStep[] = [
    query('crlf', 'AT\r\n', '\r\n'),
    query('literal-escapes', '\\r\\n', '\\r\\n'),
    query('literal-marker', '[CR]', '[[LF]'),
    query('empty', '', ''),
    query('backslash', '\\', '\\\\'),
    query('unicode', '中文😀\t', '結束\n'),
    { type: 'tool-action', id: 'bound', target: 'serial-1', action: 'send',
      arguments: { tx_format: 'text', tx_value: 'stored' },
      bindings: { tx_value: { source: 'literal', value: 'AT\r' } } },
    { type: 'bg-interaction', id: 'bg-send', background_id: 'bg-a', timeout_ms: null,
      operation: { kind: 'command', command: 'serial-send', wait_for_completion: false,
        arguments: { tx_format: 'text', tx_value: 'BG\n' } } },
    { type: 'show-message', id: 'author', target: 'message-1',
      fields: [{ kind: 'text', text: 'AT\r\n[CR]', newline: false }] },
    { type: 'set-variable', id: 'variable', variable: 'message',
      value: { source: 'literal', value: 'AT\r\n[CR]' } },
  ]
  const view = fixtureView(steps)
  const args = (id: string) => readFixtureStep(view, id, ['arguments']).byKey.get('arguments') ?? ''
  expect(args('crlf')).toContain('TX Data: AT[CR][LF]')
  expect(args('crlf')).toContain('RX Delimiter: [CR][LF]')
  // Stored escape notation and a literal backslash stay verbatim; they
  // are already visible and differ from the bracketed control form.
  expect(args('literal-escapes')).toContain('TX Data: \\r\\n')
  expect(args('literal-escapes')).toContain('RX Delimiter: \\r\\n')
  expect(args('literal-escapes')).not.toContain('[CR]')
  // Literal bracket text is doubled so it cannot be mistaken for a
  // bracketed control character.
  expect(args('literal-marker')).toContain('TX Data: [[CR]')
  expect(args('literal-marker')).toContain('RX Delimiter: [[[[LF]')
  expect(args('empty')).toContain('TX Data: (empty string)')
  expect(args('empty')).toContain('RX Delimiter: (empty string)')
  expect(args('backslash')).toContain('TX Data: \\')
  expect(args('backslash')).toContain('RX Delimiter: \\\\')
  expect(args('unicode')).toContain('TX Data: 中文😀[TAB]')
  expect(args('unicode')).toContain('RX Delimiter: 結束[LF]')
  expect(readFixtureStep(view, 'bound', ['bindings']).byKey.get('bindings'))
    .toContain('TX Data: Fixed value AT[CR]')
  expect(args('bg-send')).toContain('TX Data: BG[LF]')
  // Author text and ordinary variable values are not Serial content
  // fields and keep their exact characters.
  expect(args('author')).toContain('AT\r\n[CR]')
  expect(args('author')).not.toContain('[LF]')
  expect(args('variable')).toContain('AT\r\n[CR]')
  // Every C0 control, DEL and C1 control, one cell each.
  const names = ['NUL', 'SOH', 'STX', 'ETX', 'EOT', 'ENQ', 'ACK', 'BEL', 'BS', 'TAB', 'LF', 'VT',
    'FF', 'CR', 'SO', 'SI', 'DLE', 'DC1', 'DC2', 'DC3', 'DC4', 'NAK', 'SYN', 'ETB', 'CAN', 'EM',
    'SUB', 'ESC', 'FS', 'GS', 'RS', 'US']
  const controls = [...Array(32).keys(), 0x7f, ...Array.from({ length: 32 }, (_, i) => 0x80 + i)]
  const controlView = fixtureView(controls.map(code => query('control-' + code, String.fromCharCode(code))))
  for (const code of controls) {
    const expected = code < 32 ? '[' + names[code] + ']'
      : code === 0x7f ? '[DEL]' : '[U+' + code.toString(16).toUpperCase().padStart(4, '0') + ']'
    expect(readFixtureStep(controlView, 'control-' + code, ['arguments']).byKey.get('arguments'),
      'U+' + code.toString(16)).toContain('TX Data: ' + expected)
  }
})

test('reader Step Reference fields stay in scope for every step kind and selection', () => {
  const tools = fixtureTools.map(tool => (tool as { id: string }).id === 'power-1'
    ? { id: 'power-1', display_name: 'Supply-marker', tool: 'powers', setup: {} } as never : tool)
  const steps: FixtureStep[] = [
    { type: 'wait', id: 'wait', duration_ms: 123 },
    { type: 'set-variable', id: 'set', variable: 'setpoint-marker',
      value: { source: 'variable', variable: 'source-marker' } },
    { type: 'output', id: 'output', name: 'output-marker', page: 'page-marker',
      value: { source: 'variable', variable: 'reading-marker' } },
    { type: 'assert', id: 'assert', left: { source: 'variable', variable: 'left-marker' },
      operator: 'equal', right: { source: 'literal', value: 7 }, message: 'message-marker' },
    { type: 'show-message', id: 'message', target: 'message-2', fields: [
      { kind: 'text', text: 'text-marker', newline: true },
      { kind: 'output', step_id: 'wait', pointer: '', newline: false }] },
    { type: 'tool-action', id: 'tool', target: 'power-1', action: 'set-output',
      arguments: { channel: 1, voltage: 2.5 },
      bindings: { voltage: { source: 'variable', variable: 'volt-marker' } } },
    { type: 'bg-interaction', id: 'bg', background_id: 'bg-a', timeout_ms: 99,
      operation: { kind: 'command', command: 'serial-send', wait_for_completion: true,
        arguments: { tx_format: 'text', tx_value: 'tx-marker' },
        bindings: { tx_value: { source: 'variable', variable: 'bind-marker' } } } },
    { type: 'background', id: 'background', background_id: 'bg-a', action: 'worker-on', capture: true },
    { type: 'string-process', id: 'string', operation: 'trim',
      arguments: { input: { source: 'variable', variable: 'string-marker' } } },
    { type: 'byte-process', id: 'byte', operation: { kind: 'byte-length' },
      arguments: { input: { source: 'variable', variable: 'byte-marker' } } },
    { type: 'array-process', id: 'array', operation: 'length',
      arguments: { input: { source: 'variable', variable: 'array-marker' } } },
    { type: 'for', id: 'for', variable: 'loop-marker', range: { start: '11', stop: '22', step: '3' }, steps: [] },
    { type: 'while', id: 'while', left: { source: 'variable', variable: 'while-marker' },
      operator: 'less-than', right: { source: 'literal', value: 5 }, max_iterations: 9, steps: [] },
    { type: 'if', id: 'if', left: { source: 'variable', variable: 'if-marker' },
      operator: 'equal', right: { source: 'literal', value: 1 }, then_steps: [], else_steps: [] },
  ]
  const view = fixtureView(steps, tools)
  const all = ['name', 'position', 'type', 'target', 'arguments', 'bindings']
  const present: Record<string, string[]> = {
    wait: ['name', 'position', 'type', 'arguments'],
    set: all.filter(field => field !== 'target'),
    output: all.filter(field => field !== 'target'),
    assert: all.filter(field => field !== 'target'),
    message: all,
    tool: all,
    bg: all,
    background: all.filter(field => field !== 'bindings'),
    string: all.filter(field => field !== 'target'),
    byte: all.filter(field => field !== 'target'),
    array: all.filter(field => field !== 'target'),
    for: ['name', 'position', 'type', 'arguments'],
    while: all.filter(field => field !== 'target'),
    if: all.filter(field => field !== 'target'),
  }
  // 14 step kinds x 15 selections (none, each single, all, duplicated
  // all, each duplicated single).
  const selections = [[], ...all.map(field => [field]), all,
    [...all, ...all], ...all.map(field => [field, field])]
  for (const step of steps) {
    for (const selection of selections) {
      const expected = [...new Set(selection)].filter(field => present[step.id].includes(field))
      // Derived Bindings are omitted only when Arguments is also
      // selected; a Bindings-only selection still shows the sources.
      const derived = ['set', 'output', 'assert', 'message', 'string', 'byte', 'array', 'while', 'if']
      const keys = expected.filter(field =>
        !(field === 'bindings' && selection.includes('arguments') && derived.includes(step.id)))
      expect(readFixtureStep(view, step.id, selection).keys,
        step.id + ' [' + selection.join(',') + ']').toEqual(keys)
    }
  }
  const field = (id: string, key: string) => readFixtureStep(view, id, [key]).byKey.get(key) ?? ''
  // Name and Type scopes: the Name field identifies the entity (a
  // set-variable by its variable, a For by its range, a background
  // command by its command); the Type field is the plain kind.
  expect(field('set', 'name')).toBe('Set Variable: setpoint-marker')
  expect(field('set', 'type')).toBe('Set Variable')
  expect(field('set', 'arguments')).toContain('setpoint-marker')
  expect(field('set', 'bindings')).toContain('source-marker')
  expect(field('set', 'bindings')).not.toContain('setpoint-marker')
  expect(field('for', 'name')).toBe('For loop-marker = 11..22')
  expect(field('for', 'type')).toBe('For loop')
  expect(field('for', 'arguments')).toContain('loop-marker')
  expect(field('bg', 'name')).toBe('BG Command: Serial Send')
  expect(field('bg', 'type')).toBe('Background interaction')
  expect(field('bg', 'arguments')).toContain('tx-marker')
  expect(field('bg', 'arguments')).not.toContain('bind-marker')
  expect(field('bg', 'bindings')).toContain('bind-marker')
  expect(field('bg', 'bindings')).not.toContain('tx-marker')
  expect(field('output', 'name')).toBe('Output: output-marker')
  expect(field('output', 'type')).toBe('Output')
  expect(field('output', 'arguments')).toContain('page-marker')
  expect(field('output', 'arguments')).not.toContain('output-marker')
  expect(field('output', 'bindings')).not.toContain('page-marker')
  expect(field('tool', 'name')).toBe('Power Set Output')
  expect(field('tool', 'type')).toBe('Tool action (Power Set Output)')
  expect(field('tool', 'target')).toContain('Supply-marker')
  expect(field('tool', 'arguments')).not.toContain('volt-marker')
  expect(field('tool', 'bindings')).toContain('volt-marker')
  expect(field('tool', 'bindings')).not.toContain('2.5')
  expect(field('message', 'target')).toBe('Message 2')
  expect(field('message', 'arguments')).not.toContain('Message 2')
  expect(field('background', 'name')).toBe('Background Worker ON')
  expect(field('background', 'type')).toBe('Background')
  expect(field('while', 'type')).toBe('While loop')
  expect(field('string', 'type')).toBe('String Process')
  // The overview title carries the command once, not again in the
  // summary's command line.
  const bgEntry = { step: steps.find(step => step.id === 'bg') as never, position: '7' }
  const overview = overviewStepText(bgEntry, view, fixtureContext(view) as never)
  expect(overview.title).toBe('7 · BG Command: Serial Send')
  expect(overview.summary).not.toContain('Command: Serial Send')
  expect(overview.summary).toContain('bind-marker')
})

test('reader names containing undefined and similar words are kept, missing names are not invented', () => {
  const words = ['undefined-count', 'undefined', 'null-count', 'NaN-value', 'Infinity-value', 'true-value', 'false']
  const steps: FixtureStep[] = [
    ...words.map((word, index) => ({ type: 'for', id: 'for-' + index, variable: word,
      range: { start: '0', stop: '3', step: '1' }, steps: [] })),
    ...words.map((word, index) => ({ type: 'output', id: 'output-' + index, name: word,
      page: 'Main', value: { source: 'literal', value: 1 } })),
    { type: 'set-variable', id: 'set-undefined', variable: 'undefined-count',
      value: { source: 'literal', value: 1 } },
    { type: 'for', id: 'for-missing', variable: undefined, range: { start: '0', stop: '3', step: '1' }, steps: [] },
    { type: 'for', id: 'for-empty', variable: '', range: { start: '0', stop: '3', step: '1' }, steps: [] },
    { type: 'output', id: 'output-missing', name: undefined, page: 'Main',
      value: { source: 'literal', value: 1 } },
    { type: 'output', id: 'output-empty', name: '', page: 'Main',
      value: { source: 'literal', value: 1 } },
  ]
  const view = fixtureView(steps)
  const field = (id: string, key: string) => readFixtureStep(view, id, [key]).byKey.get(key) ?? ''
  words.forEach((word, index) => {
    expect(field('for-' + index, 'name')).toBe('For ' + word + ' = 0..3')
    expect(field('output-' + index, 'name')).toBe('Output: ' + word)
  })
  expect(field('set-undefined', 'arguments')).toContain('undefined-count')
  expect(field('for-missing', 'name')).toBe('For loop')
  expect(field('for-missing', 'name')).not.toContain('undefined')
  expect(field('for-empty', 'name')).toContain('= 0..3')
  // Missing and empty output names both read as the plain type name;
  // the duplicate-name suffix is the only addition.
  expect(field('output-missing', 'name')).toMatch(/^Output \(Step \d+\)$/)
  expect(field('output-empty', 'name')).toMatch(/^Output \(Step \d+\)$/)
})

test('reader numbers keep negative zero and mark integers beyond the safe range as approximate', () => {
  const cases: [number, string][] = [
    [-0, '-0'], [0, '0'], [Number.MAX_SAFE_INTEGER, '9007199254740991'],
    [Number.MAX_SAFE_INTEGER + 1, '≈9007199254740992 (approximate)'],
    [-Number.MAX_SAFE_INTEGER, '-9007199254740991'],
    [-Number.MAX_SAFE_INTEGER - 1, '≈-9007199254740992 (approximate)'],
    [18446744073709551615, '≈18446744073709552000 (approximate)'],
    [-18446744073709551615, '≈-18446744073709552000 (approximate)'],
    [0.1, '0.1'], [1e21, '≈1e+21 (approximate)'],
  ]
  const steps: FixtureStep[] = [
    ...cases.map(([value], index) => ({ type: 'set-variable', id: 'number-' + index,
      variable: 'x', value: { source: 'literal', value } })),
    { type: 'wait', id: 'wait-huge', duration_ms: 18446744073709551615 },
    { type: 'tool-action', id: 'voltage-huge', target: 'power-1', action: 'set-output',
      arguments: { channel: 1, voltage: 18446744073709551615 } },
  ]
  const view = fixtureView(steps)
  cases.forEach(([, expected], index) => {
    const text = readFixtureStep(view, 'number-' + index, ['arguments']).byKey.get('arguments') ?? ''
    expect(text).toContain('Fixed value ' + expected)
    if (!expected.includes('approximate')) expect(text).not.toContain('≈')
  })
  expect(readFixtureStep(view, 'wait-huge', ['arguments']).byKey.get('arguments'))
    .toContain('≈18446744073709552000 (approximate)')
  expect(readFixtureStep(view, 'voltage-huge', ['arguments']).byKey.get('arguments'))
    .toContain('Voltage: ≈18446744073709552000 (approximate) V')
  expect(readFixtureStep(view, 'wait-huge', ['arguments'], 'zh-TW').byKey.get('arguments'))
    .toContain('≈18446744073709552000（近似值）')
})

test('reader labels every known tool action and parameter in both languages, custom names stay recognizable', () => {
  const actions: Record<string, string[]> = {
    'meter-1': ['measure'],
    'power-1': ['set-output', 'protection-status', 'measure', 'output-on', 'output-off'],
    'serial-1': ['send', 'send-file', 'receive', 'query'],
    'scope-1': ['channel-display', 'channel-scale', 'channel-offset', 'timebase-scale',
      'timebase-position', 'trigger-edge', 'single-wait', 'measure', 'capture', 'screenshot', 'autoscale'],
    'load-1': ['set-load', 'input-on', 'input-off', 'measure', 'input-state', 'readback', 'protection-status'],
    'wavegen-1': ['set-output'],
  }
  const actionSteps: FixtureStep[] = Object.entries(actions).flatMap(([target, list]) =>
    list.map(action => ({ type: 'tool-action', id: target + '-' + action, target, action, arguments: {} })))
  const actionView = fixtureView(actionSteps)
  for (const locale of ['en', 'zh-TW'] as const) {
    for (const step of actionSteps) {
      const name = readFixtureStep(actionView, step.id, ['name'], locale).byKey.get('name') ?? ''
      expect(name, locale + ' ' + step.id).not.toContain(' / ')
      expect(name).not.toContain(String(step.target))
      expect(name).not.toContain(String(step.action))
    }
  }
  expect(readFixtureStep(actionView, 'wavegen-1-set-output', ['name']).byKey.get('name'))
    .toBe('Wavegen Set Output')
  expect(readFixtureStep(actionView, 'wavegen-1-set-output', ['name'], 'zh-TW').byKey.get('name'))
    .toBe('設定波形產生器輸出')
  const customView = fixtureView([{ type: 'tool-action', id: 'custom', target: 'wavegen-1',
    action: 'custom-action', arguments: { custom_flag: true } }])
  expect(readFixtureStep(customView, 'custom', ['name']).byKey.get('name'))
    .toBe('Wavegen / custom-action')
  expect(readFixtureStep(customView, 'custom', ['arguments']).byKey.get('arguments'))
    .toContain('custom_flag:')
  const unknownView = fixtureView([
    { type: 'bg-interaction', id: 'unknown-bg', background_id: 'bg-a', timeout_ms: null,
      operation: { kind: 'custom-kind' } },
    { type: 'background', id: 'unknown-background', background_id: 'bg-a',
      action: 'custom-action', capture: false },
    { type: 'string-process', id: 'unknown-process', operation: 'custom-operation',
      arguments: { input: { source: 'literal', value: 'x' } } },
  ])
  expect(readFixtureStep(unknownView, 'unknown-bg', ['name']).byKey.get('name')).toBe('custom-kind')
  expect(readFixtureStep(unknownView, 'unknown-background', ['name']).byKey.get('name'))
    .toBe('custom-action')
  expect(readFixtureStep(unknownView, 'unknown-process', ['arguments']).byKey.get('arguments'))
    .toContain('custom-operation')

  // Parameter inventory: universal quantities, then each tool-gated
  // editor's keys. A custom action disables applicability filtering
  // so every key is shown with its own label.
  const samples: Record<string, unknown> = {
    channel: 1, voltage: 1, current: 1, frequency: 1, amplitude: 1, resistance: 1, power: 1,
    offset: -0.5, phase: 90, waveform: 'sine', duty_cycle: 50,
    path: 'command.bin', tx_format: 'text', tx_value: 'AT', delimiter_format: 'text',
    delimiter_value: 'END', receive_mode: 'single', max_bytes: 64, expected_bytes: 8,
    idle_gap_ms: 10, fail_on_read_timeout: true, enable_rx_text: true,
    source_channel: 1, channels: [1], on: true, off: true, query: true,
    volts_per_division: 1, volts: 0, seconds_per_division: 1, seconds: 0, level: 0,
    slope: 'positive', item: 'vpp', trigger_timeout_ms: 100, trigger_poll_interval_ms: 10,
    points: 100, format: 'png', acquire_mode: 'normal',
    vdrop: 1, mode: 'CC', range: 'auto', rise_slew: 1, fall_slew: 1,
  }
  const keyTool = (key: string) =>
    ['path', 'tx_format', 'tx_value', 'delimiter_format', 'delimiter_value', 'receive_mode',
      'max_bytes', 'expected_bytes', 'idle_gap_ms', 'fail_on_read_timeout', 'enable_rx_text'].includes(key)
      ? 'serial-1'
      : ['source_channel', 'channels', 'on', 'off', 'query', 'volts_per_division', 'volts',
        'seconds_per_division', 'seconds', 'level', 'slope', 'item', 'trigger_timeout_ms',
        'trigger_poll_interval_ms', 'points', 'format', 'acquire_mode'].includes(key)
        ? 'scope-1'
        : ['vdrop', 'mode', 'range', 'rise_slew', 'fall_slew'].includes(key) ? 'load-1' : 'wavegen-1'
  const keys = Object.keys(samples)
  const paramView = fixtureView(keys.map(key => ({ type: 'tool-action', id: 'param-' + key,
    target: keyTool(key), action: 'custom-action', arguments: { [key]: samples[key] } })))
  for (const locale of ['en', 'zh-TW'] as const) {
    for (const key of keys) {
      const text = readFixtureStep(paramView, 'param-' + key, ['arguments'], locale)
        .byKey.get('arguments') ?? ''
      expect(text, locale + ' ' + key).not.toContain(key + ':')
      expect(text.length).toBeGreaterThan(0)
    }
  }
  const wavegen = fixtureView([{ type: 'tool-action', id: 'wavegen-set', target: 'wavegen-1',
    action: 'set-output', arguments: { channel: 1, voltage: 3.3, frequency: 1000, amplitude: 2,
      offset: -0.5, duty_cycle: 50, phase: 90, waveform: 'sine' } }])
  const en = readFixtureStep(wavegen, 'wavegen-set', ['arguments']).byKey.get('arguments') ?? ''
  for (const label of ['CH1', 'Voltage: 3.3 V', 'Frequency: 1000 Hz', 'Amplitude: 2',
    'Offset: -0.5', 'Duty cycle: 50', 'Phase: 90', 'Waveform: sine'])
    expect(en).toContain(label)
  const zh = readFixtureStep(wavegen, 'wavegen-set', ['arguments'], 'zh-TW').byKey.get('arguments') ?? ''
  for (const label of ['CH1', '電壓: 3.3 V', '頻率: 1000 Hz', '振幅: 2',
    '偏移: -0.5', '工作週期: 50', '相位: 90', '波形: sine'])
    expect(zh).toContain(label)
})
