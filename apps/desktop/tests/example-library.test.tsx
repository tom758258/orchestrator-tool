import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { confirm, message, open, save } from '@tauri-apps/plugin-dialog'
import type { ComponentProps } from 'react'
import type ResultChart from '../src/ResultChart'
import { createAppRunFixture } from './support/appRunFixture'

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
  Channel: class { constructor(public onmessage: (event: unknown) => void) {} },
}))
const rejectListener = vi.hoisted(() => new Set<string>())
const exampleEvents = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>())
vi.mock('@tauri-apps/api/event', () => ({
  emitTo: vi.fn(async () => {}),
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    if (rejectListener.delete(name)) throw Error('Registration failed')
    exampleEvents.set(name, handler)
    return () => { if (exampleEvents.get(name) === handler) exampleEvents.delete(name) }
  },
}))
vi.mock('@tauri-apps/api/app', () => ({ getVersion: async () => '0.1.0' }))
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ setTheme: async () => {}, onCloseRequested: async () => () => {} }),
}))
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn(), message: vi.fn(), open: vi.fn(), save: vi.fn() }))
vi.mock('../src/chartPng', () => ({ chartPng: async () => new Uint8Array([137, 80, 78, 71]) }))
vi.mock('echarts/core', () => ({ use: vi.fn(), init: () => ({ setOption: vi.fn(), resize: vi.fn(), dispose: vi.fn() }) }))
// Chart rendering has its own tests; observe the run snapshot passed across this boundary.
const resultCharts = vi.hoisted(() => ({ real: false }))
afterEach(() => { resultCharts.real = false })
vi.mock('../src/ResultChart', async (importOriginal) => {
  const { default: RealChart } = await importOriginal<typeof import('../src/ResultChart')>()
  return { default: (props: ComponentProps<typeof ResultChart>) => resultCharts.real ? <RealChart {...props} /> : <>
    <div data-testid="chart-snapshot">{JSON.stringify({ runId: props.runId, sampling: props.changeSettings, fitData: props.fitData })}</div>
    <div data-testid="chart-panels">{JSON.stringify(props.panels)}</div>
  </> }
})

vi.mock('../src/ChartPlot', () => ({ default: ({ panel, bounded }: { panel: { type: string }; bounded?: { values: Float64Array; onRangeChange?: (range: { min: number; max: number }) => void } }) =>
  <div role="img" aria-label={`${panel.type} chart`} onDoubleClick={() => bounded?.onRangeChange?.({ min: 1, max: 2 })}>{bounded?.values.length ?? 0} displayed samples</div> }))

const { state, deferred, runCalls, mount } = createAppRunFixture()

// Product callbacks awaiting native I/O can outlive the test body, even
// though React has unmounted. Keep the response controls owned by each case;
// cancel the outward replies before the next case installs its own mocks.
function caseReplies() {
  const cancelled = deferred<never>()
  const reason = Error('Example Library test finished')
  let closed = false
  // A case may end before issuing any native request.
  void cancelled.promise.catch(() => {})
  async function owned<T>(reply: () => T | Promise<T>) {
    if (closed) throw reason
    // Both success and rejection from the original reply remain observed,
    // but neither can resume an old product callback after cancellation.
    return Promise.race([reply(), cancelled.promise])
  }
  const replies = {
    invoke: vi.fn(vi.mocked(invoke).getMockImplementation()),
    open: vi.fn<typeof open>(vi.mocked(open).getMockImplementation()),
    save: vi.fn<typeof save>(vi.mocked(save).getMockImplementation()),
    message: vi.fn<typeof message>(vi.mocked(message).getMockImplementation()),
    confirm: vi.fn<typeof confirm>(vi.mocked(confirm).getMockImplementation()),
  }
  vi.mocked(invoke).mockImplementation((...args) => owned(() => replies.invoke(...args)))
  vi.mocked(open).mockImplementation((...args) => owned(() => replies.open(...args)))
  vi.mocked(save).mockImplementation((...args) => owned(() => replies.save(...args)))
  vi.mocked(message).mockImplementation((...args) => owned(() => replies.message(...args)))
  vi.mocked(confirm).mockImplementation((...args) => owned(() => replies.confirm(...args)))
  return { ...replies, close: () => {
    if (closed) return
    closed = true
    cancelled.reject(reason)
  } }
}
let replies: ReturnType<typeof caseReplies>
beforeEach(() => { replies = caseReplies() })
afterEach(async () => {
  // Drain cancellation continuations while the old React tree and its
  // mocks still belong to this case. Do not await an unresolved raw reply.
  await act(async () => replies.close())
})


const folderKey = 'orchestrator.example-library.folders'
beforeEach(() => {
  const previous = localStorage.getItem(folderKey)
  localStorage.removeItem(folderKey)
  // Vitest runs this per-case cleanup after the shared afterEach has
  // unmounted React and restored the Storage spy. Unlike a test-body
  // finally, it does not wait for the timed-out test to resume.
  return () => {
    if (previous === null) localStorage.removeItem(folderKey)
    else localStorage.setItem(folderKey, previous)
  }
})


// 10/11: the header entry stays and the docked reader gains its own;
// both open the same library, so tests name the entry they mean.
const exampleLibraryButtons = () =>
  screen.getAllByRole<HTMLButtonElement>('button', { name: /^Example Library(, Unsaved example)?$/ })
const exampleLibraryButton = () => exampleLibraryButtons().find(button => !button.closest('.ex-dock'))!
async function openExampleLibrary(signal: AbortSignal) {
  signal.throwIfAborted()
  const existing = screen.queryByRole('dialog', { name: 'Example Library' })
  if (existing) return existing
  const button = exampleLibraryButton()
  if (button.disabled) await waitFor(() => expect(button.disabled).toBe(false))
  signal.throwIfAborted()
  await act(async () => fireEvent.click(button))
  signal.throwIfAborted()
  return screen.getByRole('dialog', { name: 'Example Library' })
}

async function clickLibraryButton(dialog: HTMLElement, name: string, signal: AbortSignal) {
  signal.throwIfAborted()
  expect(dialog.isConnected).toBe(true)
  const button = within(dialog).getByRole<HTMLButtonElement>('button', { name })
  if (button.disabled) await waitFor(() => expect(button.disabled).toBe(false))
  signal.throwIfAborted()
  expect(button.isConnected).toBe(true)
  await act(async () => fireEvent.click(button))
  signal.throwIfAborted()
}


test('Example Library searches overlapping sources and loads the selected standalone Template', async ({ signal }) => {
  const { invoke: invokeReply, open: openReply, save: saveReply } = replies
  const original = invokeReply.getMockImplementation()!
  const folder = '/examples'
  const nested = folder + '/nested'
  const entryPath = nested + '/serial.example'
  const manifest = { id: 'shared', title: 'Serial exercise', description: 'Bundled command',
    category: 'Communication', difficulty: 'beginner', language: 'en', tags: ['transfer'], required_tools: ['serial'] }
  const source = { kind: 'file', path: entryPath }
  let installed: unknown
  invokeReply.mockImplementation(async (command, args) => {
    if (command === 'example_built_ins') return [{
      ...manifest, title: 'Built-in exercise', tags: ['transfer'], required_tools: ['meters'],
    }]
    if (command === 'example_library_folder') return (args as { path: string }).path
    if (command === 'example_library_open_folder') return
    if (command === 'example_library_scan') {
      const entries = [{ path: entryPath, manifest }]
      const isParent = (args as { path: string }).path === folder
      if (isParent) entries.push({
        path: folder + '/other.example', manifest: { ...manifest, title: 'Another exercise', tags: [], description: '' },
      })
      return { entries, warnings: [], warning_count: 0, skipped_links: isParent ? 2 : 0, cancelled: false, limited: false }
    }
    if (command === 'example_library_template') return { id: manifest.id, needs_destination: true }
    if (command === 'example_change') {
      installed = args
      return { version: { session: 1, revision: 1 }, draft: null, saved: true, warnings: [],
        template: JSON.stringify({ ...state.currentDraft, name: 'Standalone serial exercise' }) }
    }
    if (command === 'example_window') return false
    return original(command, args)
  })
  await mount()
  let element = await openExampleLibrary(signal)
  let dialog = within(element)
  const click = (name: string) => clickLibraryButton(element, name, signal)
  expect(await dialog.findByRole('button', { name: /Built-in exercise/ })).toBeTruthy()
  signal.throwIfAborted()
  openReply.mockResolvedValueOnce(folder)
  await click('Add Folder…')
  await dialog.findByRole('button', { name: /Serial exercise/ })
  signal.throwIfAborted()
  await click('Rename Library')
  fireEvent.change(dialog.getByLabelText('Display name'), { target: { value: 'Training' } })
  await click('Apply')
  await click('Close')
  expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull()
  element = await openExampleLibrary(signal)
  dialog = within(element)
  await click('Training')
  await dialog.findByRole('button', { name: /Serial exercise/ })
  signal.throwIfAborted()
  fireEvent.change(dialog.getByLabelText('Search examples'), { target: { value: 'Another exercise' } })
  expect(dialog.getByRole('button', { name: /Another exercise/ })).toBeTruthy()
  expect(dialog.queryByRole('button', { name: /Serial exercise/ })).toBeNull()
  for (const query of ['Bundled command', 'transfer']) {
    fireEvent.change(dialog.getByLabelText('Search examples'), { target: { value: query } })
    expect(dialog.getByRole('button', { name: /Serial exercise/ })).toBeTruthy()
    expect(dialog.queryByRole('button', { name: /Another exercise/ })).toBeNull()
  }
  openReply.mockResolvedValueOnce(nested)
  await click('Add Folder…')
  await dialog.findByRole('button', { name: /Serial exercise/ })
  signal.throwIfAborted()
  await click('Open Folder')
  expect(invoke).toHaveBeenCalledWith('example_library_open_folder', { path: nested })
  await click('Remove Folder')
  expect(JSON.parse(localStorage.getItem(folderKey)!)).toEqual([{ path: folder, name: 'Training' }])
  openReply.mockResolvedValueOnce(nested)
  await click('Add Folder…')
  await click('All Sources')
  expect(await dialog.findByRole('button', { name: /Built-in exercise/ })).toBeTruthy()
  signal.throwIfAborted()
  expect(await dialog.findByText('Skipped links or junctions: 2')).toBeTruthy()
  signal.throwIfAborted()
  expect(dialog.getAllByRole('button', { name: /Serial exercise/ })).toHaveLength(2)
  fireEvent.change(dialog.getByLabelText('Tool'), { target: { value: 'serial' } })
  expect(dialog.queryByRole('button', { name: /Built-in exercise/ })).toBeNull()
  const fromNested = () => dialog.getAllByRole('button', { name: /Serial exercise/ })
    .find(button => within(button).queryByText('nested'))
  expect(fromNested()).toBeTruthy()
  fireEvent.click(fromNested()!)
  const detail = within(dialog.getByRole('region', { name: 'Example Details' }))
  expect(detail.getByRole('heading', { name: 'Serial exercise' })).toBeTruthy()
  expect(detail.getByText('Bundled command')).toBeTruthy()
  expect(detail.getByText(entryPath)).toBeTruthy()
  expect(detail.getByText('nested')).toBeTruthy()
  fireEvent.change(dialog.getByLabelText('Search examples'), { target: { value: 'no-match' } })
  expect(detail.queryByText('Bundled command')).toBeNull()
  expect(detail.getByText('Select an example to view its details.')).toBeTruthy()
  expect(dialog.getByRole<HTMLButtonElement>('button', { name: 'Load Template Only' }).disabled).toBe(true)
  fireEvent.change(dialog.getByLabelText('Search examples'), { target: { value: 'transfer' } })
  expect(detail.getByText('Bundled command')).toBeTruthy()
  fireEvent.click(dialog.getByText('Filters', { selector: 'summary' }))
  fireEvent.change(dialog.getByLabelText('Category'), { target: { value: 'Communication' } })
  const assertSelection = () => {
    expect(screen.getByRole('dialog', { name: 'Example Library' })).toBe(element)
    expect(dialog.getByRole('button', { name: 'All Sources' }).getAttribute('aria-pressed')).toBe('true')
    expect((dialog.getByLabelText('Search examples') as HTMLInputElement).value).toBe('transfer')
    expect((dialog.getByLabelText('Tool') as HTMLSelectElement).value).toBe('serial')
    expect((dialog.getByLabelText('Category') as HTMLSelectElement).value).toBe('Communication')
    expect(element.querySelector('details')?.open).toBe(true)
    expect(fromNested()!.getAttribute('aria-pressed')).toBe('true')
  }
  openReply.mockResolvedValueOnce(null)
  await click('Add Folder…')
  assertSelection()
  const picker = deferred<null>()
  openReply.mockReturnValueOnce(picker.promise)
  await click('Open Example File…')
  expect(dialog.getByRole<HTMLButtonElement>('button', { name: 'Close' }).disabled).toBe(true)
  fireEvent(element, new Event('cancel', { cancelable: true }))
  await act(async () => picker.resolve(null))
  signal.throwIfAborted()
  assertSelection()
  saveReply.mockResolvedValueOnce(null).mockResolvedValueOnce('permanent.json')
  await click('Load Template Only')
  assertSelection()
  expect(installed).toBeUndefined()
  await click('Load Template Only')
  expect(installed).toMatchObject({
    version: { session: 0, revision: 0 },
    change: { action: 'load-template', source, destination: 'permanent.json' },
  })
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'example_change')).toHaveLength(1)
  expect(runCalls()).toHaveLength(0)
  expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull()
})

test('Example Library cancels an aggregate scan and ignores a superseded folder result', async ({ signal }) => {
  const { invoke: invokeReply } = replies
  const original = invokeReply.getMockImplementation()!
  const response = deferred<unknown>()
  const stale = deferred<unknown>()
  const manifest = { id: 'late', title: 'Late exercise', description: '', category: '', difficulty: 'beginner',
    language: 'en', tags: [], required_tools: [] }
  const folders = [{ name: 'First folder', path: '/first' }, { name: 'Second folder', path: '/second' }]
  const requests: string[] = []
  const scanned: string[] = []
  const cancelled: string[] = []
  invokeReply.mockImplementation(async (command, args) => {
    if (command === 'example_built_ins') return [{ ...manifest, title: 'Built-in exercise' }]
    if (command === 'example_library_scan') {
      const { path, request } = args as { path: string; request: string }
      scanned.push(path)
      requests.push(request)
      return scanned.length === 1 ? response.promise : stale.promise
    }
    if (command === 'example_library_cancel') {
      cancelled.push((args as { request: string }).request)
      return
    }
    return original(command, args)
  })
  localStorage.setItem(folderKey, JSON.stringify(folders))
  await mount()
  const element = await openExampleLibrary(signal)
  const dialog = within(element)
  const click = (name: string) => {
    signal.throwIfAborted()
    expect(element.isConnected).toBe(true)
    const button = dialog.getByRole<HTMLButtonElement>('button', { name })
    expect(button.disabled).toBe(false)
    fireEvent.click(button)
  }
  click('All Sources')
  await waitFor(() => expect(scanned).toEqual(['/first']))
  click('Cancel Scan')
  expect(cancelled).toEqual([requests[0]])
  const result = { entries: [{ path: '/first/late.example', manifest }], warnings: [],
    warning_count: 0, skipped_links: 0, cancelled: false, limited: false }
  // Even when the native reply wins the race with cancellation, a second
  // folder must not start and the completed entries remain available.
  await act(async () => response.resolve(result))
  signal.throwIfAborted()
  expect(await dialog.findByText('Scan cancelled. Partial results are shown.')).toBeTruthy()
  expect(scanned).toEqual(['/first'])
  expect(dialog.getByRole('button', { name: /Late exercise/ })).toBeTruthy()

  click('First folder')
  await waitFor(() => expect(scanned).toEqual(['/first', '/first']))
  click('Built-in')
  await dialog.findByRole('button', { name: /Built-in exercise/ })
  await act(async () => stale.resolve(result))
  signal.throwIfAborted()
  expect(cancelled).toEqual(requests)
  expect(dialog.queryByRole('button', { name: /Late exercise/ })).toBeNull()
})

async function mountExampleLibraryFilters(signal: AbortSignal) {
  const manifest = (id: string, title: string, required_tools: string[], category: string,
    difficulty: string, language = 'en') =>
    ({ id, title, description: '', category, difficulty, language, tags: [], required_tools })
  const serial = manifest('serial-ex', 'Serial exercise', ['serial'], 'Communication', 'beginner')
  const voltage = manifest('voltage-ex', 'Voltage exercise', ['powers'], 'Power', 'advanced')
  const meters = manifest('meters-ex', 'Meters exercise', ['meters'], 'Communication', 'beginner')
  const voltageZh = manifest('voltage-ex', 'Voltage exercise zh', ['powers'], '電源', 'advanced', 'zh-TW')
  const entry = (item: typeof serial) => ({ path: `/examples/${item.id}.example`, manifest: item })
  let folderEntries = [entry(serial), entry(voltage)]
  let scanMode: 'ok' | 'fail' | 'pending' = 'ok'
  let pendingScan = deferred<unknown>()
  const { invoke: invokeReply } = replies
  const original = invokeReply.getMockImplementation()!
  invokeReply.mockImplementation(async (command, args) => {
    if (command === 'example_built_ins') return [serial, voltage, voltageZh]
    if (command === 'example_library_scan') {
      if (scanMode === 'fail') throw Error('Scan failed')
      if (scanMode === 'pending') return pendingScan.promise
      return { entries: folderEntries, warnings: [], warning_count: 0, skipped_links: 0, cancelled: false, limited: false }
    }
    if (command === 'example_library_cancel') return undefined
    if (command === 'example_window') return false
    return original(command, args)
  })
  localStorage.setItem(folderKey, JSON.stringify([{ name: 'Training', path: '/examples' }]))
  await mount()
  const element = await openExampleLibrary(signal)
  const dialog = within(element)
  const select = (label: string) => dialog.getByLabelText<HTMLSelectElement>(label)
  const choose = (label: string, value: string) => {
    signal.throwIfAborted()
    fireEvent.change(select(label), { target: { value } })
  }
  const click = (name: string) => clickLibraryButton(element, name, signal)
  const values = () => [select('Tool').value, select('Category').value, select('Difficulty').value]
  return {
    dialog, entry, serial, voltage, meters, select, choose, click, values,
    setFolder: (entries: ReturnType<typeof entry>[]) => { folderEntries = entries },
    setScanMode: (mode: typeof scanMode) => {
      scanMode = mode
      if (mode === 'pending') pendingScan = deferred<unknown>()
    },
    resolvePending: async (entries: ReturnType<typeof entry>[]) => {
      signal.throwIfAborted()
      await act(async () => pendingScan.resolve(
        { entries, warnings: [], warning_count: 0, skipped_links: 0, cancelled: true, limited: false }))
    },
  }
}

test('Example Library rescan resets only the filters whose options disappeared', async ({ signal }) => {
  const library = await mountExampleLibraryFilters(signal)
  const { dialog, entry, serial, voltage, meters, choose, click, values } = library
  await click('Training')
  await dialog.findByRole('button', { name: /Serial exercise/ })
  choose('Tool', 'serial')
  choose('Category', 'Communication')
  choose('Difficulty', 'beginner')
  fireEvent.click(dialog.getByRole('button', { name: /Serial exercise/ }))
  expect(dialog.queryByRole('button', { name: /Voltage exercise/ })).toBeNull()

  // The Serial example is removed before a same-source rescan: the tool
  // filter and the selection reset, while the category and difficulty
  // options that still exist keep their applied values.
  library.setFolder([entry(voltage), entry(meters)])
  await click('Refresh')
  await dialog.findByRole('button', { name: /Meters exercise/ })
  expect(values()).toEqual(['', 'Communication', 'beginner'])
  expect(dialog.getByText('No example selected')).toBeTruthy()
  expect(within(dialog.getByRole('region', { name: 'Example Details' })).getByText('Select an example to view its details.')).toBeTruthy()
  expect(dialog.queryByRole('button', { name: /Voltage exercise/ })).toBeNull()

  // Now the category and difficulty disappear instead; the tool option
  // that remains must not be reset.
  choose('Tool', 'powers')
  library.setFolder([entry(voltage)])
  await click('Refresh')
  await dialog.findByRole('button', { name: /Voltage exercise/ })
  expect(values()).toEqual(['powers', '', ''])

  // An empty rescan resets every filter, and a later rescan does not
  // resurrect the stale values.
  library.setFolder([])
  await click('Refresh')
  await dialog.findByText('No matching examples.')
  expect(values()).toEqual(['', '', ''])
  library.setFolder([entry(serial), entry(voltage)])
  await click('Refresh')
  await dialog.findByRole('button', { name: /Serial exercise/ })
  expect(dialog.getByRole('button', { name: /Voltage exercise/ })).toBeTruthy()
  expect(values()).toEqual(['', '', ''])
})

test('Example Library syncs filters across language, source, cancelled and failed scans', async ({ signal }) => {
  const library = await mountExampleLibraryFilters(signal)
  const { dialog, entry, serial, voltage, meters, choose, click, values } = library
  await dialog.findByRole('button', { name: /Serial exercise/ })
  choose('Tool', 'serial')
  choose('Category', 'Communication')
  choose('Difficulty', 'beginner')
  // The zh-TW edition has no Serial/beginner option: both reset and the
  // remaining example is listed instead of being filtered out.
  choose('Built-in Example language', 'zh-TW')
  await dialog.findByRole('button', { name: /Voltage exercise zh/ })
  expect(values()).toEqual(['', '', ''])
  // Options that exist in the other edition keep their values.
  choose('Tool', 'powers')
  choose('Difficulty', 'advanced')
  choose('Built-in Example language', 'en')
  await dialog.findByRole('button', { name: /Voltage exercise/ })
  expect(values()).toEqual(['powers', '', 'advanced'])
  expect(dialog.queryByRole('button', { name: /Serial exercise/ })).toBeNull()

  // Switching source deliberately starts from unfiltered results.
  await click('Training')
  await dialog.findByRole('button', { name: /Serial exercise/ })
  expect(values()).toEqual(['', '', ''])
  expect(dialog.getByRole('button', { name: /Voltage exercise/ })).toBeTruthy()

  // A cancelled scan commits partial results: the missing tool option
  // resets, the category/difficulty present in the partial set stay.
  choose('Tool', 'serial')
  choose('Category', 'Communication')
  choose('Difficulty', 'beginner')
  library.setScanMode('pending')
  await click('Refresh')
  await click('Cancel Scan')
  await library.resolvePending([entry(meters)])
  await dialog.findByText('Scan cancelled. Partial results are shown.')
  await dialog.findByRole('button', { name: /Meters exercise/ })
  expect(values()).toEqual(['', 'Communication', 'beginner'])

  // A failed scan commits no entries, so every filter resets; the next
  // successful scan lists everything without resurrecting stale values.
  choose('Tool', 'meters')
  library.setScanMode('fail')
  await click('Refresh')
  await dialog.findByText(/Scan failed/)
  expect(values()).toEqual(['', '', ''])
  library.setScanMode('ok')
  library.setFolder([entry(serial), entry(voltage)])
  await click('Refresh')
  await dialog.findByRole('button', { name: /Serial exercise/ })
  expect(dialog.getByRole('button', { name: /Voltage exercise/ })).toBeTruthy()
  expect(values()).toEqual(['', '', ''])
})


test('folder persistence failure survives successful scanning and clears only on successful save', async ({ signal }) => {
  const { invoke: invokeReply, open: openReply } = replies
  const original = invokeReply.getMockImplementation()!
  invokeReply.mockImplementation(async (command,args) => {
    if(command === 'example_library_folder') return (args as {path:string}).path
    if(command === 'example_library_scan') return { entries:[],warnings:[],warning_count:0,skipped_links:0,cancelled:false,limited:false }
    if(command === 'example_window') return false
    return original(command,args)
  })
  const originalSet = Storage.prototype.setItem
  let fail=true
  vi.spyOn(Storage.prototype,'setItem').mockImplementation(function(this:Storage,name,value) {
    if(name===folderKey && fail) throw Error('write blocked')
    originalSet.call(this,name,value)
  })
  await mount()
  const element = await openExampleLibrary(signal)
  const dialog = within(element)
  const click = (name: string) => clickLibraryButton(element, name, signal)
  openReply.mockResolvedValueOnce('/probe-folder')
  await click('Add Folder…')
  await dialog.findByText(/Could not save folder preferences.*write blocked/)
  await waitFor(()=>expect(invoke).toHaveBeenCalledWith('example_library_scan',expect.objectContaining({path:'/probe-folder'})))
  await click('Rename Library')
  fireEvent.change(dialog.getByLabelText('Display name'),{target:{value:'Probe renamed'}})
  await click('Apply')
  expect(await dialog.findByText(/Could not save folder preferences.*write blocked/)).toBeTruthy()
  expect(localStorage.getItem(folderKey)).toBeNull()
  fail=false
  await click('Remove Folder')
  await waitFor(()=>expect(dialog.queryByText(/Could not save folder preferences/)).toBeNull())
  expect(localStorage.getItem(folderKey)).toBe('[]')
})
