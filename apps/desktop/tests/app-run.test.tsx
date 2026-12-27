import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { confirm, message, open, save } from '@tauri-apps/plugin-dialog'
import { emitTo } from '@tauri-apps/api/event'
import type { ComponentProps } from 'react'
import type { Identity, Snapshot, Version } from '../src/example/model'
import { allWorkflowSteps } from '../src/workflow'
import type { WorkflowDraft } from '../src/templateDraft'
import App from '../src/App'
import { I18nProvider } from '../src/i18n/I18nProvider'
import type ResultChart from '../src/ResultChart'
import ChartPanelView from '../src/ChartPanelView'
import { addChartPanel, addBackgroundChartPanel, chartPanelToSavedChart } from '../src/chartPanels'
import type { RunMetadataDto } from '../src/workflow'
import type { BackgroundChartSeries, BackgroundOutputData } from '../src/backgroundChartData'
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
const mainClose = vi.hoisted(() => ({ handler: null as null | ((event: { preventDefault: () => void }) => Promise<void>), destroy: vi.fn(async () => {}) }))
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    setTheme: async () => {},
    destroy: mainClose.destroy,
    onCloseRequested: async (handler: NonNullable<typeof mainClose.handler>) => {
      mainClose.handler = handler
      return () => { if (mainClose.handler === handler) mainClose.handler = null }
    },
  }),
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

const { state, draft, backgroundDraft, metadata, deferred, tab, runButton, snapshot, runCalls, progressChannel, mount, selectLive, finish, previousRun, savedDraft } = createAppRunFixture()

// 10/11: the header entry stays and the docked reader gains its own;
// both open the same library, so tests name the entry they mean.
const exampleLibraryButtons = () =>
  screen.getAllByRole<HTMLButtonElement>('button', { name: /^Example Library(, Unsaved example)?$/ })
const exampleLibraryButton = () => exampleLibraryButtons().find(button => !button.closest('.ex-dock'))!
const readerLibraryButton = () => exampleLibraryButtons().find(button => button.closest('.ex-dock'))!

// 01/06/17: Auto Follow moved into Reading settings; open the menu first.
const autoFollowToggle = () => {
  if (!screen.queryByRole('checkbox', { name: 'Auto Follow' }))
    fireEvent.click(screen.getByRole('button', { name: 'Reading settings' }))
  return screen.getByRole<HTMLInputElement>('checkbox', { name: 'Auto Follow' })
}

async function openExampleLibrary() {
  const existing = screen.queryByRole('dialog', { name: 'Example Library' })
  if (existing) return within(existing)
  const button = exampleLibraryButton()
  await waitFor(() => expect(button.disabled).toBe(false))
  await act(async () => fireEvent.click(button))
  return within(await screen.findByRole('dialog', { name: 'Example Library' }))
}

const exampleActionLabels: Record<string, string> = {
  'Create Example': 'Create Example from Current Template',
  'Edit Example': 'Edit Example',
  'Save Example': 'Save Example…',
  'Show Example': 'Continue Reading',
  'Export HTML…': 'Export HTML…',
}

async function clickExampleAction(name: string) {
  const sideTab = name === 'Show Example' ? screen.queryByRole<HTMLButtonElement>('button', { name }) : null
  if (sideTab) {
    await act(async () => fireEvent.click(sideTab))
    return
  }
  const dialog = await openExampleLibrary()
  const button = dialog.getByRole<HTMLButtonElement>('button', { name: exampleActionLabels[name] })
  await waitFor(() => expect(button.disabled).toBe(false))
  await act(async () => fireEvent.click(button))
}

async function expectCurrentExample(title: string) {
  const dialog = await openExampleLibrary()
  const current = within(dialog.getByRole('region', { name: 'In Use' }))
  expect(current.getByText(new RegExp(title))).toBeTruthy()
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Close' })))
}

async function expectNoCurrentExample() {
  const dialog = await openExampleLibrary()
  expect(dialog.queryByRole('region', { name: 'In Use' })).toBeNull()
  expect(dialog.getByRole('button', { name: 'Create Example from Current Template' })).toBeTruthy()
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Close' })))
}

async function chooseExampleFile() {
  const dialog = await openExampleLibrary()
  const button = dialog.getByRole<HTMLButtonElement>('button', { name: 'Open Example File…' })
  await waitFor(() => expect(button.disabled).toBe(false))
  await act(async () => fireEvent.click(button))
}

test.each(['Simulation', 'Live'] as const)('Error Queue stays disabled for every instance through %s workflow cleanup', async mode => {
  state.currentDraft.tool_instances = [
    { id: 'powers-1', tool: 'powers', setup: {} },
    { id: 'powers-2', tool: 'powers', setup: {} },
    { id: 'scopes-1', tool: 'scopes', setup: {} },
    ...backgroundDraft(1).tool_instances,
    { id: 'wavegen-1', tool: 'wavegen', setup: {} },
  ]
  state.currentDraft.workflow.steps.unshift({ type: 'tool-action', id: 'status', target: 'powers-1', action: 'protection-status', arguments: {} })
  const existing = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    switch (command) {
      case 'get_tool_status': return ['powers', 'meters', 'scopes', 'wavegen'].map(tool_id => ({
        tool_id, executable_status: 'available', compatibility: 'compatible', path: `${tool_id}.exe`,
        source: 'configured', tool_version: '1.0', worker_schema_versions: [3], reason: null,
      }))
      case 'get_live_resources': return Object.fromEntries(state.currentDraft.tool_instances.map(({ id }) => [id, `${id}::SAVED`]))
      case 'get_live_resource_identities': return { 'scopes-1': { model_id: 'keysight-dsox4024a' }, 'wavegen-1': { model_id: 'keysight-33512b' } }
      case 'get_scopes_capabilities': return { analog_channels: 4, check_error_supported: true }
      case 'check_meters_error_queue_support': return undefined
      default: return existing(command, args)
    }
  })
  const buttons = () => screen.getAllByRole<HTMLButtonElement>('button', { name: 'Read & Drain Errors' })
  await mount()
  if (mode === 'Live') await selectLive()
  tab('Setup')
  await waitFor(() => expect(buttons().map(button => button.disabled)).toEqual([false, false, false, false, false]))
  tab('Workflow')
  fireEvent.click(runButton(mode))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  tab('Setup')
  expect(buttons().every(button => button.disabled)).toBe(true)
  await act(async () => progressChannel().onmessage({ type: 'progress-batch', run: metadata(50, 'running'), completed_step_ids: [] }))
  tab('Workflow')
  fireEvent.click(screen.getByRole('button', { name: 'Stop Workflow' }))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('request_global_workflow_stop', { runId: 50 }))
  tab('Setup')
  await act(async () => progressChannel().onmessage({ type: 'progress-batch', run: metadata(50, 'stopped'), completed_step_ids: [] }))
  expect(buttons().every(button => button.disabled)).toBe(true)
  buttons().forEach(button => fireEvent.click(button))
  expect(invoke).not.toHaveBeenCalledWith('read_and_drain_errors', expect.anything())
  await act(async () => state.run.resolve(metadata(50, 'stopped')))
  expect(buttons().every(button => !button.disabled)).toBe(true)
}, 15000)

test('Run summary distinguishes Electronic Load cleanup confirmation from no automatic OFF', async () => {
  await mount()
  tab('Workflow')
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  const result: RunMetadataDto = {
    ...metadata(51),
    wavegen_cleanup: [
      { instance: 'fg', output: 'CH1', off_confirmed: true, failure: null },
      { instance: 'fg', output: 'CH2', off_confirmed: false, failure: null },
      { instance: 'fg', output: 'Sync', off_confirmed: false, failure: 'No Sync response' },
    ],
    electronicload_cleanup: [
      { instance: 'load-1', off_confirmed: true, failure: null },
      { instance: 'load-2', off_confirmed: false, failure: null },
    ],
  }
  await act(async () => state.run.resolve(result))
  expect(screen.getByText(/fg · CH1 · OFF confirmed/)).toBeTruthy()
  expect(screen.getByText(/fg · CH2 · No automatic shutdown needed/)).toBeTruthy()
  expect(screen.getByText(/fg · Sync · OFF unconfirmed/)).toBeTruthy()
  expect(screen.getByText('load-1: Automatic Input OFF confirmed.')).toBeTruthy()
  expect(screen.getByText('load-2: Automatic Input OFF was not required.')).toBeTruthy()
})

test('locale changes preserve Template payload, active run, output data and Help settings', async () => {
  localStorage.removeItem('orchestrator-tool.theme')
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation((command, args) => command === 'export_last_run_pages'
    ? Promise.resolve(undefined) : original(command, args))
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('create_workflow_draft'))
  tab('Workflow')
  await waitFor(() => expect(runButton('Simulation').disabled).toBe(false))
  const expectProcessHints = (names: string[]) => {
    for (const name of names) {
      const description = screen.getByRole('button', { name }).getAttribute('title')?.split('\n')[1]
      expect(description).toBeTruthy()
      expect(description).not.toMatch(/^steps\.hint\./)
    }
  }
  expectProcessHints(['String Process', 'Byte Process', 'Array Process'])
  const before = await savedDraft()
  fireEvent.click(screen.getByRole('button', { name: 'Switch theme to Light' }))
  fireEvent.click(screen.getByRole('button', { name: 'Switch language to 繁體中文' }))
  expect(screen.getByText('已儲存範本。')).toBeTruthy()
  expectProcessHints(['字串處理 (String Process)', '位元組處理 (Byte Process)', '陣列處理 (Array Process)'])
  fireEvent.click(screen.getByRole('button', { name: '儲存範本' }))
  await waitFor(() => expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'save_workflow_template')).toHaveLength(2))
  const latest = vi.mocked(invoke).mock.calls.filter(([command]) => command === 'save_workflow_template').at(-1)!
  expect(JSON.parse((latest[1] as { templateJson: string }).templateJson)).toEqual(before)
  fireEvent.click(screen.getByRole('button', { name: '使用說明' }))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('open_help', { locale: 'zh-TW', theme: 'light' }))
  fireEvent.click(screen.getByRole('button', { name: /執行.*模擬/ }))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  fireEvent.click(screen.getByRole('button', { name: '切換語言為 English' }))
  expect(screen.getByRole('button', { name: 'Stop Workflow' })).toBeTruthy()
  expect(runCalls()).toHaveLength(1)
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'create_workflow_draft')).toHaveLength(1)
  await finish(7)
  tab('Output')
  await screen.findByTitle('10.6')
  fireEvent.click(screen.getByRole('button', { name: 'Export XLSX' }))
  await screen.findByText('Pages exported successfully.')
  fireEvent.click(screen.getByRole('button', { name: 'Switch language to 繁體中文' }))
  expect(screen.getByTitle('10.6')).toBeTruthy()
  expect(screen.getByRole('region', { name: '前景輸出' })).toBeTruthy()
  expect(screen.getByText('已成功匯出頁面。')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: '匯出 XLSX' }))
  await waitFor(() => expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'export_last_run_pages')).toHaveLength(2))
  const exports = vi.mocked(invoke).mock.calls.filter(([command]) => command === 'export_last_run_pages')
  expect(exports[0][1]).toEqual(exports[1][1])
  expect(localStorage.getItem('orchestrator-tool.theme')).toBe('light')
  localStorage.removeItem('orchestrator-tool.theme')
  expect(runCalls()).toHaveLength(1)
  localStorage.removeItem('orchestrator-tool.locale')
})

test('After the first run, Charts creation filters Page by Ground and labels each source', async () => {
  state.currentDraft = backgroundDraft(2)
  await mount()
  tab('Output')
  expect(screen.getByText('Run the Workflow to view its outputs.')).toBeTruthy()
  expect(screen.queryByRole('button', { name: '+ Add Chart' })).toBeNull()
  tab('Workflow')
  fireEvent.click(runButton('Simulation'))
  await finish(31)
  tab('Output')
  const charts = within(screen.getByRole('region', { name: 'Charts' }))
  const ground = charts.getByRole('combobox', { name: 'Ground' }) as HTMLSelectElement
  const page = charts.getByRole('combobox', { name: 'Page' }) as HTMLSelectElement
  expect(ground.value).toBe('foreground')
  expect([...page.options].map(option => option.textContent?.trim())).toEqual(['Results'])
  fireEvent.click(charts.getByRole('button', { name: '+ Add Chart' }))
  expect(JSON.parse(screen.getByTestId('chart-panels').textContent!)[0]).toMatchObject({
    page: 'Results', outputs: ['Voltage'],
  })

  fireEvent.change(ground, { target: { value: 'background' } })
  expect([...page.options].map(option => option.textContent?.trim())).toEqual(['background-1', 'background-2'])
  fireEvent.change(page, { target: { value: 'background:background-2' } })
  expect(page.value).toBe('background:background-2')
  fireEvent.click(charts.getByRole('button', { name: '+ Add Chart' }))
  const second = within(screen.getByRole('region', { name: 'Chart 2' }))
  expect(second.getByText('Data source').parentElement?.textContent).toContain('Background')
  expect(second.getByText('Source: background-2')).toBeTruthy()
  expect(JSON.parse(screen.getByTestId('chart-panels').textContent!)[1]).toMatchObject({
    source: { background_id: 'background-2' },
  })

  fireEvent.change(ground, { target: { value: 'foreground' } })
  expect(page.value).toBe('page:Results')
  expect(charts.getByText('Charts: 2 / 8')).toBeTruthy()
})

test('Charts disable Add Chart when the chosen Ground has no sources', async () => {
  await mount()
  fireEvent.click(runButton('Simulation'))
  await finish(32)
  tab('Output')
  const charts = within(screen.getByRole('region', { name: 'Charts' }))
  fireEvent.change(charts.getByRole('combobox', { name: 'Ground' }), { target: { value: 'background' } })
  const page = charts.getByRole('combobox', { name: 'Page' }) as HTMLSelectElement
  expect(page.disabled).toBe(true)
  expect((charts.getByRole('button', { name: '+ Add Chart' }) as HTMLButtonElement).disabled).toBe(true)
  expect(screen.queryByRole('region', { name: 'Live Monitors' })).toBeNull()
})

test('Run preserves eight saved Background Charts without adding a Foreground Chart', async () => {
  const count = 8
  state.currentDraft = backgroundDraft(1)
  let panels = addBackgroundChartPanel([], 'background-1')
  for (let i = 1; i < count; i++) panels = addBackgroundChartPanel(panels, 'background-1')
  state.currentDraft.output_views = { charts: panels.map(chartPanelToSavedChart) }
  await mount()
  vi.mocked(open).mockResolvedValue('template.json')
  fireEvent.click(screen.getByRole('button', { name: 'Open Template' }))
  await screen.findByText('Template loaded.')
  fireEvent.click(runButton('Simulation'))
  await finish(21)
  tab('Output')
  const option = screen.getByLabelText('Save charts with template') as HTMLInputElement
  expect(option.checked).toBe(true)
  fireEvent.click(option)
  await waitFor(() => expect(JSON.parse(screen.getByTestId('chart-panels').textContent!)).toHaveLength(count))
  fireEvent.click(option)
  const saved = await savedDraft()
  expect(saved.output_views?.charts).toHaveLength(count)
  expect(saved.backgrounds).toEqual(state.currentDraft.backgrounds)
  expect(saved.output_views?.charts.filter(chart => chart.source)).toHaveLength(count)
})

test('Last Run Charts survive binding removal, recover from invalid validation and never recreate Draft bindings', async () => {
  state.currentDraft = backgroundDraft(2)
  await mount()
  fireEvent.click(runButton('Simulation'))
  await finish(22)
  tab('Output')
  fireEvent.change(screen.getByRole('combobox', { name: 'Ground' }), { target: { value: 'background' } })
  fireEvent.click(screen.getByRole('button', { name: '+ Add Chart' }))
  const chart = () => screen.getByRole('region', { name: 'Chart 1' })
  const openSource = () => {
    fireEvent.click(within(chart()).getByRole('button', { name: 'Source settings' }))
    return within(screen.getByRole('dialog', { name: 'Source settings' }))
  }
  let source = openSource()
  expect(source.getByText('Source: background-1')).toBeTruthy()
  expect(source.queryByRole('combobox', { name: 'Background' })).toBeNull()
  expect(source.getByLabelText('Capture Dataset')).toBeTruthy()
  expect(source.getByLabelText('X-axis data')).toBeTruthy()
  // A close event queued during StrictMode's effect cleanup must not dismiss a reopened dialog.
  const sourceDialog = screen.getByRole('dialog', { name: 'Source settings' }) as HTMLDialogElement
  expect(sourceDialog.open).toBe(true)
  fireEvent(sourceDialog, new Event('close'))
  expect(screen.getByRole('dialog', { name: 'Source settings' })).toBe(sourceDialog)
  const axis = () => source.getByLabelText('X-axis data') as HTMLSelectElement
  const closeSource = () => fireEvent.click(source.getByRole('button', { name: 'Close' }))
  await within(chart()).findByRole('img', { name: 'line chart' })
  fireEvent.click(screen.getByLabelText('Save charts with template'))
  fireEvent.change(axis(), { target: { value: 'timestamp' } })
  closeSource()
  let saved = await savedDraft()
  expect(saved.output_views?.charts[0].source?.x_axis).toBe('timestamp')
  expect(saved.backgrounds).toEqual(state.currentDraft.backgrounds)
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, on$/ }))
  fireEvent.keyDown(screen.getByRole('tabpanel', { name: 'Workflow' }), { key: 'Delete' })
  tab('Setup')
  const expandFirst = screen.queryByRole('button', { name: 'Expand meters-1' })
  if (expandFirst) fireEvent.click(expandFirst)
  const binding = (id: string) => within(screen.getByRole('button', { name: `Collapse ${id}` }).closest('fieldset')!)
    .getByLabelText('Enable Background Streaming') as HTMLInputElement
  fireEvent.click(within(screen.getByRole('button', { name: 'Collapse meters-1' }).closest('fieldset')!)
    .getByRole('button', { name: 'Expand Background Streaming' }))
  fireEvent.click(binding('meters-1'))
  tab('Output')
  source = openSource()
  expect(source.getByRole('alert').textContent).toContain('no longer available')
  const reassign = source.getByLabelText('Reassign source') as HTMLSelectElement
  expect([...reassign.options].map(option => option.value)).toContain('background-2')
  fireEvent.change(axis(), { target: { value: 'index' } })
  expect(axis().value).toBe('index')
  closeSource()
  await within(chart()).findByRole('img', { name: 'line chart' })
  const writes = () => vi.mocked(invoke).mock.calls.filter(([command]) => command === 'save_workflow_template').length
  const before = writes()
  tab('Workflow')
  state.run = deferred<RunMetadataDto>()
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(2))
  const error = 'worker exited unexpectedly'
  act(() => progressChannel().onmessage({ type: 'progress-batch', run: { ...metadata(23, 'failed'), error }, completed_step_ids: [] }))
  await act(async () => state.run.reject(error))
  expect(screen.getAllByText('Run failed')).toHaveLength(1)
  const validations = () => vi.mocked(invoke).mock.calls.filter(([command]) => command === 'validate_workflow_draft').length
  const beforeValidation = validations()
  fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
  await screen.findByText(/Validation failed: Chart 1 references Background background-1/)
  expect(screen.queryByText('Run failed')).toBeNull()
  expect(validations()).toBe(beforeValidation)
  expect((screen.getByRole('button', { name: 'Validate' }) as HTMLButtonElement).disabled).toBe(false)
  expect(runButton('Simulation').disabled).toBe(false)
  fireEvent.click(screen.getByRole('button', { name: 'Save Template' }))
  await screen.findByText(/Template I\/O failed: .*Chart 1 references Background background-1/)
  expect(writes()).toBe(before)
  tab('Output')
  fireEvent.click(screen.getByLabelText('Save charts with template'))
  saved = await savedDraft()
  expect(saved.output_views).toBeUndefined()
  expect(saved.backgrounds).toEqual([state.currentDraft.backgrounds![1]])
  tab('Setup')
  const expandSecond = screen.queryByRole('button', { name: 'Expand meters-2' })
  if (expandSecond) fireEvent.click(expandSecond)
  fireEvent.click(binding('meters-2'))
  fireEvent.click(binding('meters-2'))
  tab('Output')
  source = openSource()
  fireEvent.change(axis(), { target: { value: 'elapsed' } })
  closeSource()
  fireEvent.click(screen.getByLabelText('Save charts with template'))
  tab('Workflow')
  fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
  await screen.findByText('Valid')
  expect(screen.queryByText(/Validation failed:/)).toBeNull()
  expect(runButton('Simulation').disabled).toBe(false)
  saved = await savedDraft()
  expect(saved.backgrounds).toEqual([{ id: 'background-1', tool_instance_id: 'meters-2', live_monitor: false, limit_count: 1000 }])
  expect(saved.output_views?.charts[0].source?.x_axis).toBe('elapsed')
  expect(runCalls()).toHaveLength(2)
})

test('invalid Background Chart can be reassigned to a source in both Draft and Last Run', async () => {
  state.currentDraft = backgroundDraft(2)
  await mount()
  fireEvent.click(runButton('Simulation'))
  await finish(22)
  tab('Output')
  fireEvent.change(screen.getByRole('combobox', { name: 'Ground' }), { target: { value: 'background' } })
  fireEvent.click(screen.getByRole('button', { name: '+ Add Chart' }))
  tab('Setup')
  const expandFirst = screen.queryByRole('button', { name: 'Expand meters-1' })
  if (expandFirst) fireEvent.click(expandFirst)
  const first = screen.getByRole('button', { name: 'Collapse meters-1' }).closest('fieldset')!
  fireEvent.click(within(first).getByRole('button', { name: 'Expand Background Streaming' }))
  fireEvent.click(within(first).getByLabelText('Enable Background Streaming'))
  tab('Output')
  const chart = within(screen.getByRole('region', { name: 'Chart 1' }))
  fireEvent.click(chart.getByRole('button', { name: 'Source settings' }))
  const dialog = within(screen.getByRole('dialog', { name: 'Source settings' }))
  const reassign = dialog.getByLabelText('Reassign source') as HTMLSelectElement
  expect([...reassign.options].map(option => option.value)).toContain('background-2')
  fireEvent.change(reassign, { target: { value: 'background-2' } })
  expect(dialog.getByText('Source: background-2')).toBeTruthy()
  expect(JSON.parse(screen.getByTestId('chart-panels').textContent!)[0].source.background_id).toBe('background-2')
  expect(dialog.queryByLabelText('Reassign source')).toBeNull()
  expect(dialog.getByLabelText('Capture Dataset')).toBeTruthy()
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
})

test.each([false, true])('overlapping chart PNG exports keep application actions busy until every export settles (Example: %s)', async withExample => {
  state.currentDraft = backgroundDraft(1)
  let exampleSnapshot: Snapshot = { version: { session: 0, revision: 0 }, template: null, draft: null, saved: true, warnings: [] }
  if (withExample) {
    vi.stubGlobal('__TAURI_INTERNALS__', {})
    vi.mocked(emitTo).mockResolvedValue(undefined)
    const chart = chartPanelToSavedChart(addBackgroundChartPanel([], 'background-1')[0])
    state.currentDraft.output_views = { charts: [{ ...chart, id: 'chart-a' }, { ...chart, id: 'chart-b' }] }
  }
  const series = deferred<BackgroundChartSeries>()
  const original = vi.mocked(invoke).getMockImplementation()!
  const first = deferred<void>()
  const second = deferred<void>()
  const writes = () => vi.mocked(invoke).mock.calls.filter(([command]) => command === 'save_chart_png')
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (withExample) {
      if (command === 'example_snapshot') return exampleSnapshot
      if (command === 'example_references' || command === 'example_window') return false
      if (command === 'example_change') {
        expect((args as { change: { action: string } }).change.action).toBe('open')
        exampleSnapshot = { version: { session: 1, revision: 1 }, template: JSON.stringify(state.currentDraft), saved: true, warnings: [],
          draft: { manifest: { id: 'demo', title: 'Demo', category: '', description: '', language: 'en', tags: [], difficulty: 'beginner' },
            files: {}, document: JSON.stringify({ version: 1, identities: exampleIdentities(state.currentDraft), components: [] }) } }
        return exampleSnapshot
      }
    }
    if (command === 'get_background_chart_series') return series.promise
    if (command === 'save_chart_png') {
      return (args as { destinationPath: string }).destinationPath === 'first.png' ? first.promise : second.promise
    }
    return original(command, args)
  })
  await mount()
  if (withExample) {
    vi.mocked(open).mockResolvedValue('demo.example')
    await waitFor(() => expect(exampleLibraryButton().disabled).toBe(false))
    await chooseExampleFile()
    await expectCurrentExample('Demo')
  }
  fireEvent.click(runButton('Simulation'))
  await finish(23)
  tab('Output')
  if (!withExample) {
    fireEvent.change(screen.getByRole('combobox', { name: 'Ground' }), { target: { value: 'background' } })
    for (let i = 0; i < 2; i++) fireEvent.click(screen.getByRole('button', { name: '+ Add Chart' }))
  }
  const stepId = exampleIdentities(state.currentDraft).find(identity => identity.kind === 'step')!.id
  const toolId = exampleIdentities(state.currentDraft).find(identity => identity.kind === 'tool')!.id
  const locate = async (kind: 'step' | 'tool' | 'chart', id: string) => {
    await act(async () => exampleEvents.get('example-locate')!({ payload: { version: exampleSnapshot.version, target: { kind, id } } }))
  }
  const expectLocateBlocked = async () => {
    if (!withExample) return
    await locate('step', stepId)
    await locate('tool', toolId)
    await locate('chart', 'chart-a')
    expect(screen.getByRole('tab', { name: 'Output' }).getAttribute('aria-selected')).toBe('true')
    expect(screen.queryByRole('dialog', { name: 'Chart Settings' })).toBeNull()
  }
  const chart = (n: number) => within(screen.getByRole('region', { name: `Chart ${n}` }))
  const exportButton = (n: number) => chart(n).getByRole<HTMLButtonElement>('button', { name: 'Export PNG' })
  for (const n of [1, 2]) await chart(n).findByRole('img', { name: 'line chart' })
  const queries = () => vi.mocked(invoke).mock.calls.filter(([command]) => command === 'get_background_chart_series')
  // The backend reply is held until both visible charts have requested data.
  await waitFor(() => expect(queries()).toHaveLength(2))
  for (const n of [1, 2]) expect(exportButton(n).disabled).toBe(true)
  await act(async () => {
    const [command, args] = queries()[0]
    series.resolve(await original(command, args) as BackgroundChartSeries)
  })
  await waitFor(() => {
    for (const n of [1, 2]) expect(exportButton(n).disabled).toBe(false)
  })
  const firstPicker = deferred<string | null>()
  vi.mocked(save).mockReturnValueOnce(firstPicker.promise).mockResolvedValueOnce('second.png')
  fireEvent.click(exportButton(1))
  await expectLocateBlocked()
  expect(chart(1).getByRole('img', { name: 'line chart' })).toBeTruthy()
  await act(async () => firstPicker.resolve('first.png'))
  await waitFor(() => expect(writes()).toHaveLength(1))
  fireEvent.click(exportButton(2))
  await waitFor(() => expect(writes()).toHaveLength(2))
  expect(writes().map(([, args]) => (args as { destinationPath: string }).destinationPath)).toEqual(['first.png', 'second.png'])
  const expectBusy = (busy: boolean) => {
    expect((screen.getByRole('button', { name: 'New Template' }) as HTMLButtonElement).disabled).toBe(busy)
    expect((screen.getByRole('button', { name: 'Save Template' }) as HTMLButtonElement).disabled).toBe(busy)
    expect((screen.getByRole('tab', { name: 'Workflow' }) as HTMLButtonElement).disabled).toBe(busy)
  }
  expectBusy(true)
  await expectLocateBlocked()
  if (withExample) {
    // Editing and reading the in-use Example stay available during the
    // export; saving, exporting and replacing it do not.
    const dialog = await openExampleLibrary()
    const current = within(dialog.getByRole('region', { name: 'In Use' }))
    expect(current.getByRole<HTMLButtonElement>('button', { name: 'Continue Reading' }).disabled).toBe(false)
    expect(current.getByRole<HTMLButtonElement>('button', { name: 'Edit Example' }).disabled).toBe(false)
    expect(current.getByRole<HTMLButtonElement>('button', { name: 'Save Example…' }).disabled).toBe(true)
    expect(current.getByRole<HTMLButtonElement>('button', { name: 'Export HTML…' }).disabled).toBe(true)
    expect(dialog.getByRole<HTMLButtonElement>('button', { name: 'Open Example File…' }).disabled).toBe(true)
    await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Close' })))
    expect(document.activeElement).toBe(exampleLibraryButton())
  }
  await act(async () => first.resolve())
  await chart(1).findByText('Chart image saved successfully.')
  expectBusy(true)
  await expectLocateBlocked()
  expect(exportButton(2).disabled).toBe(true)
  await act(async () => second.reject(new Error('Disk full')))
  await chart(2).findByText(/Could not save chart image: .*Disk full/)
  expectBusy(false)
  const cancelled = deferred<string | null>()
  vi.mocked(save).mockReturnValueOnce(cancelled.promise)
  fireEvent.click(exportButton(2))
  expectBusy(true)
  await expectLocateBlocked()
  await act(async () => cancelled.resolve(null))
  expectBusy(false)
  expect(save).toHaveBeenCalledTimes(3)
  expect(writes()).toHaveLength(2)
  if (withExample) {
    await locate('step', stepId)
    expect(screen.getByRole('tab', { name: 'Workflow' }).getAttribute('aria-selected')).toBe('true')
  }
})

test('Unlimited foreground Meters Simulation starts directly without a sample limit', async () => {
  state.currentDraft = {
    ...structuredClone(draft),
    tool_instances: [{ id: 'meters-1', tool: 'meters', setup: {
      measurement: 'voltage-dc', range_mode: 'auto', manual_range: null, nplc: 1,
      auto_zero: 'on', dcv_input_impedance: null, current_terminal: null, trigger_mode: 'software',
    } }],
    workflow: { ...structuredClone(draft.workflow), steps: [{
      type: 'while', id: 'loop', max_iterations: null,
      left: { source: 'literal', value: true }, operator: 'equal',
      right: { source: 'literal', value: true },
      steps: [{ type: 'tool-action', id: 'measure', target: 'meters-1', action: 'measure', arguments: {} }],
    }] },
  }
  await mount()
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  expect(runCalls()[0][0]).toBe('run_workflow_simulation')
  expect(runCalls()[0][1]).not.toHaveProperty('simulationSamples')
  expect(JSON.parse((runCalls()[0][1] as { templateJson: string }).templateJson)).toMatchObject(state.currentDraft)
  expect(screen.queryByRole('dialog', { name: 'Meters Simulation samples' })).toBeNull()
  await finish(20)
  await waitFor(() => expect(runButton('Simulation').disabled).toBe(false))
}, 15000)

async function mountBackgroundOnlyOutput() {
  state.currentDraft = backgroundDraft(1)
  state.currentDraft.name = 'Background-only'
  state.currentDraft.workflow.steps = state.currentDraft.workflow.steps.slice(0, 1)
  const captures = ['capture-1', 'capture-2']
  let monitorSamples = 0
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    const result = await original(command, args)
    if (command === 'get_background_output') {
      const output = result as BackgroundOutputData
      // Capture has stopped, while the Worker continues sending Monitor samples.
      return { ...output, datasets: captures.map(id => ({ ...output.datasets[0], id })),
        workers: [{ ...output.workers[0], state: 'on', stream_state: 'running' }],
        monitor: Array.from({ length: ++monitorSamples }, (_, i) => ({ timestamp_utc: '2026-10-28T00:00:00Z',
          elapsed_s: i, captured: i + 1, value: i, unit: 'V' })) }
    }
    if (command === 'get_background_chart_series' && (args as { query: { raw: boolean } }).query.raw) {
      return { ...result as BackgroundChartSeries, returned_count: 0, sampled: false, raw_limit_exceeded: true, points: [] }
    }
    return result
  })
  await mount()
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  act(() => progressChannel().onmessage({ type: 'progress-batch', run: { ...metadata(20, 'running'), pages: [] }, completed_step_ids: [] }))
  tab('Output')
  const chart = (n: number) => within(currentCharts().getByRole('region', { name: `Chart ${n}` }))
  const openSource = (n: number) => {
    fireEvent.click(chart(n).getByRole('button', { name: 'Source settings' }))
    return within(screen.getByRole('dialog', { name: 'Source settings' }))
  }
  const dataset = (dialog: ReturnType<typeof within>) => dialog.getByLabelText('Capture Dataset') as HTMLSelectElement
  const closeSource = (dialog: ReturnType<typeof within>) => fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
  const currentCharts = () => within(screen.getByRole('region', { name: 'Charts' }))
  const addChart = () => fireEvent.click(currentCharts().getByRole('button', { name: '+ Add Chart' }))
  return { captures, currentCharts, addChart, chart, openSource, dataset, closeSource }
}

test('Background-only Output keeps dataset selections independent across updates and tabs', async () => {
  const { captures, addChart, chart, openSource, dataset, closeSource } = await mountBackgroundOnlyOutput()
  addChart()
  addChart()
  let source = openSource(1)
  expect(source.getByText('Source: background-1')).toBeTruthy()
  expect(source.queryByRole('combobox', { name: 'Background' })).toBeNull()
  await waitFor(() => expect(dataset(source).value).toBe('capture-2'))
  fireEvent.change(dataset(source), { target: { value: 'capture-1' } })
  closeSource(source)
  source = openSource(2)
  expect(dataset(source).value).toBe('capture-2')
  closeSource(source)
  const summary = await chart(1).findByRole('region', { name: 'Data summary' })
  expect(within(summary).getByText('Total samples')).toBeTruthy()
  expect(within(summary).getByText('In range')).toBeTruthy()
  expect(within(summary).getByText('Plotted')).toBeTruthy()
  captures.push('capture-3')
  source = openSource(1)
  await source.findByRole('option', { name: /capture-3/ })
  expect(dataset(source).value).toBe('capture-1')
  closeSource(source)
  source = openSource(2)
  expect(dataset(source).value).toBe('capture-2')
  closeSource(source)
  tab('Workflow'); tab('Output')
  source = openSource(1)
  await waitFor(() => expect(dataset(source).value).toBe('capture-1'))
  closeSource(source)
  source = openSource(2)
  expect(dataset(source).value).toBe('capture-2')
  closeSource(source)
  addChart()
  source = openSource(3)
  await waitFor(() => expect(dataset(source).value).toBe('capture-3'))
  closeSource(source)
})

test('Background-only Output keeps Monitor separate and enforces the shared eight-chart limit', async () => {
  const { captures, currentCharts, addChart, openSource, dataset, closeSource } = await mountBackgroundOnlyOutput()
  const output = await screen.findByRole('region', { name: 'Background Output' })
  const charts = screen.getByRole('region', { name: 'Charts' })
  const currentMonitors = () => within(screen.getByRole('region', { name: 'Live Monitors' }))
  const monitor = currentMonitors().getByRole('region', { name: 'Live Monitor: background-1' })
  expect(within(monitor).getByRole('region', { name: 'Monitor info' })).toBeTruthy()
  expect(within(charts).queryByRole('region', { name: 'Live Monitor: background-1' })).toBeNull()
  expect(screen.getByRole('region', { name: 'Foreground Output' })).toBeTruthy()
  await within(output).findByText(/More than 300,000 samples/)
  expect((within(output).getByLabelText('Samples per XLSX file') as HTMLInputElement).value).toBe('300000')
  expect((within(output).getByRole('button', { name: 'Export XLSX' }) as HTMLButtonElement).disabled).toBe(true)
  for (let i = 0; i < 7; i++) addChart()
  captures.push('capture-3')
  const firstSource = openSource(1)
  await firstSource.findByRole('option', { name: /capture-3/ })
  closeSource(firstSource)
  addChart()
  expect(currentCharts().getByText('Charts: 8 / 8')).toBeTruthy()
  expect((currentCharts().getByRole('button', { name: '+ Add Chart' }) as HTMLButtonElement).disabled).toBe(true)
  const eighthSource = openSource(8)
  await waitFor(() => expect(dataset(eighthSource).value).toBe('capture-3'))
  closeSource(eighthSource)
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'get_background_output').every(([,args]) => (args as {limit:number}).limit <= 100)).toBe(true)
  fireEvent.click(screen.getByRole('button', { name: 'Collapse Charts' }))
  expect(screen.queryByRole('button', { name: '+ Add Chart' })).toBeNull()
  expect(currentMonitors().getByRole('region', { name: 'Live Monitor: background-1' })).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Expand Charts' }))
  expect(currentCharts().getByText('Charts: 8 / 8')).toBeTruthy()
})

test('Background-only Output gates export and reloads chart data for the next run', async () => {
  const { captures, addChart, chart, openSource, dataset, closeSource } = await mountBackgroundOnlyOutput()
  const backgroundOutput = within(await screen.findByRole('region', { name: 'Background Output' }))
  const exportXlsx = () => backgroundOutput.getByRole<HTMLButtonElement>('button', { name: 'Export XLSX' })
  expect(exportXlsx().disabled).toBe(true)
  addChart()
  addChart()
  await act(async () => state.run.resolve({ ...metadata(20), pages: [] }))
  await waitFor(() => expect(exportXlsx().disabled).toBe(false))
  fireEvent.click(chart(1).getByRole('button', { name: 'Settings' }))
  fireEvent.click(screen.getByLabelText('Show All Raw Data'))
  fireEvent.click(screen.getByRole('button', { name: 'Apply' }))
  await chart(1).findByText(/Show All Raw Data supports at most 25,000/)
  expect(within(chart(1).getByRole('region', { name: 'Data summary' })).getByText('Plotted')).toBeTruthy()
  expect(chart(1).getByRole('img').textContent).toBe('0 displayed samples')
  expect((chart(1).getByRole('button', { name: 'Export PNG' }) as HTMLButtonElement).disabled).toBe(true)
  await waitFor(() => expect(chart(2).getByRole<HTMLButtonElement>('button', { name: 'Export PNG' }).disabled).toBe(false))
  fireEvent.click(chart(2).getByRole('button', { name: 'Settings' }))
  fireEvent.change(screen.getByLabelText('Chart type'), { target: { value: 'column' } })
  fireEvent.click(screen.getByRole('button', { name: 'Apply' }))
  await chart(2).findByRole('img', { name: 'column chart' })
  const previousSource = openSource(1)
  await waitFor(() => expect(dataset(previousSource).value).toBe('capture-2'))
  fireEvent.change(dataset(previousSource), { target: { value: 'capture-1' } })
  expect(dataset(previousSource).value).toBe('capture-1')
  closeSource(previousSource)
  // A new run selects its own latest Dataset despite the previous manual selection.
  captures.splice(0, captures.length, 'next-run-capture')
  state.run = deferred<RunMetadataDto>()
  tab('Workflow')
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(2))
  act(() => progressChannel().onmessage({ type: 'progress-batch', run: { ...metadata(21, 'running'), pages: [] }, completed_step_ids: [] }))
  tab('Output')
  await chart(2).findByText(/Waiting for run to finish/)
  expect(chart(2).queryByRole('img')).toBeNull()
  expect(vi.mocked(invoke).mock.calls.some(([command, args]) => command === 'get_background_chart_series'
    && (args as { runId: number; query: { chart_type: string } }).runId === 21
    && (args as { query: { chart_type: string } }).query.chart_type === 'column')).toBe(false)
  await act(async () => state.run.resolve({ ...metadata(21), pages: [] }))
  await chart(2).findByRole('img', { name: 'column chart' })
  const source = openSource(1)
  await waitFor(() => expect(dataset(source).value).toBe('next-run-capture'))
  expect(source.queryByRole('option', { name: /capture-1/ })).toBeNull()
  closeSource(source)
})

test.each(['Simulation', 'Live'])('%s uses one run entry, locks editing and snapshots options for Last Run', async mode => {
  await mount()
  if (mode === 'Live') await selectLive()
  fireEvent.click(screen.getByRole('button', { name: 'Chart Options' }))
  fireEvent.click(screen.getByLabelText('Preserve Significant Changes'))
  const threshold = screen.getByLabelText('Change Threshold (%)')
  fireEvent.change(threshold, { target: { value: '0' } })
  expect(runButton(mode).disabled).toBe(true)
  expect(screen.getByRole('spinbutton', { name: 'Change Threshold (%)',
    description: /greater than zero.*Change Threshold must be a finite number greater than zero/ })).toBe(threshold)
  expect(threshold.getAttribute('aria-invalid')).toBe('true')
  fireEvent.change(threshold, { target: { value: '12' } })
  expect(screen.getByRole('spinbutton', { name: 'Change Threshold (%)',
    description: /greater than zero/ })).toBe(threshold)
  expect(threshold.getAttribute('aria-invalid')).toBeNull()
  expect(screen.queryByText('Change Threshold must be a finite number greater than zero.')).toBeNull()
  fireEvent.click(screen.getByLabelText('Fit Data'))
  fireEvent.click(screen.getByRole('button', { name: 'CSV Export' }))
  fireEvent.click(screen.getByLabelText('Stream CSV during run'))
  fireEvent.click(runButton(mode))
  fireEvent.click(runButton(mode))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  expect(runCalls()[0][0]).toBe(mode === 'Live' ? 'run_workflow_live' : 'run_workflow_simulation')
  expect(runCalls()[0][1]).toMatchObject({ templateJson: JSON.stringify(draft),
    streamCsv: { output_folder: null, page: 'Results', all_pages: false }, scopesOutputFolder: null })
  for (const button of within(screen.getByLabelText('Desktop Execution Mode')).getAllByRole('button')) {
    expect((button as HTMLButtonElement).disabled).toBe(true)
  }
  expect((screen.getByRole('button', { name: 'Validate' }) as HTMLButtonElement).disabled).toBe(true)
  const channel = progressChannel()
  if (mode === 'Simulation') {
    tab('Output')
    expect(snapshot()).toEqual({ runId: null, sampling: { enabled: true, thresholdPercent: 12, showMarkers: false }, fitData: true })
    tab('Workflow')
  }
  act(() => channel.onmessage({ type: 'progress-batch', run: metadata(8, 'running'), completed_step_ids: ['out'] }))
  await screen.findByText('Message from run 8')
  tab('Output')
  expect(snapshot().runId).toBe(8)
  await finish(8)
  tab('Workflow')
  fireEvent.change(screen.getByLabelText('Change Threshold (%)'), { target: { value: '25' } })
  fireEvent.click(screen.getByLabelText('Fit Data'))
  tab('Output')
  expect(snapshot()).toEqual({ runId: 8, sampling: { enabled: true, thresholdPercent: 12, showMarkers: false }, fitData: true })
  // An old channel cannot overwrite the next run's metadata or messages.
  tab('Workflow')
  state.run = deferred<RunMetadataDto>()
  fireEvent.click(runButton(mode))
  await waitFor(() => expect(runCalls()).toHaveLength(2))
  act(() => progressChannel().onmessage({ type: 'progress-batch', run: metadata(9, 'running'), completed_step_ids: [] }))
  act(() => channel.onmessage({ type: 'progress-batch', run: metadata(8, 'running'), completed_step_ids: [] }))
  await screen.findByText('Message from run 9')
  expect(screen.queryByText('Message from run 8')).toBeNull()
  tab('Output')
  expect(snapshot().runId).toBe(9)
  await finish(9)
})

test('Live cancellation and backend preflight rejection preserve the previous Last Run', async () => {
  await previousRun()
  await selectLive()
  vi.mocked(confirm).mockResolvedValueOnce(false)
  fireEvent.click(runButton('Live'))
  await waitFor(() => expect(runButton('Live').disabled).toBe(false))
  expect(runCalls()).toHaveLength(1)
  expect(screen.getByText('Message from run 7')).toBeTruthy()
  fireEvent.click(runButton('Live'))
  await waitFor(() => expect(runCalls()).toHaveLength(2))
  tab('Output')
  expect(snapshot().runId).toBe(7)
  await act(async () => state.run.reject('Live Preflight failed: CH3 unsupported'))
  expect(snapshot().runId).toBe(7)
  tab('Workflow')
  expect(screen.getByText('Live Preflight failed: CH3 unsupported')).toBeTruthy()
  expect(screen.queryByText('Run failed')).toBeNull()
  expect(screen.getByText('Message from run 7')).toBeTruthy()
  expect(runButton('Live').disabled).toBe(true)
})

test('Simulation dismisses stale Summary failures while preserving Last Run and showing new failures', async () => {
  const mode = 'Simulation' as const
  state.currentDraft = backgroundDraft(1)
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'get_live_resources'
    ? { 'meters-1': 'USB::METER' } : original(command, args))
  await previousRun()
  const error = 'worker exited unexpectedly'
  let runId = 7
  const fail = async (reject = false) => {
    state.run = deferred<RunMetadataDto>()
    await waitFor(() => expect(runButton(mode).disabled).toBe(false))
    runId++
    fireEvent.click(runButton(mode))
    await waitFor(() => expect(runCalls()).toHaveLength(runId - 6))
    const failed = { ...metadata(runId, 'failed'), error }
    const onProgress = progressChannel().onmessage
    act(() => onProgress({ type: 'progress-batch', run: failed, completed_step_ids: [] }))
    await act(async () => reject ? state.run.reject(error) : state.run.resolve(failed))
    expect(screen.getAllByText('Run failed')).toHaveLength(1)
    expect(screen.getByText(error)).toBeTruthy()
    expect(screen.getByText('Technical details')).toBeTruthy()
    return onProgress
  }
  const preserved = async () => {
    tab('Output')
    expect(snapshot().runId).toBe(runId)
    expect(screen.getByText(error)).toBeTruthy()
    expect(screen.getByText('Run failed')).toBeTruthy()
    expect((screen.getByRole('button', { name: 'Export Partial XLSX' }) as HTMLButtonElement).disabled).toBe(false)
    await screen.findByTitle('10.6')
    await screen.findByText(/capture-1/)
    tab('Workflow')
    expect(screen.getByText(`Message from run ${runId}`)).toBeTruthy()
  }
  let lateProgress = await fail()
  await preserved()
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, out$/ }))
  tab('Setup')
  const expand = screen.queryByRole('button', { name: 'Expand meters-1' })
  if (expand) fireEvent.click(expand)
  fireEvent.change(screen.getByLabelText(/Display Name \(optional\)/), { target: { value: 'Meter' } })
  tab('Workflow')
  fireEvent.click(screen.getByRole('button', { name: 'Chart Options' }))
  fireEvent.click(screen.getByLabelText('Fit Data'))
  expect(screen.getAllByText('Run failed')).toHaveLength(1)
  // Step edits, Tool Setup and Background Setup each invalidate the Summary feedback.
  for (const field of ['Value', 'NPLC', 'Trigger Count']) {
    if (field !== 'Value') {
      tab('Setup')
      const expand = screen.queryByRole('button', { name: 'Expand meters-1' })
      if (expand) fireEvent.click(expand)
    }
    fireEvent.change(screen.getByLabelText(field), { target: { value: field === 'Value' ? '12' : '10' } })
    tab('Workflow')
    expect(screen.queryByText('Run failed')).toBeNull()
    await preserved()
    expect(screen.queryByText('Run failed')).toBeNull()
    lateProgress = await fail()
  }
  // Validate hides both metadata-only and invoke-rejection failures before Core replies.
  for (const outcome of ['pass', 'fail']) {
    const validation = deferred<string>()
    const invokeRun = vi.mocked(invoke).getMockImplementation()!
    vi.mocked(invoke).mockImplementation((command, args) => command === 'validate_workflow_draft'
      ? validation.promise : invokeRun(command, args))
    fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
    expect(screen.getByRole('button', { name: 'Validating…' })).toBeTruthy()
    expect(screen.queryByText('Run failed')).toBeNull()
    act(() => lateProgress({ type: 'progress-batch', run: { ...metadata(runId, 'failed'), error }, completed_step_ids: [] }))
    expect(screen.queryByText('Run failed')).toBeNull()
    if (outcome === 'pass') {
      const json = (vi.mocked(invoke).mock.calls.filter(([command]) => command === 'validate_workflow_draft').at(-1)![1] as { templateJson: string }).templateJson
      await act(async () => validation.resolve(json))
      expect(screen.getByText('Valid')).toBeTruthy()
    } else {
      await act(async () => validation.reject({ message: 'Invalid template', step_id: 'out' }))
      expect(screen.getByText('Validation failed: Invalid template')).toBeTruthy()
    }
    vi.mocked(invoke).mockImplementation(invokeRun)
    expect(screen.queryByText('Run failed')).toBeNull()
    await preserved()
    expect(screen.queryByText('Run failed')).toBeNull()
    if (outcome === 'pass') {
      lateProgress = await fail(true)
      expect(screen.getByText('Valid')).toBeTruthy()
    }
  }
  fireEvent.change(screen.getByLabelText('Value'), { target: { value: '13' } })
  state.run = deferred<RunMetadataDto>()
  await waitFor(() => expect(runButton(mode).disabled).toBe(false))
  fireEvent.click(runButton(mode))
  await finish(++runId)
  expect(screen.queryByText('Run failed')).toBeNull()
  tab('Output')
  expect(snapshot().runId).toBe(runId)
  expect(screen.queryByText(error)).toBeNull()
}, 10000)

test.each(['Simulation', 'Live'])('%s can stop before any loop or step progress and waits for cleanup', async mode => {
  state.currentDraft.workflow.steps = [{ type: 'wait', id: 'wait', duration_ms: 30000 }]
  await mount()
  if (mode === 'Live') await selectLive()
  fireEvent.click(runButton(mode))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  const channel = progressChannel()
  const initial = { ...metadata(8, 'running'), execution_count: 0, latest_execution: null, pages: [], messages: [] }
  const progress = { type: 'progress-batch' as const, run: initial, completed_step_ids: [] as string[] }
  if (mode === 'Live') act(() => channel.onmessage(progress))
  fireEvent.click(await screen.findByRole('button', { name: 'Stop Workflow' }))
  const stopCalls = () => vi.mocked(invoke).mock.calls.filter(([command]) => command === 'request_global_workflow_stop')
  if (mode === 'Simulation') expect(stopCalls()).toHaveLength(0)
  act(() => channel.onmessage(progress))
  await waitFor(() => expect(stopCalls()).toEqual([['request_global_workflow_stop', { runId: 8 }]]))
  act(() => channel.onmessage(progress))
  expect(stopCalls()).toHaveLength(1)
  expect((screen.getByRole('button', { name: 'Stopping Workflow…' }) as HTMLButtonElement).disabled).toBe(true)
  expect(runButton(mode).disabled).toBe(true)
  await act(async () => state.run.resolve({ ...initial, status: 'stopped', manual_exportable: true }))
  await screen.findByText('Run stopped')
  expect(screen.queryByText('Run failed')).toBeNull()
  expect(screen.queryByRole('button', { name: 'Stopping Workflow…' })).toBeNull()
  expect(runButton(mode).disabled).toBe(false)
})

test.each(['reject', 'not-accepted'])('global stop can retry a %s request and retains stopped output', async failure => {
  await mount()
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  act(() => progressChannel().onmessage({ type: 'progress-batch', run: metadata(8, 'running'), completed_step_ids: [] }))
  const original = vi.mocked(invoke).getMockImplementation()!
  let attempts = 0
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'request_global_workflow_stop' && ++attempts === 1) {
      if (failure === 'reject') throw new Error('Transport unavailable')
      return false
    }
    return original(command, args)
  })
  fireEvent.click(screen.getByRole('button', { name: 'Stop Workflow' }))
  await screen.findByText(/Workflow stop request failed:/)
  fireEvent.click(screen.getByRole('button', { name: 'Stop Workflow' }))
  await waitFor(() => expect(attempts).toBe(2))
  await act(async () => state.run.resolve(metadata(8, 'stopped')))
  await screen.findByText('Run stopped')
  expect(screen.getByText('Message from run 8')).toBeTruthy()
  tab('Output')
  expect(snapshot().runId).toBe(8)
  expect((screen.getByRole('button', { name: 'Export Partial XLSX' }) as HTMLButtonElement).disabled).toBe(false)
})

test('late global stop replies and progress cannot affect the next run', async () => {
  await mount()
  const reply = deferred<boolean>()
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'request_global_workflow_stop' ? reply.promise : original(command, args))
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  const previous = progressChannel()
  act(() => previous.onmessage({ type: 'progress-batch', run: metadata(8, 'running'), completed_step_ids: [] }))
  fireEvent.click(screen.getByRole('button', { name: 'Stop Workflow' }))
  await finish(8)
  state.run = deferred<RunMetadataDto>()
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(2))
  await act(async () => reply.resolve(false))
  act(() => previous.onmessage({ type: 'progress-batch', run: metadata(8, 'running'), completed_step_ids: [] }))
  act(() => progressChannel().onmessage({ type: 'progress-batch', run: metadata(9, 'running'), completed_step_ids: [] }))
  expect(screen.queryByText(/Workflow stop request failed:/)).toBeNull()
  expect((screen.getByRole('button', { name: 'Stop Workflow' }) as HTMLButtonElement).disabled).toBe(false)
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'request_global_workflow_stop')).toHaveLength(1)
  await finish(9)
})

test('loop Stop follows the selected loop and completed progress releases its pending state', async () => {
  await mount()
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  const channel = progressChannel()
  const progress = { type: 'progress-batch' as const, run: metadata(8, 'running'), completed_step_ids: [] as string[] }
  act(() => channel.onmessage(progress))
  fireEvent.click(screen.getByRole('button', { name: 'Stop outer' }))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('request_workflow_stop', { loopStepId: 'outer' }))
  expect((screen.getByRole('button', { name: 'Stop' }) as HTMLButtonElement).disabled).toBe(true)
  act(() => channel.onmessage({ ...progress, completed_step_ids: ['outer'] }))
  vi.mocked(invoke).mockRejectedValueOnce('Transport failed')
  fireEvent.click(screen.getByRole('button', { name: 'Stop' }))
  await screen.findByText('Stop request failed: Transport failed')
  expect((screen.getByRole('button', { name: 'Stop' }) as HTMLButtonElement).disabled).toBe(false)
  vi.mocked(invoke).mockResolvedValueOnce(false)
  fireEvent.click(screen.getByRole('button', { name: 'Stop' }))
  await waitFor(() => expect((screen.getByRole('button', { name: 'Stop' }) as HTMLButtonElement).disabled).toBe(false))
  fireEvent.click(screen.getByRole('button', { name: 'Stop' }))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('request_workflow_stop', { loopStepId: 'inner' }))
  expect((screen.getByRole('button', { name: 'Stopping…' }) as HTMLButtonElement).disabled).toBe(true)
  await finish(8)
  expect(screen.queryByRole('button', { name: 'Stopping…' })).toBeNull()
})

test('validation preserves Last Run and numeric display controls update both summary and output rows', async () => {
  await previousRun()
  fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
  await screen.findByText('Valid')
  expect(invoke).toHaveBeenCalledWith('validate_workflow_draft', { templateJson: JSON.stringify(draft) })
  vi.mocked(invoke).mockRejectedValueOnce('Invalid template')
  fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
  await screen.findByText('Validation failed: Invalid template')
  expect(screen.queryByText('Valid')).toBeNull()
  tab('Output')
  expect(snapshot().runId).toBe(7)
  await screen.findByTitle('10.6')
  fireEvent.change(screen.getByLabelText('Number display'), { target: { value: 'fixed' } })
  const places = screen.getByLabelText('Decimal places')
  expect(within(places).getAllByRole('option').map(option => (option as HTMLOptionElement).value))
    .toEqual(Array.from({ length: 13 }, (_, index) => String(index)))
  fireEvent.change(places, { target: { value: '0' } })
  expect(within(screen.getByRole('table', { name: 'Page Result Summary' })).getAllByRole('cell').map(cell => cell.textContent))
    .toEqual(['1', '11', '11', '11'])
  expect(screen.getByTitle('11')).toBeTruthy()
  fireEvent.change(screen.getByLabelText('Number display'), { target: { value: 'raw' } })
  expect(screen.getByTitle('10.600000000000001')).toBeTruthy()
  expect(screen.queryByLabelText('Decimal places')).toBeNull()
})

test('failed Live preflight blocks dispatch and switching back to Simulation remains usable', async () => {
  await mount()
  state.preflightErrors = ['CH3 unsupported']
  fireEvent.click(screen.getByRole('button', { name: 'Live' }))
  fireEvent.click(runButton('Live'))
  await screen.findByText('CH3 unsupported')
  fireEvent.click(runButton('Live'))
  expect(runCalls()).toHaveLength(0)
  expect(confirm).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('button', { name: 'Simulation' }))
  expect(runButton('Simulation').disabled).toBe(false)
  fireEvent.click(runButton('Simulation'))
  await finish(1)
})

test('loading a template resets the execution mode without persisting desktop mode in template data', async () => {
  await mount()
  await selectLive()
  vi.mocked(open).mockResolvedValue('template.json')
  fireEvent.click(screen.getByRole('button', { name: 'Open Template' }))
  await waitFor(() => expect(screen.getByRole('button', { name: 'Simulation' }).getAttribute('aria-pressed')).toBe('true'))
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  expect(JSON.parse((runCalls()[0][1] as { templateJson: string }).templateJson)).toEqual(draft)
  await finish(1)
})


test('Validate locates structured errors, preserves Last Run and clears markers after editing', async () => {
  await previousRun()
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'validate_workflow_draft') throw { message: 'Variable i is unavailable', step_id: 'out' }
    return original(command, args)
  })
  fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
  await screen.findByText('Validation failed: Variable i is unavailable')
  expect(runCalls()).toHaveLength(1)
  expect(screen.queryByText('Run failed')).toBeNull()
  const card = screen.getByRole('button', { name: /Step 1.1.1:/ })
  expect(card.getAttribute('aria-invalid')).toBe('true')
  expect(screen.getByRole('img', { name: 'Validation warning' })).toBeTruthy()
  fireEvent.click(card)
  expect(within(screen.getByRole('region', { name: 'Properties' })).getByRole('alert').textContent).toBe('Variable i is unavailable')
  tab('Output')
  expect(snapshot().runId).toBe(7)
  tab('Workflow')
  fireEvent.change(screen.getByLabelText('Page name'), { target: { value: 'Moved' } })
  expect(screen.getByRole('button', { name: /Step 1.1.1:/ }).hasAttribute('aria-invalid')).toBe(false)
  expect(screen.queryByRole('img', { name: 'Validation warning' })).toBeNull()
  vi.mocked(invoke).mockImplementation(original)
  fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
  await screen.findByText('Valid')
  await waitFor(() => expect(runButton('Simulation').disabled).toBe(false))
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(2))
  expect(JSON.parse((runCalls()[1][1] as { templateJson: string }).templateJson).workflow.steps[0].steps[0].steps[0].page).toBe('Moved')
  await finish(8)
})

test.each(['Simulation', 'Live'])('%s blocks invalid Workflow before starting a run', async mode => {
  await mount()
  if (mode === 'Live') await selectLive()
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'validate_workflow_draft') throw { message: 'Variable i is unavailable', step_id: 'out' }
    return original(command, args)
  })
  await waitFor(() => expect(runButton(mode).disabled).toBe(false))
  fireEvent.click(runButton(mode))
  await screen.findByText('Validation failed: Variable i is unavailable')
  expect(runCalls()).toHaveLength(0)
  expect(screen.queryByText('Run failed')).toBeNull()
  expect(screen.queryByText('Live run did not start')).toBeNull()
})

test.each(['Simulation', 'Live'])('%s still presents execution errors after successful validation', async mode => {
  await mount()
  if (mode === 'Live') await selectLive()
  fireEvent.click(runButton(mode))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  await act(async () => state.run.reject('Worker could not start'))
  expect(screen.getByText(mode === 'Live' ? 'Live run did not start' : 'Run failed')).toBeTruthy()
  expect(screen.getByText('Worker could not start')).toBeTruthy()
  expect(screen.queryByText(/Validation failed:/)).toBeNull()
  expect(runButton(mode).disabled).toBe(false)
  fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
  expect(screen.queryByText('Worker could not start')).toBeNull()
  await screen.findByText('Valid')
  state.run = deferred<RunMetadataDto>()
  fireEvent.click(runButton(mode))
  await waitFor(() => expect(runCalls()).toHaveLength(2))
  await act(async () => state.run.reject('Another startup failure'))
  expect(screen.getByText('Another startup failure')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, out$/ }))
  fireEvent.change(screen.getByLabelText('Page name'), { target: { value: 'Moved' } })
  expect(screen.queryByText('Another startup failure')).toBeNull()
})

test('unlocated validation errors do not guess a card from their message', async () => {
  await mount()
  vi.mocked(invoke).mockRejectedValueOnce({ message: 'out has a conflicting Page', step_id: null })
  fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
  await screen.findByText('Validation failed: out has a conflicting Page')
  expect(screen.queryByRole('img', { name: 'Validation warning' })).toBeNull()
})

test('the final Foreground Chart can be removed without any result rows', () => {
  const panels = addChartPanel([], 'Results', ['Voltage'])
  const onPanelsChange = vi.fn()
  render(<ChartPanelView panel={panels[0]} panels={panels} onPanelsChange={onPanelsChange}
    charts={new Map()} numericNames={['Voltage']} running={false} hasRows={false}
    canExport={false} onSavingChange={() => {}}>{null}</ChartPanelView>)
  expect(screen.getByText('Foreground')).toBeTruthy()
  expect(screen.getByText('Page: Results')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Source settings' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Settings' }))
  expect(screen.getByLabelText<HTMLSelectElement>('Chart type').disabled).toBe(true)
  fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
  fireEvent.click(screen.getByRole('button', { name: 'Remove Chart 1' }))
  expect(onPanelsChange).toHaveBeenCalledWith([])
})



// B06 at the chart title component: title and user expansion activate
// exactly once, collapse and programmatic expandRequest never do.
// Existing ChartPanelView coverage had no activation callback at all.
test('Chart title and expansion activate follow once, collapse and programmatic expansion do not', () => {
  const panels = addChartPanel([], 'Results', ['Voltage'])
  const onFollow = vi.fn()
  const view = (expandRequest?: number) => <ChartPanelView panel={panels[0]} panels={panels}
    onPanelsChange={() => {}} charts={new Map()} numericNames={['Voltage']} running={false}
    hasRows canExport={false} onSavingChange={() => {}} expandRequest={expandRequest}
    onFollow={onFollow}>{null}</ChartPanelView>
  const mounted = render(view())
  const title = screen.getByRole<HTMLButtonElement>('button', { name: 'Chart 1' })
  expect(title.type).toBe('button')
  title.focus()
  expect(document.activeElement).toBe(title)
  fireEvent.click(title)
  expect(onFollow).toHaveBeenCalledTimes(1)
  fireEvent.click(screen.getByRole('button', { name: 'Collapse Chart 1' }))
  expect(onFollow).toHaveBeenCalledTimes(1)
  fireEvent.click(screen.getByRole('button', { name: 'Expand Chart 1' }))
  expect(onFollow).toHaveBeenCalledTimes(2)
  fireEvent.click(screen.getByRole('button', { name: 'Collapse Chart 1' }))
  fireEvent.click(title)
  expect(screen.getByRole('button', { name: 'Collapse Chart 1' })).toBeTruthy()
  expect(onFollow).toHaveBeenCalledTimes(3)
  fireEvent.click(screen.getByRole('button', { name: 'Collapse Chart 1' }))
  mounted.rerender(view(1))
  expect(screen.getByRole('button', { name: 'Collapse Chart 1' })).toBeTruthy()
  expect(onFollow).toHaveBeenCalledTimes(3)
})

test('Foreground Output Page picker identifies the selected page and keeps export scoped to it', async () => {
  state.currentDraft = structuredClone(draft)
  state.currentDraft.workflow.steps.push({
    type: 'output', id: 'other-output', name: 'Current', page: 'Meter Series',
    value: { source: 'literal', value: 5 },
  })
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) =>
    command === 'export_last_run_pages' ? undefined : original(command, args))
  await mount()
  fireEvent.click(runButton('Simulation'))
  const first = metadata(46)
  await act(async () => state.run.resolve({ ...first, pages: [
    ...first.pages,
    { ...first.pages[0], name: 'Meter Series', output_names: ['Current'], numeric_outputs: ['Current'],
      summaries: [{ name: 'Current', count: 1, min: 5, max: 5, avg: 5, std_dev: null }] },
  ] }))
  tab('Output')
  const foreground = within(screen.getByRole('region', { name: 'Foreground Output' }))
  const page = foreground.getByRole('combobox', { name: 'Output Page' }) as HTMLSelectElement
  expect([...page.options].map(option => option.value)).toEqual(['Results', 'Meter Series'])
  expect(foreground.getByText('Page 1 of 2')).toBeTruthy()
  fireEvent.change(page, { target: { value: 'Meter Series' } })
  expect(foreground.getByText('Page 2 of 2')).toBeTruthy()
  expect(foreground.getByText('Export the selected Output Page. Choose a file name and location.')).toBeTruthy()
  expect(within(foreground.getByRole('table', { name: 'Page Result Summary' }))
    .getByRole('rowheader', { name: 'Current' })).toBeTruthy()
  const exportXlsx = async () => {
    await act(async () => fireEvent.click(foreground.getByRole('button', { name: 'Export XLSX' })))
    expect(foreground.getByText('Pages exported successfully.')).toBeTruthy()
  }
  await exportXlsx()
  expect(invoke).toHaveBeenCalledWith('export_last_run_pages', {
    runId: 46, destinationPath: 'saved.json', page: 'Meter Series', format: 'xlsx',
  })
  fireEvent.change(foreground.getByRole('combobox', { name: 'Export Pages' }), { target: { value: 'all' } })
  expect(foreground.getByText('Export all Output Pages in one XLSX file. Choose a file name and location.')).toBeTruthy()
  await exportXlsx()
  expect(invoke).toHaveBeenCalledWith('export_last_run_pages', {
    runId: 46, destinationPath: 'saved.json', page: null, format: 'xlsx',
  })
  fireEvent.change(foreground.getByRole('combobox', { name: 'Export format' }), { target: { value: 'csv' } })
  expect(foreground.getByText('Export all Output Pages as separate CSV files. Choose a destination folder.')).toBeTruthy()
})

function exampleIdentities(template: WorkflowDraft): Identity[] {
  return [
    ...allWorkflowSteps(template.workflow.steps).map((step, index) => ({ id: 'step-' + (index + 1), kind: 'step' as const, target: step.id })),
    ...template.tool_instances.map((tool, index) => ({ id: 'tool-' + (index + 1), kind: 'tool' as const, target: tool.id })),
  ]
}

test('Example creation requires approval and a failed replacement leaves the current package available for retry', async () => {
  const existing = vi.mocked(invoke).getMockImplementation()!
  const changes: string[] = []
  let committed: unknown
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_snapshot' && committed) return committed
    if (command === 'example_dependencies') return ['source.bin']
    if (command === 'example_window') return false
    if (command !== 'example_change') return existing(command, args)
    const { change } = args as { change: { action: string; template: string; approved: string[] } }
    changes.push(change.action)
    if (change.action === 'open') throw new Error('Invalid Example')
    if (change.action === 'create') {
      expect(change.approved).toEqual(['source.bin'])
      expect(JSON.parse(change.template).workflow).toEqual(state.currentDraft.workflow)
    }
    committed = {
      version: { session: 1, revision: changes.length },
      draft: {
        manifest: { title: 'Training', id: 'training' },
        document: JSON.stringify({ version: 1, components: [], identities: exampleIdentities(state.currentDraft) }), files: {},
      },
      saved: change.action === 'save', warnings: [], template: change.template,
    }
    return committed
  })
  await mount()
  const action = async (name: string) => {
    if (name in exampleActionLabels) return clickExampleAction(name)
    await act(async () => fireEvent.click(screen.getByRole('button', { name })))
  }
  vi.mocked(confirm).mockResolvedValueOnce(false)
  await action('Create Example')
  expect(changes).toEqual([])
  await action('Create Example')
  expect(screen.getByText('Examples *')).toBeTruthy()
  vi.mocked(open).mockResolvedValue('invalid.example')
  await chooseExampleFile()
  expect(screen.getByText(/Invalid Example/)).toBeTruthy()
  expect(screen.getByText('Examples *')).toBeTruthy()
  await action('Save Example')
  expect(changes).toEqual(['create', 'open', 'save'])
  expect(screen.queryByText('Examples *')).toBeNull()
  expect(runCalls()).toHaveLength(0)
})

async function mountSerialExample(components: unknown[] = [], locale: 'en' | 'zh-TW' = 'en') {
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  localStorage.removeItem('orchestrator-tool.theme')
  state.currentDraft.tool_instances = [{ id: 'serial', tool: 'serial', setup: { transport: 'serial', baud: 115200, data_bits: 8, parity: 'none', stop_bits: 1, flow_control: 'none', timeout_ms: 1000 } }]
  state.currentDraft.workflow.steps = [
    { type: 'tool-action', id: 'send', target: 'serial', action: 'send-file', arguments: { path: 'source.bin' } },
  ]
  const original = vi.mocked(invoke).getMockImplementation()!
  const file = { token: 1, size: 3, binding: 1 }
  const wire = { manifest: { title: 'Training', id: 'training' }, files: { 'resources/send.bin': file },
    document: JSON.stringify({ version: 1, identities: exampleIdentities(state.currentDraft), components }) }
  let current = {
    version: { session: 1, revision: 1 }, draft: wire, reading_id: crypto.randomUUID(),
    template: JSON.stringify(state.currentDraft), saved: false, warnings: [],
  }
  let created = false
  let editorExists = false
  let viewerEpoch: number | false = false
  let pendingDraft: typeof wire | null = null
  vi.mocked(emitTo).mockImplementation(async (_target, event, request) => {
    if (event === 'example-flush')
      exampleEvents.get('example-submit')!({
        payload: { version: current.version, action: 'flush', request, draft: pendingDraft },
      })
  })
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_snapshot') return created ? current : { version: { session: 0, revision: 0 }, draft: null, template: null, saved: true, warnings: [] }
    if (command === 'example_references') return undefined
    if (command === 'example_dependencies') return []
    if (command === 'example_window') {
      const { label, action, epoch } = args as { label: string; action: string; epoch?: number }
      if (label === 'example-viewer') {
        if (action === 'open') {
          if (viewerEpoch === false) viewerEpoch = epoch!
          return viewerEpoch
        }
        if (action === 'close') {
          viewerEpoch = false
          return true
        }
        if (action === 'exists') return viewerEpoch
      }
      return label === 'example-editor' && action === 'exists' && editorExists
    }
    if (command !== 'example_change') return original(command, args)
    const { change } = args as { change: { action: string; template?: string; draft?: typeof wire; identities?: Identity[] } }
    if (change.action === 'extract') {
      const { request, version } = args as { request: string; version: Version }
      return { ...current, version, last_change: { request, action: 'extract', before: version, after: version } }
    }
    if (change.action === 'create' || change.action === 'apply') {
      created = true
      const value = JSON.parse(change.template!)
      value.workflow.steps[0].arguments.path = '/workspace/' + current.version.revision + '/send.bin'
      const data = change.draft ?? wire
      const document = JSON.stringify({ ...JSON.parse(data.document), identities: change.identities ?? exampleIdentities(value) })
      current = { ...current, template: JSON.stringify(value), draft: { ...data, document },
        saved: false, version: { session: 1, revision: current.version.revision + 1 } }
    } else if (change.action === 'save') {
      current = { ...current, saved: true, version: { session: 1, revision: current.version.revision + 1 } }
    }
    return current
  })
  render(<I18nProvider initialLanguage={locale} windowLabel="main"><App /></I18nProvider>)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('create_workflow_draft'))
  const clickAction = async (name: string) => {
    if (name in exampleActionLabels) return clickExampleAction(name)
    await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name }).disabled).toBe(false))
    await act(async () => fireEvent.click(screen.getByRole('button', { name })))
  }
  async function apply(next: typeof wire, request: string) {
    await act(async () => exampleEvents.get('example-submit')!({
      payload: { version: current.version, action: 'apply', request, draft: next },
    }))
    await waitFor(() => expect(exampleLibraryButton().disabled).toBe(false))
  }
  return {
    clickAction, apply, file, wire,
    get current() { return current },
    pending(draft: typeof wire | null) {
      editorExists = !!draft
      pendingDraft = draft
    },
  }
}


// B02/B04/B05/B07-B11/B13/B14: only the user's own Step selection and
// Tool title/expand activations follow. Reader navigation, tab switches,
// parameter edits, general field expansion, drag-reorder selection,
// validation-error location and run progress must not move the reader.
// Existing coverage had no Tool follow and only Step follow by default-off
// opt-in, so none of these directions were exercised together.
test('Auto Follow follows main-window activations only and reader navigation keeps its place', async () => {
  const heading = (id: string, text: string) => ({ id, content: { type: 'heading', props: { level: 1, text, alignment: 'left' } } })
  const app = await mountSerialExample([
    heading('h-start', 'Start here'),
    { id: 'overview', content: { type: 'workflow-overview', props: { roots: ['step-1'], note: '' } } },
    heading('h-step', 'Step teaching'),
    { id: 'ref-step', content: { type: 'step-reference', props: { identity: 'step-1', fields: ['name'], note: '' } } },
    heading('h-tool', 'Tool teaching'),
    { id: 'ref-tool', content: { type: 'tool-reference', props: { identity: 'tool-1', fields: ['name'], note: '' } } },
    heading('h-later', 'Later reading'),
  ])
  const chapter = (name: string) => screen.getByRole('button', { name }).getAttribute('aria-current')
  const readLater = () => fireEvent.click(screen.getByRole('button', { name: 'Later reading' }))
  const toggle = () => autoFollowToggle()
  await app.clickAction('Create Example')
  await app.clickAction('Show Example')
  expect(toggle().checked).toBe(true)

  tab('Workflow')
  const stepCard = () => screen.getByRole('button', { name: /Step .*?, send$/ })
  fireEvent.click(stepCard())
  expect(chapter('Step teaching')).toBe('true')

  // Reverse navigation: the main window selects the Step, the reader
  // stays on the later chapter and follow remains enabled (B07/B08).
  readLater()
  fireEvent.click(screen.getByRole('button', { name: 'Go to Workflow Step' }))
  expect(stepCard().getAttribute('aria-pressed')).toBe('true')
  expect(chapter('Later reading')).toBe('true')
  expect(toggle().checked).toBe(true)
  fireEvent.click(screen.getByRole('button', { name: /^Go to Workflow Step: / }))
  expect(chapter('Later reading')).toBe('true')

  // Tool title activation follows; it is a real button, so keyboard
  // activation takes the same path. Tab switching alone does not (B04/B10).
  tab('Setup')
  expect(chapter('Later reading')).toBe('true')
  const toolTitle = () => screen.getByRole<HTMLButtonElement>('button', { name: 'serial' })
  expect(toolTitle().type).toBe('button')
  toolTitle().focus()
  expect(document.activeElement).toBe(toolTitle())
  fireEvent.click(toolTitle())
  expect(chapter('Tool teaching')).toBe('true')

  // Collapsing never follows; expanding does. A title activation on the
  // collapsed card expands it and follows as a single activation.
  fireEvent.click(screen.getByRole('button', { name: 'Collapse serial' }))
  expect(chapter('Tool teaching')).toBe('true')
  readLater()
  fireEvent.click(screen.getByRole('button', { name: 'Expand serial' }))
  expect(chapter('Tool teaching')).toBe('true')
  fireEvent.click(screen.getByRole('button', { name: 'Collapse serial' }))
  readLater()
  fireEvent.click(toolTitle())
  expect(screen.getByRole('button', { name: 'Collapse serial' })).toBeTruthy()
  expect(chapter('Tool teaching')).toBe('true')

  // Reverse navigation to the Tool expands it programmatically without
  // bouncing the reader back (B09).
  fireEvent.click(screen.getByRole('button', { name: 'Collapse serial' }))
  readLater()
  fireEvent.click(screen.getByRole('button', { name: 'Go to Tool Settings' }))
  expect(screen.getByRole('tab', { name: 'Setup' }).getAttribute('aria-selected')).toBe('true')
  expect(screen.getByRole('button', { name: 'Collapse serial' })).toBeTruthy()
  expect(chapter('Later reading')).toBe('true')

  // Parameter edits and general field expansion stay quiet (B10).
  fireEvent.change(screen.getByLabelText('Baud Rate'), { target: { value: '9600' } })
  expect(chapter('Later reading')).toBe('true')
  fireEvent.click(screen.getByRole('button', { name: 'Expand Background Streaming' }))
  expect(chapter('Later reading')).toBe('true')

  // Drag-reorder selection is sorting, not a reading activation (B10).
  tab('Workflow')
  fireEvent.click(stepCard(), { ctrlKey: true })
  expect(stepCard().getAttribute('aria-pressed')).toBe('false')
  vi.stubGlobal('PointerEvent', class extends MouseEvent {
    pointerId: number
    constructor(type: string, init: PointerEventInit) { super(type, init); this.pointerId = init.pointerId ?? 1 }
  })
  Object.defineProperty(document, 'elementFromPoint', {
    configurable: true, value: () => screen.getByRole('list', { name: 'Root steps' }),
  })
  const handle = screen.getByRole('button', { name: 'Drag send to reorder' })
  Object.assign(handle, { setPointerCapture: vi.fn(), hasPointerCapture: () => false, releasePointerCapture: vi.fn() })
  fireEvent.pointerDown(handle, { button: 0, pointerId: 1, clientX: 10, clientY: 10 })
  fireEvent.pointerMove(handle, { pointerId: 1, clientX: 20, clientY: 50 })
  fireEvent.pointerUp(handle, { pointerId: 1, clientX: 20, clientY: 50 })
  fireEvent.click(handle)
  expect(stepCard().getAttribute('aria-pressed')).toBe('true')
  expect(chapter('Later reading')).toBe('true')

  // Validation-error location and run progress do not follow (B11).
  const originalInvoke = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'validate_workflow_draft') throw { message: 'Invalid send', step_id: 'send' }
    return originalInvoke(command, args)
  })
  fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
  await screen.findByText(/Validation failed: Invalid send/)
  expect(chapter('Later reading')).toBe('true')
  vi.mocked(invoke).mockImplementation(originalInvoke)
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  await act(async () => progressChannel().onmessage(
    { type: 'progress-batch', run: metadata(41, 'running'), completed_step_ids: ['send'] }))
  expect(chapter('Later reading')).toBe('true')
  await finish(41)
  expect(chapter('Later reading')).toBe('true')

  // Turning follow off stops both Step and Tool; turning it back on
  // follows the next activation again (B02).
  fireEvent.click(toggle())
  tab('Setup')
  fireEvent.click(toolTitle())
  expect(chapter('Later reading')).toBe('true')
  tab('Workflow')
  fireEvent.click(stepCard())
  expect(chapter('Later reading')).toBe('true')
  fireEvent.click(toggle())
  fireEvent.click(stepCard())
  expect(chapter('Step teaching')).toBe('true')

  // A collapsed reader does not reopen or queue the missed Tool
  // activation; continuing restores the same chapter and choice (B13).
  fireEvent.click(screen.getByRole('button', { name: 'Collapse' }))
  expect(await screen.findByRole('button', { name: 'Show Example' })).toBeTruthy()
  tab('Setup')
  fireEvent.click(toolTitle())
  expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull()
  await app.clickAction('Show Example')
  expect(chapter('Step teaching')).toBe('true')
  expect(toggle().checked).toBe(true)

  // Detached: each activation emits exactly one follow event, collapse
  // emits none, and docking restores the reader state (B14). The float
  // reader's own movement is covered in example.test.tsx.
  await app.clickAction('Undock')
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Reading settings' })).toBeNull())
  vi.mocked(emitTo).mockClear()
  const followEvents = () => vi.mocked(emitTo).mock.calls.filter(([, event]) => event === 'example-follow')
  fireEvent.click(toolTitle())
  expect(followEvents()).toEqual([
    ['example-viewer', 'example-follow',
      { version: app.current.version, kind: 'tool', identity: 'tool-1', sequence: expect.any(Number) }],
  ])
  fireEvent.click(screen.getByRole('button', { name: 'Collapse serial' }))
  expect(followEvents()).toHaveLength(1)
  fireEvent.click(screen.getByRole('button', { name: 'Expand serial' }))
  expect(followEvents()).toHaveLength(2)
  await act(async () => exampleEvents.get('example-viewer-action')!({ payload: { action: 'dock', epoch: 1 } }))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(chapter('Step teaching')).toBe('true')
  expect(toggle().checked).toBe(true)
  localStorage.removeItem('example-reading-session-' + app.current.reading_id)
}, 20000)


// B01/B03/B15: only a successful opening resets Auto Follow to on.
// Browsing the library, cancelling the file picker, a failed replacement,
// applying an edit, collapsing/continuing and undock/dock all preserve an
// explicit opt-out. Closing stops following, loading only a Template does
// not enable teaching, and reopening (here from the built-in library)
// defaults on again. No existing test crossed these state boundaries.
test('Auto Follow resets only on a successful Example opening', async () => {
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  vi.mocked(emitTo).mockResolvedValue(undefined)
  const original = vi.mocked(invoke).getMockImplementation()!
  const loaded = structuredClone(draft)
  loaded.tool_instances = [{ id: 'powers-1', tool: 'powers', setup: {} }]
  loaded.workflow.steps = [{ type: 'wait', id: 'pause', duration_ms: 10 }]
  const heading = (id: string, text: string) => ({ id, content: { type: 'heading', props: { level: 1, text, alignment: 'left' } } })
  const document = JSON.stringify({ version: 1, identities: exampleIdentities(loaded), components: [
    heading('h-step', 'Step teaching'),
    { id: 'ref-step', content: { type: 'step-reference', props: { identity: 'step-1', fields: ['name'], note: '' } } },
    heading('h-later', 'Later reading'),
  ] })
  let session = 0, revision = 0, failOpen = false, viewerEpoch: number | false = false
  let current: Snapshot = { version: { session: 0, revision: 0 }, template: null, draft: null, saved: true, warnings: [] }
  const wire = { manifest: { id: 'demo', title: 'Demo', category: '', description: '', language: 'en', tags: [], difficulty: 'beginner' },
    files: {}, document }
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_snapshot') return current
    if (command === 'example_references' || command === 'example_dependencies') return command === 'example_dependencies' ? [] : undefined
    if (command === 'example_built_ins') return [{ id: 'demo', title: 'Demo exercise', category: '', description: '',
      language: 'en', tags: [], difficulty: 'beginner', required_tools: [] }]
    if (command === 'example_library_template') return { needs_destination: false, id: 'demo' }
    if (command === 'example_window') {
      const { label, action, epoch } = args as { label: string; action: string; epoch?: number }
      if (label !== 'example-viewer') return false
      if (action === 'open') { if (viewerEpoch === false) viewerEpoch = epoch!; return viewerEpoch }
      if (action === 'close') { viewerEpoch = false; return true }
      if (action === 'exists') return viewerEpoch
      return false
    }
    if (command !== 'example_change') return original(command, args)
    const { change, request } = args as { change: { action: string; template?: string; draft?: typeof wire }; request: string }
    if ((change.action === 'open' || change.action === 'open-library') && failOpen) throw Error('Invalid Example')
    if (change.action === 'extract') {
      const { request, version } = args as { request: string; version: Version }
      return { ...current, version, last_change: { request, action: 'extract', before: version, after: version } }
    }
    const replacing = ['open', 'open-library', 'load-template', 'close-example'].includes(change.action)
    if (replacing) session++
    revision++
    const teaching = change.action === 'open' || change.action === 'open-library' || change.action === 'apply'
    current = { version: { session, revision }, reading_id: teaching ? (change.action === 'apply' ? current.reading_id : request) : null,
      template: change.template ?? JSON.stringify(loaded), saved: change.action !== 'apply', warnings: [],
      draft: teaching ? (change.draft ?? wire) : null }
    return current
  })
  render(<I18nProvider initialLanguage="en" windowLabel="main"><App /></I18nProvider>)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('create_workflow_draft'))
  tab('Workflow')
  const toggle = () => autoFollowToggle()
  const chapter = (name: string) => screen.getByRole('button', { name }).getAttribute('aria-current')
  const readLater = () => fireEvent.click(screen.getByRole('button', { name: 'Later reading' }))
  const closeLibrary = async () => {
    const dialog = await openExampleLibrary()
    await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Close' })))
  }

  vi.mocked(open).mockResolvedValue('demo.example')
  await chooseExampleFile()
  await waitFor(() => expect(globalThis.document.activeElement).toBe(exampleLibraryButton()))
  await waitFor(() => expect(toggle().checked).toBe(true))
  fireEvent.click(toggle())
  readLater()

  // Browsing, cancelling and a failed replacement keep the opt-out.
  await closeLibrary()
  expect(toggle().checked).toBe(false)
  vi.mocked(open).mockResolvedValueOnce(null)
  await chooseExampleFile()
  await waitFor(() => expect(exampleLibraryButton().disabled).toBe(false))
  await closeLibrary()
  expect(toggle().checked).toBe(false)
  failOpen = true
  vi.mocked(open).mockResolvedValueOnce('bad.example')
  await chooseExampleFile()
  await screen.findByText(/Invalid Example/)
  expect(screen.getByRole('dialog', { name: 'Example Library' })).toBeTruthy()
  expect(toggle().checked).toBe(false)
  expect(chapter('Later reading')).toBe('true')
  failOpen = false

  // A successful switch to another Example defaults on again.
  const beforeSwitch = session
  vi.mocked(open).mockResolvedValueOnce('other.example')
  await chooseExampleFile()
  await waitFor(() => expect(session).toBe(beforeSwitch + 1))
  await waitFor(() => expect(toggle().checked).toBe(true))
  fireEvent.click(toggle())
  readLater()

  // Applying an edit, collapse/continue and undock/dock preserve it.
  const beforeApply = revision
  await act(async () => exampleEvents.get('example-submit')!({
    payload: { version: current.version, action: 'apply', request: 'apply-follow', draft: current.draft },
  }))
  await waitFor(() => expect(revision).toBe(beforeApply + 1))
  await waitFor(() => expect(exampleLibraryButton().disabled).toBe(false))
  expect(toggle().checked).toBe(false)
  expect(chapter('Later reading')).toBe('true')
  fireEvent.click(screen.getByRole('button', { name: 'Collapse' }))
  expect(await screen.findByRole('button', { name: 'Show Example' })).toBeTruthy()
  const library = await openExampleLibrary()
  await act(async () => fireEvent.click(library.getByRole('button', { name: 'Continue Reading' })))
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull())
  expect(toggle().checked).toBe(false)
  expect(chapter('Later reading')).toBe('true')
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Undock' })))
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Reading settings' })).toBeNull())
  await act(async () => exampleEvents.get('example-viewer-action')!({ payload: { action: 'dock', epoch: 1 } }))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(toggle().checked).toBe(false)
  expect(chapter('Later reading')).toBe('true')

  // Closing stops following entirely; ordinary Step selection is quiet.
  const closing = await openExampleLibrary()
  await act(async () => fireEvent.click(closing.getByRole('button', { name: 'Close Example' })))
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Reading settings' })).toBeNull())
  expect(screen.queryByRole('button', { name: 'Show Example' })).toBeNull()
  tab('Workflow')
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, pause$/ }))
  expect(screen.queryByRole('button', { name: 'Reading settings' })).toBeNull()

  // Loading only the Template does not enable teaching (B01).
  let dialog = await openExampleLibrary()
  fireEvent.click(await dialog.findByRole('button', { name: /Demo exercise/ }))
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Load Template Only' })))
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull())
  await waitFor(() => expect(globalThis.document.activeElement).toBe(exampleLibraryButton()))
  expect(screen.queryByRole('button', { name: 'Reading settings' })).toBeNull()
  expect(screen.queryByRole('button', { name: 'Show Example' })).toBeNull()

  // Reopening from the built-in library defaults on again (B01/B15).
  dialog = await openExampleLibrary()
  fireEvent.click(await dialog.findByRole('button', { name: /Demo exercise/ }))
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Open Example' })))
  await waitFor(() => expect(toggle().checked).toBe(true))
  if (current.reading_id) localStorage.removeItem('example-reading-session-' + current.reading_id)
}, 20000)

test('Example main retries a failed listener before opening windows and updates both native titles', async () => {
  rejectListener.add('example-submit')
  const app = await mountSerialExample()
  await screen.findByText(/Registration failed/)
  expect(exampleLibraryButton().disabled).toBe(true)
  await app.clickAction('Retry')
  await app.clickAction('Create Example')
  await app.apply(app.wire, 'after-retry')
  expect(app.current.version.revision).toBe(3)
  await app.clickAction('Show Example')
  await app.clickAction('Undock')
  for (const [button, editor, viewer] of [
    ['Switch language to 繁體中文', '範例編輯器', '範例閱讀器'],
    ['切換語言為 English', 'Example editor', 'Example viewer'],
  ]) {
    vi.mocked(invoke).mockClear()
    await app.clickAction(button)
    for (const [label, title] of [['example-editor', editor], ['example-viewer', viewer]]) {
      expect(invoke).toHaveBeenCalledWith('example_window', expect.objectContaining({ label, title, action: 'title' }))
    }
  }
})

test('reader reconciles lost native open and close replies without adopting a nonexistent epoch', async () => {
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.clickAction('Show Example')
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'teaching' } })
  expect(autoFollowToggle().checked).toBe(true)
  fireEvent.click(autoFollowToggle())
  const original = vi.mocked(invoke).getMockImplementation()!
  let loseOpen = true
  let loseRead = false
  let loseClose = false
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command !== 'example_window') return original(command, args)
    const { label, action } = args as { label: string; action: string }
    if (label !== 'example-viewer') return original(command, args)
    if (action === 'exists' && loseRead) {
      loseRead = false
      throw Error('Window status unavailable')
    }
    const result = await original(command, args)
    if (action === 'open' && loseOpen) {
      loseOpen = false
      loseRead = true
      throw Error('Open reply lost')
    }
    if (action === 'close' && loseClose) {
      loseClose = false
      throw Error('Close reply lost')
    }
    return result
  })
  await app.clickAction('Undock')
  await screen.findByText(/Window status unavailable/)
  expect(screen.getByRole('button', { name: 'Undock' })).toBeTruthy()
  await app.clickAction('Undock')
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull())
  const opens = () => vi.mocked(invoke).mock.calls.filter(([command, args]) =>
    command === 'example_window' &&
    (args as { label: string; action: string }).label === 'example-viewer' &&
    (args as { action: string }).action === 'open',
  )
  expect(opens()).toHaveLength(1)
  loseClose = true
  await act(async () => exampleEvents.get('example-viewer-action')!({ payload: { action: 'dock', epoch: 1 } }))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  await app.clickAction('Undock')
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull())
  await act(async () => exampleEvents.get('example-viewer-action')!({ payload: { action: 'hide', epoch: 1 } }))
  expect(screen.queryByRole('button', { name: 'Show Example' })).toBeNull()
  await act(async () => exampleEvents.get('example-viewer-action')!({ payload: { action: 'dock', epoch: 2 } }))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(screen.getByRole<HTMLInputElement>('searchbox').value).toBe('teaching')
  expect(autoFollowToggle().checked).toBe(false)
  localStorage.removeItem('example-reading-session-' + app.current.reading_id)
})

test('Example file selection excludes concurrent Apply and exports the confirmed Send File revision', async () => {
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.clickAction('Save Example')
  const saved = app.current
  const next = { ...app.wire, files: { 'resources/send.bin': { ...app.file, token: 2 } } }
  app.pending(next)
  async function whileChoosing(request: string) {
    await act(async () => exampleEvents.get('example-submit')!({
      payload: { version: saved.version, action: 'apply', request, draft: next },
    }))
    expect(emitTo).toHaveBeenCalledWith('example-editor', 'example-finish',
      expect.objectContaining({ request, completed: false }))
    expect(app.current).toBe(saved)
  }
  const load = deferred<string | null>()
  vi.mocked(open).mockReturnValueOnce(load.promise)
  await chooseExampleFile()
  await whileChoosing('during-load')
  vi.mocked(confirm).mockResolvedValueOnce(false)
  await act(async () => load.resolve('other.example'))
  expect(app.current).toBe(saved)
  expect(invoke).not.toHaveBeenCalledWith('example_change', expect.objectContaining({
    change: expect.objectContaining({ action: 'open' }),
  }))
  const path = deferred<string | null>()
  vi.mocked(save).mockReturnValueOnce(path.promise)
  await app.clickAction('Save Template')
  await whileChoosing('during-export')
  vi.mocked(message).mockResolvedValueOnce('Apply')
  await act(async () => path.resolve('new.json'))
  expect(app.current.draft.files['resources/send.bin'].token).toBe(2)
  expect(app.current.saved).toBe(false)
  expect(invoke).toHaveBeenCalledWith('example_change', {
    version: app.current.version,
    change: { action: 'extract', path: 'new.json', template: app.current.template, approved: [] },
    request: expect.any(String),
  })
  expect(screen.queryByText('Template *')).toBeNull()
  expect(screen.getByText('Examples *')).toBeTruthy()
})

test('failed Template preparation or replacement preserves the active Example until a successful retry', async () => {
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.clickAction('Save Example')
  const before = app.current
  const replacement = { ...structuredClone(state.currentDraft), name: 'Replacement' }
  const original = vi.mocked(invoke).getMockImplementation()!
  let rejectCheck = true
  let rejectReplacement = true
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'load_workflow_template') return JSON.stringify(replacement)
    if (command === 'check_serial_send_files') {
      if (rejectCheck) throw Error('Serial file check failed')
      return ['missing replacement.bin']
    }
    if (command === 'example_change' && (args as { change: { action: string } }).change.action === 'replace-template') {
      if (rejectReplacement) throw Error('Example replacement rejected')
      return { version: { session: 2, revision: before.version.revision + 1 }, draft: null, template: null, saved: true, warnings: [] }
    }
    return original(command, args)
  })
  vi.mocked(open).mockResolvedValue('replacement.json')
  await app.clickAction('Open Template')
  expect(screen.getByText(/Serial file check failed/)).toBeTruthy()
  await expectCurrentExample('Training')
  expect(app.current).toBe(before)
  expect(invoke).not.toHaveBeenCalledWith('example_change', expect.objectContaining({
    change: expect.objectContaining({ action: 'replace-template' }),
  }))
  // Exporting the still-active Example must use the original Template, not the failed replacement.
  await app.clickAction('Save Template')
  const extract = vi.mocked(invoke).mock.calls.find(([command, args]) =>
    command === 'example_change' && (args as { change: { action: string } }).change.action === 'extract')
  expect(extract).toBeTruthy()
  expect(JSON.parse((extract![1] as { change: { template: string } }).change.template)).toMatchObject({
    name: JSON.parse(before.template).name,
    workflow: { steps: JSON.parse(before.template).workflow.steps },
  })
  rejectCheck = false
  for (const action of ['New Template', 'Open Template']) {
    await app.clickAction(action)
    expect(screen.getByText(/Example replacement rejected/)).toBeTruthy()
    await expectCurrentExample('Training')
    expect(app.current).toBe(before)
    // The active Template is still the original one, including its Send File.
    await app.clickAction('Save Template')
    const extracts = vi.mocked(invoke).mock.calls.filter(([command, args]) =>
      command === 'example_change' && (args as { change: { action: string } }).change.action === 'extract')
    expect(JSON.parse((extracts.at(-1)![1] as { change: { template: string } }).change.template)).toMatchObject({
      name: JSON.parse(before.template).name,
      workflow: { steps: JSON.parse(before.template).workflow.steps },
    })
  }
  rejectReplacement = false
  await app.clickAction('Open Template')
  expect(screen.getByText(/missing replacement\.bin/)).toBeTruthy()
  await expectNoCurrentExample()
  expect(invoke).toHaveBeenCalledWith('example_change', expect.objectContaining({
    version: before.version, change: { action: 'replace-template', run_id: null },
  }))
  expect((await savedDraft()).name).toBe('Replacement')
})

test('a lost Template replacement response recovers the committed empty Example session', async () => {
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  const before = app.current
  const replacement = { ...structuredClone(state.currentDraft), name: 'Recovered replacement' }
  const original = vi.mocked(invoke).getMockImplementation()!
  let committed = false
  const cleared: Snapshot = { version: { session: before.version.session + 1, revision: before.version.revision + 1 },
    draft: null, template: null, saved: true, warnings: [] }
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'load_workflow_template') return JSON.stringify(replacement)
    if (command === 'check_serial_send_files') return []
    if (command === 'example_change' && (args as { change: { action: string } }).change.action === 'replace-template') {
      committed = true
      cleared.last_change = { request: (args as { request: string }).request, action: 'replace-template',
        before: before.version, after: cleared.version }
      throw Error('Replacement response lost')
    }
    if (command === 'example_snapshot' && committed) return cleared
    return original(command, args)
  })
  vi.mocked(open).mockResolvedValue('replacement.json')
  await app.clickAction('Open Template')
  expect(committed).toBe(true)
  expect(screen.queryByText(/Replacement response lost/)).toBeNull()
  await expectNoCurrentExample()
  expect((await savedDraft()).name).toBe('Recovered replacement')
})

test('committed Example replies recover without replaying writes, including a temporarily unavailable snapshot', async () => {
  const app = await mountSerialExample()
  const original = vi.mocked(invoke).getMockImplementation()!
  let lost = 'create'
  let rejected = ''
  let snapshotUnavailable = false
  let recovered: Snapshot | undefined
  const writes: { action: string; request: string }[] = []
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_snapshot' && recovered) {
      if (snapshotUnavailable) throw Error('Snapshot temporarily unavailable')
      return recovered
    }
    if (command !== 'example_change') return original(command, args)
    const { change, version, request } = args as { change: { action: string }; version: Version; request: string }
    writes.push({ action: change.action, request })
    if (change.action === rejected) throw Error('Write rejected')
    let next = await original(command, args) as Snapshot
    if (change.action === 'open') next = { ...next,
      version: { session: version.session + 1, revision: version.revision + 1 },
      draft: { ...next.draft!, manifest: { ...next.draft!.manifest, title: 'Recovered Example' } }, saved: true }
    recovered = { ...next, last_change: { request, action: change.action, before: version, after: next.version } }
    if (change.action === lost) throw Error('Committed reply lost')
    return recovered
  })
  await app.clickAction('Create Example')
  expect(screen.getByText('Examples *')).toBeTruthy()
  lost = 'apply'
  const changed = { ...app.wire, manifest: { ...app.wire.manifest, title: 'Applied Example' } }
  await app.apply(changed, 'lost-apply')
  await expectCurrentExample('Applied Example \\*')
  expect(emitTo).toHaveBeenCalledWith('example-editor', 'example-finish',
    expect.objectContaining({ request: 'lost-apply', completed: true, version: app.current.version }))
  lost = 'save'
  rejected = 'save'
  await app.clickAction('Save Example')
  expect(screen.getByText(/Write rejected/)).toBeTruthy()
  expect(screen.getByText('Examples *')).toBeTruthy()
  rejected = ''
  snapshotUnavailable = true
  await app.clickAction('Save Example')
  await screen.findByText(/Snapshot temporarily unavailable/)
  expect(exampleLibraryButton().disabled).toBe(true)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(true)
  snapshotUnavailable = false
  await app.clickAction('Retry')
  expect(screen.queryByText('Examples *')).toBeNull()
  lost = 'extract'
  await app.clickAction('Save Template')
  expect(screen.queryByText('Template *')).toBeNull()
  lost = 'open'
  vi.mocked(open).mockResolvedValue('other.example')
  await chooseExampleFile()
  await expectCurrentExample('Recovered Example')
  expect(screen.queryByText(/Committed reply lost/)).toBeNull()
  expect(writes.map(w => w.action)).toEqual(['create', 'apply', 'save', 'save', 'extract', 'open'])
  expect(new Set(writes.map(w => w.request)).size).toBe(writes.length)
  expect(runCalls()).toHaveLength(0)
})

test('Example save can retry as soon as the failure reaches the editor', async () => {
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  vi.mocked(save).mockRejectedValueOnce(Error('Write failed'))
  const submit = (request: string) => exampleEvents.get('example-submit')!({
    payload: { version: app.current.version, action: 'save', request, draft: null },
  })
  vi.mocked(emitTo).mockImplementation(async (_, event, data) => {
    if (event === 'example-finish' && (data as { request: string }).request === 'first') submit('retry')
  })
  await act(async () => submit('first'))
  expect(save).toHaveBeenCalledTimes(2)
  expect(app.current.saved).toBe(true)
  expect(emitTo).toHaveBeenCalledWith('example-editor', 'example-finish',
    expect.objectContaining({ request: 'retry', completed: true }))
})

test('Example applies do not mark changed execution resources as a saved standalone Template', async () => {
  const app = await mountSerialExample()
  const { clickAction, apply, wire, file, pending } = app
  await clickAction('Create Example')
  await clickAction('Switch theme to Light')
  expect(emitTo).toHaveBeenCalledWith('example-editor', 'example-theme', 'light')
  expect(emitTo).toHaveBeenCalledWith('example-viewer', 'example-theme', 'light')
  await clickAction('Switch theme to Dark')
  await clickAction('Switch theme to System')
  await clickAction('Save Template')
  expect(screen.queryByText('Template *')).toBeNull()
  const submittedVersion = app.current.version
  await apply({ ...wire, manifest: { ...wire.manifest, title: 'Teaching only' } }, 'teaching')
  const receipt = vi.mocked(emitTo).mock.calls.find(([, event, data]) =>
    event === 'example-finish' && (data as { request: string }).request === 'teaching')
  expect(receipt?.[2]).toMatchObject({ version: app.current.version, completed: true })
  vi.mocked(emitTo).mockClear()
  await act(async () => exampleEvents.get('example-submit')!({
    payload: { version: submittedVersion, action: 'status', request: 'teaching', draft: null },
  }))
  expect(emitTo).toHaveBeenCalledWith('example-editor', 'example-finish', receipt![2])
  expect(screen.queryByText('Template *')).toBeNull()
  const changed = { ...app.current.draft, files: { 'resources/send.bin': { ...file, token: 2 } } }
  await apply(changed, 'resource')
  expect(screen.getByText('Template *')).toBeTruthy()
  await clickAction('Save Example')
  expect(screen.getByText('Template *')).toBeTruthy()
  await clickAction('Save Template')
  expect(screen.queryByText('Template *')).toBeNull()
  // A main-window standalone save must not silently bypass the Editor's
  // pending resource replacement or report success after cancellation.
  pending({ ...app.current.draft, files: { 'resources/send.bin': { ...file, token: 3 } } })
  const extracts = () => vi.mocked(invoke).mock.calls.filter(([command, args]) =>
    command === 'example_change' && (args as { change: { action: string } }).change.action === 'extract',
  )
  const before = extracts().length
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  await clickAction('Save Template')
  expect(extracts()).toHaveLength(before)
  expect(app.current.draft.files['resources/send.bin'].token).toBe(2)
  vi.mocked(message).mockResolvedValueOnce('Apply')
  await clickAction('Save Template')
  expect(extracts()).toHaveLength(before + 1)
  expect(app.current.draft.files['resources/send.bin'].token).toBe(3)
  expect(screen.queryByText('Template *')).toBeNull()
  expect(screen.getByText('Examples *')).toBeTruthy()
  pending(null)
  vi.mocked(emitTo).mockImplementation(async () => {})
  await clickAction('Show Example')
  await clickAction('Undock')
  expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull()
  await act(async () => exampleEvents.get('example-viewer-action')!({ payload: { action: 'hide', epoch: 1 } }))
  await screen.findByRole('button', { name: 'Show Example' })
  expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull()
  await clickAction('Show Example')
  await clickAction('Undock')
  await act(async () => exampleEvents.get('example-viewer-action')!({ payload: { action: 'hide', epoch: 1 } }))
  expect(screen.queryByRole('button', { name: 'Show Example' })).toBeNull()
  await act(async () => exampleEvents.get('example-viewer-action')!({ payload: { action: 'dock', epoch: 2 } }))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(runCalls()).toHaveLength(0)
})

test('loading an Example defers tool queries until Setup and protects a removed chart before publishing', async () => {
  const original = vi.mocked(invoke).getMockImplementation()!
  const loaded = backgroundDraft(1)
  loaded.tool_instances = [{ id: 'scopes-1', tool: 'scopes', setup: {} }, ...backgroundDraft(1).tool_instances]
  const chart = chartPanelToSavedChart(addBackgroundChartPanel([], 'background-1')[0])
  loaded.output_views = { charts: [{ ...chart, id: 'chart-1' }] }
  const document = JSON.stringify({ version: 1, identities: exampleIdentities(loaded), components: [
    { id: 'ref', content: { type: 'chart-reference', props: { chart_id: 'chart-1', fields: ['title'], note: '' } } },
  ] })
  const changes: string[] = []
  let template = JSON.stringify(loaded)
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_window') return false
    if (command === 'example_dependencies') return []
    if (command === 'get_scopes_capabilities') return { analog_channels: 4, check_error_supported: true }
    if (command !== 'example_change') return original(command, args)
    const { change } = args as { change: { action: string; template?: string } }
    changes.push(change.action)
    template = change.template ?? template
    return {
      version: { session: 1, revision: changes.length }, template, saved: true, warnings: [],
      draft: { manifest: { id: 'demo', title: 'Demo' }, files: {}, document },
    }
  })
  await mount()
  await selectLive()
  tab('Setup')
  vi.mocked(invoke).mockClear()
  vi.mocked(open).mockResolvedValue('demo.example')
  const click = async (name: string) => {
    if (name in exampleActionLabels) return clickExampleAction(name)
    await act(async () => fireEvent.click(screen.getByRole('button', { name })))
  }
  await chooseExampleFile()
  await expectCurrentExample('Demo')
  await click('Edit Example')
  const queries = () => vi.mocked(invoke).mock.calls.map(([name]) => name)
    .filter(name => /capabilities|error_queue|preflight|run_workflow|list_resources|get_tool_status/.test(name))
  expect(queries()).toEqual([])
  tab('Setup')
  await waitFor(() => expect(queries()).toContain('get_scopes_capabilities'))
  tab('Workflow')
  fireEvent.click(runButton('Simulation'))
  await finish(85)
  expect(runCalls()[0][1]).toMatchObject({ exampleVersion: { session: 1, revision: 1 } })
  tab('Output')
  expect(screen.getByRole<HTMLInputElement>('checkbox', { name: 'Save charts with template' }).checked).toBe(true)
  const saveCharts = () => screen.getByRole<HTMLInputElement>('checkbox', { name: 'Save charts with template' })
  const settings = () => within(screen.getByRole('region', { name: 'Charts' }))
  const addChart = () => settings().getByRole<HTMLButtonElement>('button', { name: '+ Add Chart' })
  const removeChart = () => settings().getByRole<HTMLButtonElement>('button', { name: 'Remove Chart 1' })
  const allChartControlsDisabled = () => [
    ...screen.getAllByRole<HTMLButtonElement>('button', { name: '+ Add Chart' }),
    ...screen.getAllByRole<HTMLButtonElement>('button', { name: 'Remove Chart 1' }),
  ].every(control => control.matches(':disabled'))
  // Save Template owns the same transaction while its destination picker is pending.
  const destination = deferred<string | null>()
  vi.mocked(save).mockReturnValueOnce(destination.promise)
  await click('Save Template')
  expect(saveCharts().matches(':disabled')).toBe(true)
  expect(addChart().matches(':disabled')).toBe(true)
  expect(removeChart().matches(':disabled')).toBe(true)
  expect(allChartControlsDisabled()).toBe(true)
  await act(async () => destination.resolve(null))
  expect(saveCharts().matches(':disabled')).toBe(false)
  expect(addChart().matches(':disabled')).toBe(false)
  expect(removeChart().matches(':disabled')).toBe(false)
  expect(changes).toEqual(['open'])

  // Keep the Chart warning pending during Save Example. Neither the persisted
  // checkbox nor the chart list may be changed by another main-window action.
  const warning = deferred<boolean>()
  vi.mocked(confirm).mockClear().mockReturnValueOnce(warning.promise)
  fireEvent.click(saveCharts())
  await click('Save Example')
  expect(confirm).toHaveBeenCalledTimes(1)
  expect(saveCharts().matches(':disabled')).toBe(true)
  expect(addChart().matches(':disabled')).toBe(true)
  expect(removeChart().matches(':disabled')).toBe(true)
  expect(allChartControlsDisabled()).toBe(true)
  fireEvent.click(saveCharts())
  fireEvent.click(removeChart())
  await act(async () => warning.resolve(false))
  expect(saveCharts().checked).toBe(false)
  expect(saveCharts().matches(':disabled')).toBe(false)
  expect(removeChart().matches(':disabled')).toBe(false)
  expect(changes).toEqual(['open'])
  fireEvent.click(screen.getByLabelText('Save charts with template'))
  await act(async () => fireEvent.click(removeChart()))
  vi.mocked(confirm).mockClear().mockResolvedValueOnce(false)
  await click('Save Example')
  expect(confirm).toHaveBeenCalledTimes(1)
  expect(changes).toEqual(['open'])
  expect(JSON.parse(template).output_views.charts[0].id).toBe('chart-1')
  await click('Save Example')
  expect(changes).toEqual(['open', 'apply', 'save'])
  expect(JSON.parse(template).output_views.charts).toEqual([])
  await click('Save Example')
  expect(confirm).toHaveBeenCalledTimes(2)
})

test('Example Charts use Output after Run, preserve IDs and scroll without opening settings', async () => {
  // This case exercises native-window events, unlike the browser-only tests.
  resultCharts.real = true
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  vi.mocked(emitTo).mockResolvedValue(undefined)
  const original = vi.mocked(invoke).getMockImplementation()!
  const loaded = structuredClone(draft)
  loaded.workflow.steps = [
    { id: 'out-a', type: 'output', name: 'Voltage', page: 'Results', value: { source: 'literal', value: 1 } },
    { id: 'out-b', type: 'output', name: 'Current', page: 'Results', value: { source: 'literal', value: 2 } },
  ]
  const initialChart = chartPanelToSavedChart(addChartPanel([], 'Results', ['Voltage'])[0])
  loaded.output_views = { charts: [
    { ...initialChart, id: 'chart-a', title: 'Chart A' },
    { ...initialChart, id: 'chart-b', title: 'Chart B' },
  ] }
  const document = JSON.stringify({ version: 1, identities: exampleIdentities(loaded), components: [
    { id: 'ref-a', content: { type: 'chart-reference', props: { chart_id: 'chart-a', fields: ['title'], note: 'Teaching chart A' } } },
  ] })
  let template = JSON.stringify(loaded)
  let revision = 0
  let session = 0
  let current: Snapshot = { version: { session: 0, revision: 0 }, template: null, draft: null, saved: true, warnings: [] }
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'get_last_run_chart_series') {
      const { runId, page, outputs, startRow } = args as { runId: number; page: string; outputs: string[]; startRow: number }
      return { run_id: runId, page, start_row: startRow, row_count: 1,
        series: Object.fromEntries(outputs.map(name => [name, [runId === 89 ? 2 : 1]])) }
    }
    if (command === 'save_chart_png') return undefined
    if (command === 'example_snapshot') return current
    if (command === 'example_references') return undefined
    if (command === 'example_window') return false
    if (command === 'example_dependencies') return []
    if (command !== 'example_change') return original(command, args)
    const { change } = args as { change: { action: string; template?: string } }
    if (change.action === 'open') session++
    template = change.template ?? template
    current = { version: { session, revision: ++revision }, template, saved: true, warnings: [],
      draft: { manifest: { id: 'demo', title: 'Demo', category: '', description: '', language: 'en', tags: [], difficulty: 'beginner' }, files: {}, document } }
    return current
  })
  await mount()
  vi.mocked(open).mockResolvedValue('demo.example')
  const click = async (name: string) => {
    if (name in exampleActionLabels) return clickExampleAction(name)
    await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name }).disabled).toBe(false))
    await act(async () => fireEvent.click(screen.getByRole('button', { name })))
  }
  await chooseExampleFile()
  await expectCurrentExample('Demo')
  const settings = () => within(screen.getByRole('region', { name: 'Charts' }))
  const chart = (number: number) => within(settings().getByRole('region', { name: `Chart ${number}` }))
  const dialog = () => within(screen.getByRole('dialog', { name: 'Chart Settings' }))
  const type = () => dialog().getByLabelText<HTMLSelectElement>('Chart type')
  const title = () => dialog().getByLabelText<HTMLInputElement>('Chart title')
  const apply = () => fireEvent.click(dialog().getByRole('button', { name: 'Apply' }))
  const cancel = () => fireEvent.click(dialog().getByRole('button', { name: 'Cancel' }))
  const openSettings = (number: number) => fireEvent.click(chart(number).getByRole('button', { name: 'Settings' }))
  const locate = async (id: string, version = { session, revision }, kind: 'step' | 'tool' | 'chart' = 'chart') => {
    await act(async () => exampleEvents.get('example-locate')!({ payload: { version, target: { kind, id } } }))
  }

  await locate('chart-a')
  const output = () => within(screen.getByRole('tabpanel', { name: 'Output' }))
  expect(output().getByText('Run the Workflow to view its outputs.')).toBeTruthy()
  expect(output().queryByRole('button', { name: '+ Add Chart' })).toBeNull()
  expect(output().queryByRole('region', { name: 'Template Chart settings' })).toBeNull()
  expect(screen.queryByRole('dialog', { name: 'Chart Settings' })).toBeNull()
  expect(runCalls()).toHaveLength(0)
  expect(within(screen.getByText('Teaching chart A').closest('section')!).getByText('Chart A')).toBeTruthy()

  const run = async (id: number, outputNames = ['Voltage', 'Current']) => {
    state.run = deferred<RunMetadataDto>()
    tab('Workflow')
    fireEvent.click(runButton('Simulation'))
    const result = metadata(id)
    result.pages[0].numeric_outputs = outputNames
    result.pages[0].output_names = outputNames
    await act(async () => state.run.resolve(result))
    tab('Output')
  }
  await run(87)
  expect(output().getAllByRole('region', { name: 'Charts' })).toHaveLength(1)
  expect(output().getAllByLabelText('Save charts with template')).toHaveLength(1)
  const saveCharts = () => output().getByRole<HTMLInputElement>('checkbox', { name: 'Save charts with template' })
  const voltage = () => chart(1).getByRole<HTMLInputElement>('checkbox', { name: 'Voltage' })
  expect(voltage().disabled).toBe(true)
  fireEvent.click(saveCharts())
  expect(saveCharts().checked).toBe(false)
  expect(voltage().disabled).toBe(false)
  fireEvent.click(voltage())
  expect(voltage().checked).toBe(false)
  fireEvent.click(voltage())
  fireEvent.click(saveCharts())
  expect(voltage().disabled).toBe(true)
  const scroll = vi.fn()
  const slot = screen.getByRole('region', { name: 'Chart 1' }).closest('[data-example-chart]')!
  Object.defineProperty(slot, 'scrollIntoView', { value: scroll })
  fireEvent.click(chart(1).getByRole('button', { name: 'Collapse Chart 1' }))
  fireEvent.click(settings().getByRole('button', { name: 'Collapse Charts' }))
  await locate('chart-a')
  expect(settings().getByRole('button', { name: 'Collapse Charts' })).toBeTruthy()
  expect(chart(1).getByRole('button', { name: 'Collapse Chart 1' })).toBeTruthy()
  expect(scroll).toHaveBeenCalledTimes(1)
  expect(screen.queryByRole('dialog', { name: 'Chart Settings' })).toBeNull()

  fireEvent.click(settings().getByRole('button', { name: '+ Add Chart' }))
  openSettings(3)
  fireEvent.change(type(), { target: { value: 'histogram' } })
  fireEvent.change(title(), { target: { value: 'New Histogram' } })
  apply()
  expect(chart(3).getByRole<HTMLInputElement>('radio', { name: 'Current' }).checked).toBe(true)

  openSettings(1)
  expect(dialog().getByRole<HTMLOptionElement>('option', { name: 'Combo' }).disabled).toBe(true)
  cancel()
  fireEvent.click(chart(1).getByRole('checkbox', { name: 'Current' }))
  openSettings(1)
  fireEvent.change(type(), { target: { value: 'combo' } })
  fireEvent.change(title(), { target: { value: 'Edited A' } })
  const step = exampleIdentities(loaded).find(identity => identity.kind === 'step')!
  await locate(step.id, { session, revision }, 'step')
  await locate('chart-b')
  expect(title().value).toBe('Edited A')
  expect(screen.getByText('Wait for the current operation to finish.')).toBeTruthy()
  apply()
  expect(screen.queryByRole('dialog', { name: 'Chart Settings' })).toBeNull()
  expect(chart(1).getByRole<HTMLInputElement>('checkbox', { name: 'Voltage' }).disabled).toBe(true)
  expect(within(screen.getByText('Teaching chart A').closest('section')!).getByText('Edited A')).toBeTruthy()

  const destination = deferred<string | null>()
  vi.mocked(save).mockReturnValueOnce(destination.promise)
  await clickExampleAction('Save Example')
  await waitFor(() => expect(exampleLibraryButton().disabled).toBe(true))
  await locate(step.id, { session, revision }, 'step')
  await locate('chart-a')
  expect(screen.getByRole('tab', { name: 'Output' }).getAttribute('aria-selected')).toBe('true')
  expect(scroll).toHaveBeenCalledTimes(1)
  await act(async () => destination.resolve(null))
  await click('Save Example')
  const charts = (JSON.parse(template) as WorkflowDraft).output_views!.charts
  expect(charts[0]).toMatchObject({ id: 'chart-a', title: 'Edited A', type: 'combo', outputs: ['Voltage', 'Current'] })
  expect(charts[1]).toMatchObject({ id: 'chart-b', title: 'Chart B' })
  expect(charts[2]).toMatchObject({ title: 'New Histogram', type: 'histogram' })
  expect(new Set(charts.map(item => item.id)).size).toBe(3)
  expect(charts[2].id).toBeTruthy()

  await click('Clear Last Run')
  await locate('chart-a')
  expect(output().getByText('No run results yet.')).toBeTruthy()
  expect(output().queryByRole('region', { name: 'Charts' })).toBeNull()
  expect(runCalls()).toHaveLength(1)
  expect(within(screen.getByText('Teaching chart A').closest('section')!).getByText('Edited A')).toBeTruthy()

  const previousVersion = { session, revision }
  await chooseExampleFile()
  await waitFor(() => expect(session).toBe(previousVersion.session + 1))
  tab('Workflow')
  await locate('chart-b', previousVersion)
  await locate('missing')
  expect(screen.getByRole('tab', { name: 'Workflow' }).getAttribute('aria-selected')).toBe('true')
  await run(88)
  openSettings(1)
  expect(title().value).toBe('Edited A')
  cancel()
  openSettings(3)
  expect(title().value).toBe('New Histogram')
  cancel()

  openSettings(2)
  fireEvent.change(type(), { target: { value: 'scatter' } })
  fireEvent.click(dialog().getByRole('tab', { name: 'Series' }))
  fireEvent.change(dialog().getByLabelText('X source'), { target: { value: 'Current' } })
  apply()
  tab('Workflow')
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, out-b$/ }))
  fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'NewCurrent' } })
  tab('Output')
  expect(chart(2).getByText('The Last Run does not contain all selected Chart data.')).toBeTruthy()
  openSettings(2)
  fireEvent.click(dialog().getByRole('tab', { name: 'Series' }))
  const xSource = dialog().getByLabelText<HTMLSelectElement>('X source')
  expect(xSource.value).toBe('Current')
  expect(dialog().getByRole<HTMLOptionElement>('option', { name: 'Current (Reference unavailable)' }).disabled).toBe(true)
  fireEvent.change(xSource, { target: { value: '' } })
  apply()
  expect(chart(2).queryByText('The Last Run does not contain all selected Chart data.')).toBeNull()
  expect(screen.getByRole('region', { name: 'Chart 2' }).closest('[data-example-chart]')?.getAttribute('data-example-chart')).toBe('chart-b')

  tab('Workflow')
  fireEvent.change(screen.getByLabelText('Page name'), { target: { value: 'Revised Results' } })
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, out-a$/ }))
  fireEvent.change(screen.getByLabelText('Page name'), { target: { value: 'Revised Results' } })
  tab('Output')
  fireEvent.change(chart(2).getByLabelText('Reassign source'), { target: { value: 'Revised Results' } })
  expect(chart(2).getByText('Page: Revised Results')).toBeTruthy()
  fireEvent.click(saveCharts())
  expect(saveCharts().checked).toBe(false)
  expect(chart(2).getByText('Page: Revised Results')).toBeTruthy()
  expect(settings().getByText('Charts: 3 / 8')).toBeTruthy()
  expect(chart(2).getByText('The Last Run does not contain all selected Chart data.')).toBeTruthy()
  expect(chart(2).queryByRole('img')).toBeNull()
  expect(chart(2).getByRole<HTMLButtonElement>('button', { name: 'Export PNG' }).disabled).toBe(true)
  const revisedOutput = () => chart(2).getByRole<HTMLInputElement>('checkbox', { name: 'Voltage' })
  expect(revisedOutput().checked).toBe(true)
  expect(revisedOutput().disabled).toBe(false)
  fireEvent.click(revisedOutput())
  expect(revisedOutput().checked).toBe(false)
  fireEvent.click(revisedOutput())
  openSettings(2)
  fireEvent.change(title(), { target: { value: 'Reassigned Chart B' } })
  apply()
  fireEvent.click(saveCharts())
  expect(revisedOutput().disabled).toBe(true)
  expect(screen.getByRole('region', { name: 'Chart 2' }).closest('[data-example-chart]')?.getAttribute('data-example-chart')).toBe('chart-b')
  openSettings(2)
  expect(title().value).toBe('Reassigned Chart B')
  cancel()
  expect(invoke).not.toHaveBeenCalledWith('get_last_run_chart_series', expect.objectContaining({ page: 'Revised Results' }))

  fireEvent.click(saveCharts())
  tab('Workflow')
  fireEvent.change(screen.getByLabelText('Page name'), { target: { value: 'Auxiliary' } })
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, out-b$/ }))
  fireEvent.change(screen.getByLabelText('Page name'), { target: { value: 'Results' } })
  fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'Voltage' } })
  tab('Output')
  fireEvent.change(chart(2).getByLabelText('Reassign source'), { target: { value: 'Results' } })
  expect(chart(2).getByText('Page: Results')).toBeTruthy()
  expect(chart(2).getByText('The Last Run does not contain all selected Chart data.')).toBeTruthy()
  expect(chart(2).queryByRole('img')).toBeNull()
  const exportReassigned = () => chart(2).getByRole<HTMLButtonElement>('button', { name: 'Export PNG' })
  expect(exportReassigned().disabled).toBe(true)
  expect(chart(1).getByRole('checkbox', { name: 'Current' })).toBeTruthy()

  await run(89, ['Voltage'])
  await waitFor(() => expect(chart(2).getByRole('img', { name: 'scatter chart' })).toBeTruthy())
  expect(invoke).toHaveBeenCalledWith('get_last_run_chart_series', expect.objectContaining({
    runId: 89, page: 'Results', outputs: ['Voltage'],
  }))
  expect(exportReassigned().disabled).toBe(false)
  vi.mocked(save).mockResolvedValueOnce('reassigned.png')
  await act(async () => fireEvent.click(exportReassigned()))
  expect(invoke).toHaveBeenCalledWith('save_chart_png', expect.objectContaining({ destinationPath: 'reassigned.png' }))

  fireEvent.click(chart(2).getByRole('button', { name: 'Remove Chart 2' }))
  expect(settings().getByText('Charts: 2 / 8')).toBeTruthy()
  expect(settings().queryByRole('region', { name: 'Chart 3' })).toBeNull()
}, 20_000)


// B06/B09/B10/B12 for charts: title/expand follow by saved Chart ID to
// the first visible reference (switcher reaches the second), collapse,
// chart settings/output edits and plot operations do not, an unmatched
// new chart does not move the reader, and reader navigation expands the
// chart programmatically without bouncing back. Existing Example Chart
// coverage exercised locate only, never forward follow.
test('Auto Follow follows chart title and expansion by saved chart ID', async () => {
  resultCharts.real = true
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  vi.mocked(emitTo).mockResolvedValue(undefined)
  const original = vi.mocked(invoke).getMockImplementation()!
  const loaded = structuredClone(draft)
  loaded.workflow.steps = [
    { id: 'out-a', type: 'output', name: 'Voltage', page: 'Results', value: { source: 'literal', value: 1 } },
    { id: 'out-b', type: 'output', name: 'Current', page: 'Results', value: { source: 'literal', value: 2 } },
  ]
  const initialChart = chartPanelToSavedChart(addChartPanel([], 'Results', ['Voltage'])[0])
  loaded.output_views = { charts: [
    { ...initialChart, id: 'chart-a', title: 'Chart A' },
    { ...initialChart, id: 'chart-b', title: 'Chart B' },
  ] }
  const heading = (id: string, text: string) => ({ id, content: { type: 'heading', props: { level: 1, text, alignment: 'left' } } })
  const chartRef = (id: string, chartId: string) => ({ id, content: { type: 'chart-reference',
    props: { chart_id: chartId, fields: ['title'], note: '' } } })
  const document = JSON.stringify({ version: 1, identities: exampleIdentities(loaded), components: [
    heading('h-a1', 'Chart A first'), chartRef('ref-a1', 'chart-a'),
    heading('h-a2', 'Chart A second'), chartRef('ref-a2', 'chart-a'),
    heading('h-b', 'Chart B teaching'), chartRef('ref-b', 'chart-b'),
    heading('h-later', 'Later reading'),
  ] })
  let session = 0, revision = 0
  let current: Snapshot = { version: { session: 0, revision: 0 }, template: null, draft: null, saved: true, warnings: [] }
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'get_last_run_chart_series') {
      const { runId, page, outputs, startRow } = args as { runId: number; page: string; outputs: string[]; startRow: number }
      return { run_id: runId, page, start_row: startRow, row_count: 1,
        series: Object.fromEntries(outputs.map(name => [name, [1]])) }
    }
    if (command === 'example_snapshot') return current
    if (command === 'example_references') return undefined
    if (command === 'example_window') return false
    if (command === 'example_dependencies') return []
    if (command !== 'example_change') return original(command, args)
    const { change, request } = args as { change: { action: string; template?: string }; request: string }
    if (change.action === 'open') session++
    current = { version: { session, revision: ++revision }, reading_id: request,
      template: change.template ?? JSON.stringify(loaded), saved: true, warnings: [],
      draft: { manifest: { id: 'demo', title: 'Demo', category: '', description: '', language: 'en', tags: [], difficulty: 'beginner' },
        files: {}, document } }
    return current
  })
  await mount()
  const chapter = (name: string) => screen.getByRole('button', { name }).getAttribute('aria-current')
  const readLater = () => fireEvent.click(screen.getByRole('button', { name: 'Later reading' }))
  vi.mocked(open).mockResolvedValue('demo.example')
  await chooseExampleFile()
  await waitFor(() => expect(autoFollowToggle().checked).toBe(true))
  readLater()

  // No run yet: reader navigation keeps the existing prompt and place.
  fireEvent.click(screen.getAllByRole('button', { name: 'Go to Chart' })[0])
  expect(screen.getByRole('tab', { name: 'Output' }).getAttribute('aria-selected')).toBe('true')
  expect(screen.getByText('Run the Workflow to view its outputs.')).toBeTruthy()
  expect(chapter('Later reading')).toBe('true')

  tab('Workflow')
  fireEvent.click(runButton('Simulation'))
  const result = metadata(87)
  result.pages[0].numeric_outputs = ['Voltage', 'Current']
  result.pages[0].output_names = ['Voltage', 'Current']
  await act(async () => state.run.resolve(result))
  tab('Output')
  const charts = () => within(screen.getByRole('region', { name: 'Charts' }))
  const chart = (number: number) => within(charts().getByRole('region', { name: `Chart ${number}` }))

  fireEvent.click(chart(1).getByRole('button', { name: 'Chart 1' }))
  expect(chapter('Chart A first')).toBe('true')
  const choices = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Other references' })
  expect(Array.from(choices.options).map(option => option.value)).toEqual(['', 'ref-a1', 'ref-a2'])
  fireEvent.change(choices, { target: { value: 'ref-a2' } })
  expect(chapter('Chart A second')).toBe('true')
  fireEvent.click(chart(1).getByRole('button', { name: 'Collapse Chart 1' }))
  expect(chapter('Chart A second')).toBe('true')
  readLater()
  fireEvent.click(chart(1).getByRole('button', { name: 'Expand Chart 1' }))
  expect(chapter('Chart A first')).toBe('true')
  fireEvent.click(chart(1).getByRole('button', { name: 'Collapse Chart 1' }))
  readLater()
  fireEvent.click(chart(1).getByRole('button', { name: 'Chart 1' }))
  expect(chart(1).getByRole('button', { name: 'Collapse Chart 1' })).toBeTruthy()
  expect(chapter('Chart A first')).toBe('true')

  // Chart settings, output selection and plot operations stay quiet.
  readLater()
  fireEvent.click(chart(1).getByRole('button', { name: 'Settings' }))
  const dialog = within(screen.getByRole('dialog', { name: 'Chart Settings' }))
  fireEvent.change(dialog.getByLabelText('Chart title'), { target: { value: 'Edited A' } })
  fireEvent.click(dialog.getByRole('button', { name: 'Apply' }))
  expect(chapter('Later reading')).toBe('true')
  const saveCharts = charts().getByRole<HTMLInputElement>('checkbox', { name: 'Save charts with template' })
  fireEvent.click(saveCharts)
  fireEvent.click(chart(1).getByRole('checkbox', { name: 'Current' }))
  const plot = chart(1).getByRole('img', { name: 'line chart' })
  fireEvent.wheel(plot, { deltaY: -100 })
  fireEvent.pointerDown(plot, { clientX: 10, clientY: 10 })
  fireEvent.pointerMove(plot, { clientX: 40, clientY: 10 })
  fireEvent.doubleClick(plot)
  expect(chapter('Later reading')).toBe('true')

  // Session-only charts remain operable, but their references are unavailable.
  expect(screen.getByText('Reference unavailable: chart-b')).toBeTruthy()
  expect(screen.queryByLabelText('Other references')).toBeNull()
  fireEvent.click(chart(2).getByRole('button', { name: 'Chart 2' }))
  expect(chapter('Later reading')).toBe('true')
  fireEvent.click(chart(2).getByRole('button', { name: 'Collapse Chart 2' }))
  fireEvent.click(chart(2).getByRole('button', { name: 'Expand Chart 2' }))
  expect(chapter('Later reading')).toBe('true')

  fireEvent.click(saveCharts)
  expect(screen.queryByText('Reference unavailable: chart-b')).toBeNull()
  expect(chapter('Later reading')).toBe('true')
  fireEvent.click(chart(2).getByRole('button', { name: 'Chart 2' }))
  expect(chapter('Chart B teaching')).toBe('true')
  readLater()
  fireEvent.click(charts().getByRole('button', { name: '+ Add Chart' }))
  fireEvent.click(chart(3).getByRole('button', { name: 'Chart 3' }))
  expect(chapter('Later reading')).toBe('true')
  expect(screen.queryByLabelText('Other references')).toBeNull()

  // Turning follow off stops charts too; re-enabling follows again (B02).
  fireEvent.click(autoFollowToggle())
  fireEvent.click(chart(2).getByRole('button', { name: 'Chart 2' }))
  expect(chapter('Later reading')).toBe('true')
  fireEvent.click(autoFollowToggle())
  fireEvent.click(chart(2).getByRole('button', { name: 'Chart 2' }))
  expect(chapter('Chart B teaching')).toBe('true')
  readLater()

  // Reader navigation expands the chart without bouncing back (B09).
  fireEvent.click(chart(1).getByRole('button', { name: 'Collapse Chart 1' }))
  fireEvent.click(screen.getAllByRole('button', { name: 'Go to Chart' })[0])
  expect(chart(1).getByRole('button', { name: 'Collapse Chart 1' })).toBeTruthy()
  expect(chapter('Later reading')).toBe('true')
  if (current.reading_id) localStorage.removeItem('example-reading-session-' + current.reading_id)
}, 20000)

test('Example Background Chart source changes keep the Last Run Dataset and query range compatible', async () => {
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  vi.mocked(emitTo).mockResolvedValue(undefined)
  const original = vi.mocked(invoke).getMockImplementation()!
  const loaded = backgroundDraft(3)
  loaded.tool_instances[1] = { id: 'scopes-1', tool: 'scopes', setup: {} }
  loaded.backgrounds![1] = { ...loaded.backgrounds![1], tool_instance_id: 'scopes-1',
    scopes_measurements: [{ id: 'ch1_frequency', channel: 1, item: 'frequency' }, { id: 'ch2_vpp', channel: 2, item: 'vpp' }],
    scopes_interval_seconds: 1 }
  loaded.workflow.steps.unshift({ type: 'background', id: 'on-two', background_id: 'background-2', action: 'worker-on', capture: true })
  const initialChart = chartPanelToSavedChart(addBackgroundChartPanel([], 'background-1')[0])
  loaded.output_views = { charts: [{ ...initialChart, id: 'chart-a', title: 'Capture chart' }] }
  const document = JSON.stringify({ version: 1, identities: exampleIdentities(loaded), components: [
    { id: 'h-capture', content: { type: 'heading', props: { level: 1, text: 'Capture teaching', alignment: 'left' } } },
    { id: 'ref-a', content: { type: 'chart-reference', props: { chart_id: 'chart-a', fields: ['source'], note: 'Teaching capture chart' } } },
    { id: 'h-later', content: { type: 'heading', props: { level: 1, text: 'Later reading', alignment: 'left' } } },
  ] })
  let template = JSON.stringify(loaded)
  let current: Snapshot = { version: { session: 0, revision: 0 }, template: null, draft: null, saved: true, warnings: [] }
  const datasetSources = new Map([['a-1', 'background-1'], ['a-2', 'background-1'], ['b-1', 'background-2']])
  const capturedFields = ['ch1_frequency', 'ch2_vpp']
  type ChartQuery = { backgroundId: string; datasetId: string; query: { field: string; x_axis: string; range: { min: number; max: number } | null } }
  const queries = () => vi.mocked(invoke).mock.calls.filter(([name]) => name === 'get_background_chart_series').map(([, args]) => args as ChartQuery)
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'get_scopes_capabilities') return { analog_channels: 4, direct_measurement_items: ['frequency', 'vpp'], check_error_supported: true }
    if (command === 'example_snapshot') return current
    if (command === 'example_references') return undefined
    if (command === 'example_window') return false
    if (command === 'example_dependencies') return []
    if (command === 'example_change') {
      const { change } = args as { change: { action: string; template?: string } }
      template = change.template ?? template
      current = { version: { session: change.action === 'open' ? current.version.session + 1 : current.version.session, revision: current.version.revision + 1 },
        template, saved: true, warnings: [],
        draft: { manifest: { id: 'demo', title: 'Demo', category: '', description: '', language: 'en', tags: [], difficulty: 'beginner' }, files: {}, document } }
      return current
    }
    if (command === 'get_background_output') {
      const result = await original(command, args) as BackgroundOutputData
      return { ...result, datasets: [...datasetSources].map(([id, background_id]) => ({ ...result.datasets[0], id, background_id,
        ...(background_id === 'background-2' ? { tool_kind: 'scopes', fields: [...capturedFields] } : {}) })) }
    }
    if (command === 'get_background_chart_series') {
      const { backgroundId, datasetId } = args as ChartQuery
      if (datasetSources.get(datasetId) !== backgroundId) throw Error('Dataset does not belong to the selected Background')
      const { field } = (args as ChartQuery).query
      if (backgroundId === 'background-2' && !capturedFields.includes(field)) throw Error('Unknown Scopes Measurement Field')
    }
    return original(command, args)
  })
  await mount()
  vi.mocked(open).mockResolvedValue('demo.example')
  const action = async (name: string) => {
    if (name in exampleActionLabels) return clickExampleAction(name)
    await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name }).disabled).toBe(false))
    await act(async () => fireEvent.click(screen.getByRole('button', { name })))
  }
  await chooseExampleFile()
  await expectCurrentExample('Demo')
  tab('Workflow')
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  const identities = exampleIdentities(loaded)
  const stepId = identities.find(identity => identity.kind === 'step')!.id
  const toolId = identities.find(identity => identity.kind === 'tool')!.id
  const locate = async (kind: 'step' | 'tool' | 'chart', id: string) => {
    await act(async () => exampleEvents.get('example-locate')!({ payload: { version: current.version, target: { kind, id } } }))
  }
  await locate('chart', 'chart-a')
  expect(screen.getByRole('tab', { name: 'Output' }).getAttribute('aria-selected')).toBe('true')
  expect(screen.queryByRole('dialog', { name: 'Chart Settings' })).toBeNull()
  await locate('step', stepId)
  expect(screen.getByRole('tab', { name: 'Workflow' }).getAttribute('aria-selected')).toBe('true')
  expect(runCalls()).toHaveLength(1)
  await finish(86)
  tab('Output')
  const chart = () => within(screen.getByRole('region', { name: 'Chart 1' }))
  const sourceDialog = () => {
    fireEvent.click(chart().getByRole('button', { name: 'Source settings' }))
    return within(screen.getByRole('dialog', { name: 'Source settings' }))
  }
  const remainsOnOutput = () => expect(screen.getByRole('tab', { name: 'Output' }).getAttribute('aria-selected')).toBe('true')
  const chartDialog = () => within(screen.getByRole('dialog', { name: 'Chart Settings' }))
  const chartTitle = () => chartDialog().getByLabelText<HTMLInputElement>('Chart title')
  await waitFor(() => expect(queries().at(-1)).toMatchObject({ backgroundId: 'background-1', datasetId: 'a-2' }))
  // B06 for a Background Chart: title/expand follow by saved Chart ID,
  // collapse does not. Foreground plumbing is covered separately above.
  const chapter = (name: string) => screen.getByRole('button', { name }).getAttribute('aria-current')
  fireEvent.click(screen.getByRole('button', { name: 'Later reading' }))
  fireEvent.click(chart().getByRole('button', { name: 'Chart 1' }))
  expect(chapter('Capture teaching')).toBe('true')
  fireEvent.click(chart().getByRole('button', { name: 'Collapse Chart 1' }))
  expect(chapter('Capture teaching')).toBe('true')
  fireEvent.click(screen.getByRole('button', { name: 'Later reading' }))
  fireEvent.click(chart().getByRole('button', { name: 'Expand Chart 1' }))
  expect(chapter('Capture teaching')).toBe('true')
  // Reader navigation must preserve the settings dialog and its draft.
  fireEvent.click(chart().getByRole('button', { name: 'Settings' }))
  fireEvent.change(chartTitle(), { target: { value: 'Unapplied capture title' } })
  await locate('step', stepId)
  await locate('tool', toolId)
  await locate('chart', 'chart-a')
  remainsOnOutput()
  expect(screen.getAllByRole('dialog', { name: 'Chart Settings' })).toHaveLength(1)
  expect(chartTitle().value).toBe('Unapplied capture title')
  fireEvent.click(chartDialog().getByRole('button', { name: 'Cancel' }))
  fireEvent.click(chart().getByRole('button', { name: 'Settings' }))
  fireEvent.change(chartTitle(), { target: { value: 'Applied Last Run title' } })
  await locate('chart', 'chart-a')
  fireEvent.click(chartDialog().getByRole('button', { name: 'Apply' }))
  expect(screen.queryByRole('dialog', { name: 'Chart Settings' })).toBeNull()
  await locate('chart', 'chart-a')
  expect(screen.queryByRole('dialog', { name: 'Chart Settings' })).toBeNull()
  fireEvent.click(chart().getByRole('button', { name: 'Settings' }))
  expect(chartTitle().value).toBe('Applied Last Run title')
  fireEvent.change(chartTitle(), { target: { value: 'Capture chart' } })
  await locate('step', stepId)
  await locate('tool', toolId)
  const changesBefore = vi.mocked(invoke).mock.calls.filter(([command]) => command === 'example_change').length
  await act(async () => exampleEvents.get('example-submit')!({ payload: {
    request: 'chart-settings-busy', version: current.version, action: 'apply', draft: current.draft,
  } }))
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'example_change')).toHaveLength(changesBefore)
  remainsOnOutput()
  expect(chartTitle().value).toBe('Capture chart')
  fireEvent.click(chartDialog().getByRole('button', { name: 'Apply' }))
  await locate('tool', toolId)
  expect(screen.getByRole('tab', { name: 'Setup' }).getAttribute('aria-selected')).toBe('true')
  await locate('step', stepId)
  expect(screen.getByRole('tab', { name: 'Workflow' }).getAttribute('aria-selected')).toBe('true')
  tab('Output')
  await waitFor(() => expect(queries().at(-1)).toMatchObject({ backgroundId: 'background-1', datasetId: 'a-2' }))
  let dialog = sourceDialog()
  await locate('tool', toolId)
  await locate('chart', 'chart-a')
  remainsOnOutput()
  expect(screen.queryByRole('dialog', { name: 'Chart Settings' })).toBeNull()
  expect(screen.getByRole('dialog', { name: 'Source settings' })).toBeTruthy()
  fireEvent.change(dialog.getByLabelText('Capture Dataset'), { target: { value: 'a-1' } })
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
  await waitFor(() => expect(queries().at(-1)).toMatchObject({ backgroundId: 'background-1', datasetId: 'a-1' }))
  // Exercise the existing ChartPlot viewport callback through the plotting mock.
  fireEvent.doubleClick(chart().getByRole('img', { name: 'line chart' }))
  await waitFor(() => expect(queries().at(-1)?.query.range).toEqual({ min: 1, max: 2 }))
  dialog = sourceDialog()
  fireEvent.change(dialog.getByLabelText('X-axis data'), { target: { value: 'index' } })
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
  await waitFor(() => expect(queries().at(-1)).toMatchObject({ backgroundId: 'background-1', datasetId: 'a-1', query: { x_axis: 'index', range: null } }))
  fireEvent.click(chart().getByRole('button', { name: 'Settings' }))
  fireEvent.click(within(screen.getByRole('dialog', { name: 'Chart Settings' })).getByRole('button', { name: 'Apply' }))
  dialog = sourceDialog()
  expect(dialog.getByLabelText<HTMLSelectElement>('Capture Dataset').value).toBe('a-1')
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))

  tab('Setup')
  const expandMeter = screen.queryByRole('button', { name: 'Expand meters-1' })
  if (expandMeter) fireEvent.click(expandMeter)
  const meter = within(screen.getByRole('button', { name: 'Collapse meters-1' }).closest('fieldset')!)
  const expandMeterBackground = meter.queryByRole('button', { name: 'Expand Background Streaming' })
  if (expandMeterBackground) fireEvent.click(expandMeterBackground)
  fireEvent.click(meter.getByLabelText('Enable Background Streaming'))
  tab('Output')
  dialog = sourceDialog()
  fireEvent.change(dialog.getByLabelText('Reassign source'), { target: { value: 'background-2' } })
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
  await waitFor(() => expect(queries().at(-1)).toMatchObject({ backgroundId: 'background-2', datasetId: 'b-1', query: { range: null } }))
  await chart().findByRole('region', { name: 'Data summary' })
  expect(chart().queryByRole('alert')).toBeNull()
  expect(within(screen.getByText('Teaching capture chart').closest('section')!).getByText(/Background: Background background-2/)).toBeTruthy()
  fireEvent.doubleClick(chart().getByRole('img', { name: 'line chart' }))
  await waitFor(() => expect(queries().at(-1)?.query.range).toEqual({ min: 1, max: 2 }))
  dialog = sourceDialog()
  fireEvent.change(dialog.getByLabelText('Measurement'), { target: { value: 'ch2_vpp' } })
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
  await waitFor(() => expect(queries().at(-1)).toMatchObject({ backgroundId: 'background-2', datasetId: 'b-1', query: { field: 'ch2_vpp', range: null } }))
  // Edit the real Workflow after the old Run. Its Dataset still has only the captured fields.
  tab('Setup')
  const collapsedScopes = screen.queryByRole('button', { name: 'Expand scopes-1' })
  if (collapsedScopes) fireEvent.click(collapsedScopes)
  const scopeCard = within(screen.getByRole('button', { name: 'Collapse scopes-1' }).closest('fieldset')!)
  const expandBackground = scopeCard.queryByRole('button', { name: 'Expand Background Streaming' })
  if (expandBackground) fireEvent.click(expandBackground)
  const addMeasurement = scopeCard.getByRole<HTMLButtonElement>('button', { name: '+ Add Measurement' })
  await waitFor(() => expect(addMeasurement.disabled).toBe(false))
  fireEvent.click(addMeasurement)
  tab('Output')
  await chart().findByRole('region', { name: 'Data summary' })
  const beforeMissingField = queries().length
  dialog = sourceDialog()
  fireEvent.change(dialog.getByLabelText('Measurement'), { target: { value: 'ch1_frequency_2' } })
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
  await chart().findByText('No captured dataset contains the selected Measurement.')
  expect(queries()).toHaveLength(beforeMissingField)
  expect(chart().queryByRole('alert')).toBeNull()
  dialog = sourceDialog()
  expect(dialog.getByLabelText<HTMLSelectElement>('Measurement').value).toBe('ch1_frequency_2')
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
  dialog = sourceDialog()
  fireEvent.change(dialog.getByLabelText('Measurement'), { target: { value: 'ch2_vpp' } })
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
  await waitFor(() => expect(queries().length).toBeGreaterThan(beforeMissingField))
  expect(queries().at(-1)).toMatchObject({ backgroundId: 'background-2', datasetId: 'b-1', query: { field: 'ch2_vpp', range: null } })
  const charts = within(screen.getByRole('region', { name: 'Charts' }))
  fireEvent.change(charts.getByLabelText('Ground'), { target: { value: 'background' } })
  fireEvent.change(charts.getByLabelText('Page'), { target: { value: 'background:background-3' } })
  fireEvent.click(charts.getByRole('button', { name: '+ Add Chart' }))
  const uncaptured = within(charts.getByRole('region', { name: 'Chart 2' }))
  await uncaptured.findByText('Waiting for captured data.')
  expect(queries().some(query => query.backgroundId === 'background-3')).toBe(false)
  expect(queries().every(query => datasetSources.get(query.datasetId) === query.backgroundId)).toBe(true)
  fireEvent.click(uncaptured.getByRole('button', { name: 'Remove Chart 2' }))
  dialog = sourceDialog()
  fireEvent.change(dialog.getByLabelText('Measurement'), { target: { value: 'ch1_frequency_2' } })
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
  await action('Save Example')
  expect((JSON.parse(template) as WorkflowDraft).output_views!.charts[0]).toMatchObject({
    id: 'chart-a', source: { background_id: 'background-2', x_axis: 'index', field: 'ch1_frequency_2' },
  })
  await chooseExampleFile()
  tab('Output')
  expect(screen.queryByRole('region', { name: 'Charts' })).toBeNull()
  expect(within(screen.getByText('Teaching capture chart').closest('section')!).getByText(/Background: Background background-2/)).toBeTruthy()
  state.run = deferred<RunMetadataDto>()
  tab('Workflow')
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(2))
  capturedFields.push('ch1_frequency_2')
  await finish(88)
  tab('Output')
  await waitFor(() => expect(queries().at(-1)).toMatchObject({ backgroundId: 'background-2', datasetId: 'b-1', query: { field: 'ch1_frequency_2' } }))
  await chart().findByRole('region', { name: 'Data summary' })
}, 20_000)

test('Example Library keeps in-use actions on A while B is selected', async () => {
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  const original = vi.mocked(invoke).getMockImplementation()!
  let rejectDestination = true
  const failedCloses = new Set(['example-viewer', 'example-editor'])
  const closeAttempts: string[] = []
  let published = 0
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_built_ins') return [{
      id: 'other', title: 'Other exercise', description: 'A different lesson', category: 'Communication',
      difficulty: 'beginner', language: 'en', tags: [], required_tools: ['serial'],
    }]
    if (command === 'example_change') {
      const { change } = args as { change: { action: string; template: string; destination: string | null } }
      if (change.action === 'close-example') {
        if (!change.destination) throw 'destination-required'
        if (rejectDestination) throw Error('Could not publish resources')
        published += 1
        const text = change.template.replace(/\/workspace\/\d+\/send\.bin/, '/permanent/send.bin')
        return { version: { session: 2, revision: app.current.version.revision + 1 },
          draft: null, template: text, saved: true, warnings: [] }
      }
    }
    if (command === 'example_window') {
      const { label, action } = args as { label: string; action: string }
      if (action === 'close') {
        closeAttempts.push(label)
        if (failedCloses.delete(label)) throw Error('Could not close ' + label)
      }
    }
    return original(command, args)
  })
  const selectOther = async () => {
    const dialog = await openExampleLibrary()
    fireEvent.click(await dialog.findByRole('button', { name: /Other exercise/ }))
    const selected = within(dialog.getByRole('region', { name: 'Selected Example' }))
    expect(selected.getByText('Other exercise')).toBeTruthy()
    const details = within(dialog.getByRole('region', { name: 'Example Details' }))
    expect(details.getByRole('heading', { name: 'Other exercise' })).toBeTruthy()
    expect(details.getByText('A different lesson')).toBeTruthy()
    expect(selected.getByRole<HTMLButtonElement>('button', { name: 'Load Template Only' }).disabled).toBe(false)
    expect(selected.getByRole<HTMLButtonElement>('button', { name: 'Open Example' }).disabled).toBe(false)
    const current = within(dialog.getByRole('region', { name: 'In Use' }))
    expect(current.getByText(/Training/)).toBeTruthy()
    return current
  }
  // Exporting from the in-use section targets A, not the selected B.
  const current = await selectOther()
  const selection = await openExampleLibrary()
  vi.mocked(confirm).mockResolvedValueOnce(false)
  await act(async () => fireEvent.click(selection.getByRole('button', { name: 'Open Example' })))
  expect(current.getByText(/Training \*/)).toBeTruthy()
  expect(selection.getByRole('button', { name: /Other exercise/ }).getAttribute('aria-pressed')).toBe('true')
  vi.mocked(save).mockResolvedValueOnce(null)
  await act(async () => fireEvent.click(current.getByRole('button', { name: 'Export HTML…' })))
  expect(current.getByText(/Training \*/)).toBeTruthy()
  expect(screen.getByRole('button', { name: /Other exercise/ }).getAttribute('aria-pressed')).toBe('true')
  await act(async () => fireEvent.click(current.getByRole('button', { name: 'Export HTML…' })))
  expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull()
  expect(save).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: 'training.html' }))
  expect(invoke).toHaveBeenCalledWith('example_change', expect.objectContaining({
    change: expect.objectContaining({ action: 'export-html' }),
  }))
  expect(screen.getByText('Examples *')).toBeTruthy()
  // Saving likewise still targets A after selecting B again.
  const reopened = await selectOther()
  vi.mocked(save).mockResolvedValueOnce(null)
  await act(async () => fireEvent.click(reopened.getByRole('button', { name: 'Save Example…' })))
  expect(reopened.getByText(/Training \*/)).toBeTruthy()
  expect(screen.getByRole('button', { name: /Other exercise/ }).getAttribute('aria-pressed')).toBe('true')
  await act(async () => fireEvent.click(reopened.getByRole('button', { name: 'Save Example…' })))
  expect(save).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: 'training.example' }))
  await waitFor(() => expect(screen.queryByText('Examples *')).toBeNull())
  expect(runCalls()).toHaveLength(0)

  await app.clickAction('Show Example')
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Undock' })))
  app.pending(app.wire)
  const active = await selectOther()
  const closeExample = async () => act(async () => fireEvent.click(active.getByRole('button', { name: 'Close Example' })))
  vi.mocked(confirm).mockResolvedValueOnce(false)
  const savesBefore = vi.mocked(save).mock.calls.length
  await closeExample()
  expect(vi.mocked(confirm)).toHaveBeenCalledWith(expect.stringContaining('choose to discard it when closing'))
  expect(vi.mocked(message)).not.toHaveBeenCalled()
  expect(vi.mocked(save)).toHaveBeenCalledTimes(savesBefore)

  // The resource-dependent Workflow now offers three choices instead of
  // forcing the save; this path keeps choosing save-and-keep.
  vi.mocked(message).mockResolvedValue('Save and keep Workflow')
  vi.mocked(save).mockResolvedValueOnce(null).mockResolvedValue('permanent.json')
  await closeExample()
  expect(active.getByText('Training')).toBeTruthy()
  await closeExample()
  const dialog = await openExampleLibrary()
  expect(dialog.getByRole('alert').textContent).toMatch(/Could not publish resources/)
  expect(active.getByText('Training')).toBeTruthy()
  rejectDestination = false
  const savesAtRetry = vi.mocked(save).mock.calls.length + 1
  await closeExample()
  const create = dialog.getByRole<HTMLButtonElement>('button', { name: 'Create Example from Current Template' })
  const retry = async (label: string) => {
    expect(dialog.getByRole('alert').textContent).toContain('Could not close ' + label)
    expect(create.disabled).toBe(true)
    expect(dialog.getByRole<HTMLButtonElement>('button', { name: 'Close' }).disabled).toBe(true)
    await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Retry' })))
  }
  await retry('example-viewer')
  await retry('example-editor')
  expect(dialog.queryByRole('region', { name: 'In Use' })).toBeNull()
  expect(create.disabled).toBe(false)
  await waitFor(() => expect(document.activeElement).toBe(create))
  expect(dialog.queryByRole('alert')).toBeNull()
  expect(dialog.getByRole('button', { name: /Other exercise/ }).getAttribute('aria-pressed')).toBe('true')
  expect(closeAttempts).toEqual(['example-viewer', 'example-viewer', 'example-editor', 'example-editor'])
  expect(published).toBe(1)
  expect(save).toHaveBeenCalledTimes(savesAtRetry)
  expect(screen.queryByRole('button', { name: 'Show Example' })).toBeNull()
  fireEvent.click(dialog.getByRole('button', { name: 'Close' }))
  expect((await savedDraft()).workflow.steps[0]).toMatchObject({ arguments: { path: '/permanent/send.bin' } })
})

test('Close Example keeps an edited resource-free Workflow, charts and the latest Run', async () => {
  const original = vi.mocked(invoke).getMockImplementation()!
  const loaded = structuredClone(draft)
  loaded.workflow.steps = [{ id: 'out', type: 'output', name: 'Voltage', page: 'Results', value: { source: 'literal', value: 1 } }]
  const chart = chartPanelToSavedChart(addChartPanel([], 'Results', ['Voltage'])[0])
  loaded.output_views = { charts: [{ ...chart, id: 'chart-a', title: 'Example chart' }] }
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_window') return false
    if (command !== 'example_change') return original(command, args)
    const { change } = args as { change: { action: string; template: string; destination: string | null } }
    if (change.action === 'close-example') {
      expect(change.destination).toBeNull()
      expect(JSON.parse(change.template).workflow.steps[0].name).toBe('Edited voltage')
      return { version: { session: 2, revision: 2 }, draft: null, saved: true, warnings: [], template: null }
    }
    return { version: { session: 1, revision: 1 }, template: JSON.stringify(loaded), saved: true, warnings: [],
      draft: { manifest: { title: 'Demo', id: 'demo' }, files: {}, document: JSON.stringify({ version: 1, identities: exampleIdentities(loaded), components: [] }) } }
  })
  await mount()
  vi.mocked(open).mockResolvedValue('demo.example')
  await chooseExampleFile()
  tab('Workflow')
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  const library = await openExampleLibrary()
  const close = library.getByRole<HTMLButtonElement>('button', { name: 'Close Example' })
  expect(close.disabled).toBe(true)
  await finish(91)
  expect(close.disabled).toBe(false)
  fireEvent.click(library.getByRole('button', { name: 'Close' }))
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, out$/ }))
  fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'Edited voltage' } })
  tab('Output')
  fireEvent.click(screen.getByLabelText('Save charts with template'))
  const panels = screen.getByTestId('chart-panels').textContent
  expect(panels).toContain('Example chart')
  const reopened = await openExampleLibrary()
  await act(async () => fireEvent.click(reopened.getByRole('button', { name: 'Close Example' })))
  const createFromTemplate = reopened.getByRole<HTMLButtonElement>('button', { name: 'Create Example from Current Template' })
  expect(createFromTemplate).toBeTruthy()
  await waitFor(() => expect(document.activeElement).toBe(createFromTemplate))
  expect(message).not.toHaveBeenCalled()
  expect(save).not.toHaveBeenCalled()
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(snapshot().runId).toBe(91)
  expect(screen.getByTestId('chart-panels').textContent).toBe(panels)
  fireEvent.click(reopened.getByRole('button', { name: 'Close' }))
  expect((await savedDraft()).workflow.steps[0]).toMatchObject({ name: 'Edited voltage' })
  await chooseExampleFile()
  await expectCurrentExample('Demo')
})

// Closing an Example whose Workflow depends on package execution files:
// the backend probe reports destination-required with the Example intact,
// and the frontend must offer save-and-keep, close-and-discard, or cancel
// instead of forcing the save. These tests drive that choice through the
// library, including failure injection at each stage after the choice.
async function mountResourceExampleClose({ saveExample = true } = {}) {
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  if (saveExample) await app.clickAction('Save Example')
  const original = vi.mocked(invoke).getMockImplementation()!
  const blank = { ...structuredClone(draft), name: 'Untitled',
    workflow: { ...structuredClone(draft.workflow), steps: [] } }
  const flags = { failPublish: false, failBlank: false, failReplace: false, missingResource: false,
    failWindowClose: new Set<string>() }
  const calls = { probes: 0, published: 0, replacements: [] as (number | null)[],
    blankDrafts: 0, windowCloses: [] as string[], opened: [] as string[] }
  let session = app.current.version.session
  let revision = app.current.version.revision
  const next = (fields: object) => ({ version: { session: ++session, revision: ++revision },
    saved: true, warnings: [], ...fields })
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_built_ins') return [
      { id: 'training', title: 'Training', description: 'Serial lesson', category: 'Communication',
        difficulty: 'beginner', language: 'en', tags: [], required_tools: ['serial'] },
      { id: 'other', title: 'Other exercise', description: 'A different lesson', category: 'Communication',
        difficulty: 'beginner', language: 'en', tags: [], required_tools: ['serial'] },
    ]
    if (command === 'create_workflow_draft') {
      calls.blankDrafts += 1
      if (flags.failBlank) throw Error('Blank draft unavailable')
      return JSON.stringify(blank)
    }
    if (command === 'example_window') {
      const { label, action } = args as { label: string; action: string }
      if (action === 'close') {
        calls.windowCloses.push(label)
        if (flags.failWindowClose.delete(label)) throw Error('Could not close ' + label)
      }
      return original(command, args)
    }
    if (command !== 'example_change') return original(command, args)
    const { change, request } = args as { request: string; change: {
      action: string; template?: string; destination?: string | null; run_id?: number | null
      source?: { id: string } } }
    if (change.action === 'close-example') {
      if (!change.destination) {
        calls.probes += 1
        throw flags.missingResource ? 'resource-missing' : 'destination-required'
      }
      if (flags.missingResource) throw 'resource-missing'
      if (flags.failPublish) throw Error('Could not publish resources')
      calls.published += 1
      const text = change.template!.replace(/\/workspace\/\d+\/send\.bin/, '/permanent/send.bin')
      return next({ draft: null, template: text })
    }
    if (change.action === 'replace-template') {
      calls.replacements.push(change.run_id ?? null)
      if (flags.failReplace) throw Error('Example replacement rejected')
      return next({ draft: null, template: null })
    }
    if (change.action === 'open-library') {
      calls.opened.push(change.source!.id)
      return next({ reading_id: request, template: app.current.template,
        draft: { ...app.wire, manifest: { title: change.source!.id === 'other' ? 'Other exercise' : 'Training',
          id: change.source!.id } } })
    }
    return original(command, args)
  })
  const dialog = () => openExampleLibrary()
  const closeExample = async () => {
    const library = await dialog()
    await act(async () => fireEvent.click(
      within(library.getByRole('region', { name: 'In Use' })).getByRole('button', { name: 'Close Example' })))
    return library
  }
  return { app, flags, calls, dialog, closeExample }
}

test('Close Example with package resources offers cancel and discard without forcing a save', async () => {
  const { calls, dialog, closeExample } = await mountResourceExampleClose()
  const savesAfterSetup = vi.mocked(save).mock.calls.length
  tab('Workflow')
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  const running = await dialog()
  expect(within(running.getByRole('region', { name: 'In Use' }))
    .getByRole<HTMLButtonElement>('button', { name: 'Close Example' }).disabled).toBe(true)
  fireEvent.click(running.getByRole('button', { name: 'Close' }))
  await finish(91)
  tab('Output')
  expect(screen.getByRole('button', { name: 'Clear Last Run' })).toBeTruthy()

  // Selecting another entry never retargets the in-use Example.
  const library = await dialog()
  fireEvent.click(await library.findByRole('button', { name: /Other exercise/ }))
  expect(within(library.getByRole('region', { name: 'Selected Example' })).getByText('Other exercise')).toBeTruthy()

  // Cancel and closing the prompt (any non-choice result) keep everything.
  for (const choice of ['Cancel', undefined]) {
    vi.mocked(message).mockResolvedValueOnce(choice as never)
    await closeExample()
    expect(message).toHaveBeenLastCalledWith(expect.stringContaining('uses execution files from the Example'),
      { buttons: { yes: 'Save and keep Workflow', no: 'Close and discard Workflow', cancel: 'Cancel' } })
    expect(within(library.getByRole('region', { name: 'In Use' })).getByText('Training')).toBeTruthy()
    expect(library.getByRole('button', { name: /Other exercise/ }).getAttribute('aria-pressed')).toBe('true')
    expect(screen.getByRole('button', { name: 'Clear Last Run' })).toBeTruthy()
  }
  expect(calls.probes).toBe(2)
  expect(save).toHaveBeenCalledTimes(savesAfterSetup)
  expect(calls.replacements).toEqual([])

  // Discard needs no save location, returns to a blank Template and
  // clears charts and the latest Run, like New Template.
  vi.mocked(message).mockResolvedValueOnce('Close and discard Workflow')
  await closeExample()
  expect(library.queryByRole('region', { name: 'In Use' })).toBeNull()
  const create = library.getByRole<HTMLButtonElement>('button', { name: 'Create Example from Current Template' })
  await waitFor(() => expect(document.activeElement).toBe(create))
  expect(library.getByRole('button', { name: /Other exercise/ }).getAttribute('aria-pressed')).toBe('true')
  expect(save).toHaveBeenCalledTimes(savesAfterSetup)
  expect(calls.published).toBe(0)
  expect(calls.replacements).toEqual([91])
  expect(calls.windowCloses).toEqual(['example-editor'])
  // Blank Template reset: no latest Run and no Charts section remain.
  expect(screen.queryByTestId('chart-snapshot')).toBeNull()
  expect(screen.queryByRole('region', { name: 'Charts' })).toBeNull()
  expect(confirm).not.toHaveBeenCalled()

  // The library stayed open; reopening the same Example loads its
  // Workflow and package resources again.
  fireEvent.click(library.getByRole('button', { name: /Training/ }))
  expect(within(library.getByRole('region', { name: 'Selected Example' })).getByText('Training')).toBeTruthy()
  await waitFor(() => expect(library.getByRole<HTMLButtonElement>('button', { name: 'Open Example' }).disabled).toBe(false))
  await act(async () => fireEvent.click(library.getByRole('button', { name: 'Open Example' })))
  expect(calls.opened).toEqual(['training'])
  await expectCurrentExample('Training')
  tab('Workflow')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(false))
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Save Template' })))
  const extract = vi.mocked(invoke).mock.calls.filter(([command, args]) =>
    command === 'example_change' && (args as { change: { action: string } }).change.action === 'extract').at(-1)!
  expect(JSON.parse((extract[1] as { change: { template: string } }).change.template).workflow.steps[0])
    .toMatchObject({ arguments: { path: expect.stringMatching(/^\/workspace\/\d+\/send\.bin$/) } })
})

test('Close Example discard clears saved Charts and the latest Run with the Workflow', async () => {
  const original = vi.mocked(invoke).getMockImplementation()!
  const loaded = structuredClone(draft)
  loaded.tool_instances = [{ id: 'serial', tool: 'serial', setup: { transport: 'serial', baud: 115200,
    data_bits: 8, parity: 'none', stop_bits: 1, flow_control: 'none', timeout_ms: 1000 } }]
  loaded.workflow.steps = [
    { type: 'tool-action', id: 'send', target: 'serial', action: 'send-file',
      arguments: { path: '/workspace/1/send.bin' } },
    { type: 'output', id: 'out', name: 'Voltage', page: 'Results', value: { source: 'literal', value: 1 } },
  ]
  const chart = chartPanelToSavedChart(addChartPanel([], 'Results', ['Voltage'])[0])
  loaded.output_views = { charts: [{ ...chart, id: 'chart-a', title: 'Example chart' }] }
  const blank = { ...structuredClone(draft), name: 'Untitled',
    workflow: { ...structuredClone(draft.workflow), steps: [] } }
  let replacements = 0
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_window') return false
    if (command === 'example_snapshot') return { version: { session: 1, revision: 1 },
      template: JSON.stringify(loaded), saved: true, warnings: [],
      draft: { manifest: { title: 'Training', id: 'training' }, files: {},
        document: JSON.stringify({ version: 1, identities: exampleIdentities(loaded), components: [] }) } }
    if (command === 'create_workflow_draft') return JSON.stringify(blank)
    if (command !== 'example_change') return original(command, args)
    const { change } = args as { change: { action: string; destination?: string | null } }
    if (change.action === 'close-example') throw 'destination-required'
    if (change.action === 'replace-template') {
      replacements += 1
      return { version: { session: 2, revision: 2 }, draft: null, template: null, saved: true, warnings: [] }
    }
    return { version: { session: 1, revision: 1 }, template: JSON.stringify(loaded), saved: true, warnings: [],
      draft: { manifest: { title: 'Training', id: 'training' }, files: {},
        document: JSON.stringify({ version: 1, identities: exampleIdentities(loaded), components: [] }) } }
  })
  await mount()
  vi.mocked(open).mockResolvedValue('training.example')
  await chooseExampleFile()
  tab('Workflow')
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  await finish(91)
  tab('Output')
  expect(screen.getByTestId('chart-panels').textContent).toContain('Example chart')
  expect(snapshot().runId).toBe(91)
  const library = await openExampleLibrary()
  vi.mocked(message).mockResolvedValueOnce('Close and discard Workflow')
  const closeButton = within(library.getByRole('region', { name: 'In Use' }))
    .getByRole<HTMLButtonElement>('button', { name: 'Close Example' })
  await waitFor(() => expect(closeButton.disabled).toBe(false))
  await act(async () => fireEvent.click(closeButton))
  expect(library.queryByRole('alert')?.textContent ?? '').toBe('')
  expect(message).toHaveBeenCalledTimes(1)
  expect(replacements).toBe(1)
  expect(save).not.toHaveBeenCalled()
  expect(screen.queryByTestId('chart-snapshot')).toBeNull()
  expect(screen.queryByRole('region', { name: 'Charts' })).toBeNull()
  fireEvent.click(library.getByRole('button', { name: 'Close' }))
  expect((await savedDraft()).workflow.steps).toEqual([])
})

test('Close Example save-and-keep survives cancelling the location and a publish failure', async () => {
  const { flags, calls, closeExample } = await mountResourceExampleClose()
  vi.mocked(message).mockResolvedValueOnce('Save and keep Workflow')
  vi.mocked(save).mockResolvedValueOnce(null)
  const library = await closeExample()
  expect(within(library.getByRole('region', { name: 'In Use' })).getByText('Training')).toBeTruthy()
  expect(calls.published).toBe(0)

  flags.failPublish = true
  vi.mocked(message).mockResolvedValueOnce('Save and keep Workflow')
  vi.mocked(save).mockResolvedValueOnce('permanent.json')
  await closeExample()
  expect(library.getByRole('alert').textContent).toMatch(/Could not publish resources/)
  expect(within(library.getByRole('region', { name: 'In Use' })).getByText('Training')).toBeTruthy()
  expect(calls.published).toBe(0)

  flags.failPublish = false
  vi.mocked(message).mockResolvedValueOnce('Save and keep Workflow')
  vi.mocked(save).mockResolvedValueOnce('permanent.json')
  await closeExample()
  expect(library.queryByRole('region', { name: 'In Use' })).toBeNull()
  const create = library.getByRole<HTMLButtonElement>('button', { name: 'Create Example from Current Template' })
  await waitFor(() => expect(document.activeElement).toBe(create))
  expect(calls.probes).toBe(3)
  expect(calls.published).toBe(1)
  expect(calls.replacements).toEqual([])
  fireEvent.click(library.getByRole('button', { name: 'Close' }))
  expect((await savedDraft()).workflow.steps[0]).toMatchObject({ arguments: { path: '/permanent/send.bin' } })
})

test('Close Example with a missing staged resource keeps the choice and fails saving explicitly', async () => {
  const { flags, calls, closeExample } = await mountResourceExampleClose()
  flags.missingResource = true

  // Cancel keeps the Example and Workflow; the wording names the missing
  // file instead of implying saving would preserve it.
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  const library = await closeExample()
  expect(message).toHaveBeenLastCalledWith(
    expect.stringContaining('a staged file is missing or cannot be read'), expect.anything())
  expect(within(library.getByRole('region', { name: 'In Use' })).getByText('Training')).toBeTruthy()
  expect(calls.published).toBe(0)
  expect(calls.replacements).toEqual([])

  // Save-and-keep fails explicitly, publishes nothing, and retains the
  // Example so the file can be restored or the Workflow discarded.
  vi.mocked(message).mockResolvedValueOnce('Save and keep Workflow')
  vi.mocked(save).mockResolvedValueOnce('permanent.json')
  await closeExample()
  expect(library.getByRole('alert').textContent)
    .toMatch(/staged execution file is missing or cannot be read/)
  expect(within(library.getByRole('region', { name: 'In Use' })).getByText('Training')).toBeTruthy()
  expect(calls.published).toBe(0)
  expect(calls.replacements).toEqual([])

  // Discard still returns to a blank Template without saving.
  vi.mocked(message).mockResolvedValueOnce('Close and discard Workflow')
  await closeExample()
  expect(library.queryByRole('region', { name: 'In Use' })).toBeNull()
  expect(calls.replacements).toEqual([null])
  expect(calls.published).toBe(0)
  fireEvent.click(library.getByRole('button', { name: 'Close' }))
  expect((await savedDraft()).workflow.steps).toEqual([])
})

test('Close Example with unsaved Example edits confirms before every closing choice', async () => {
  const { app, calls, closeExample } = await mountResourceExampleClose({ saveExample: false })
  app.pending(app.wire)
  vi.mocked(confirm).mockResolvedValueOnce(false)
  const library = await closeExample()
  expect(confirm).toHaveBeenCalledWith(expect.stringContaining('discard its unsaved Example changes'))
  expect(message).not.toHaveBeenCalled()
  expect(calls.probes).toBe(0)

  // Confirming the Example-edit discard and then cancelling the closing
  // choice still keeps the unsaved Example and Workflow.
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  await closeExample()
  expect(message).toHaveBeenLastCalledWith(
    expect.stringContaining('Either choice discards the unsaved Example changes'), expect.anything())
  expect(within(library.getByRole('region', { name: 'In Use' })).getByText(/Training \*/)).toBeTruthy()

  // Save-and-keep followed by cancelling the location also keeps both.
  vi.mocked(message).mockResolvedValueOnce('Save and keep Workflow')
  vi.mocked(save).mockResolvedValueOnce(null)
  await closeExample()
  expect(within(library.getByRole('region', { name: 'In Use' })).getByText(/Training \*/)).toBeTruthy()
  expect(calls.published).toBe(0)

  vi.mocked(message).mockResolvedValueOnce('Close and discard Workflow')
  await closeExample()
  expect(library.queryByRole('region', { name: 'In Use' })).toBeNull()
  expect(calls.replacements).toEqual([null])
  expect(save).toHaveBeenCalledTimes(1)
  fireEvent.click(library.getByRole('button', { name: 'Close' }))
  expect((await savedDraft()).workflow.steps).toEqual([])
})

test('Close Example discard failures keep the Example and window retry does not repeat the discard', async () => {
  const { app, flags, calls, dialog, closeExample } = await mountResourceExampleClose()
  const savesAfterSetup = vi.mocked(save).mock.calls.length

  // A stale editor flush stops the close before any probe or choice.
  app.pending(app.wire)
  const emit = vi.mocked(emitTo).getMockImplementation()!
  vi.mocked(emitTo).mockImplementation(async (target, event, request) => {
    if (event === 'example-flush') {
      exampleEvents.get('example-submit')!({ payload: {
        version: { session: 0, revision: 0 }, action: 'flush', request, draft: app.wire } })
      return
    }
    return emit(target, event, request)
  })
  let library = await closeExample()
  expect(library.getByRole('alert').textContent).toMatch(/Example has changed/)
  expect(calls.probes).toBe(0)
  expect(message).not.toHaveBeenCalled()
  vi.mocked(emitTo).mockImplementation(emit)
  app.pending(null)

  // Blank Template creation fails before the replacement commits.
  flags.failBlank = true
  vi.mocked(message).mockResolvedValueOnce('Close and discard Workflow')
  await closeExample()
  expect(library.getByRole('alert').textContent).toMatch(/Example is unchanged/)
  expect(within(library.getByRole('region', { name: 'In Use' })).getByText('Training')).toBeTruthy()
  expect(calls.replacements).toEqual([])

  // Template replacement fails after the blank was prepared; the
  // original Workflow is not installed over or cleared.
  flags.failBlank = false
  flags.failReplace = true
  vi.mocked(message).mockResolvedValueOnce('Close and discard Workflow')
  await closeExample()
  expect(library.getByRole('alert').textContent).toMatch(/Example is unchanged/)
  expect(within(library.getByRole('region', { name: 'In Use' })).getByText('Training')).toBeTruthy()
  expect(calls.replacements).toEqual([null])

  // Success with failing reader/editor window closes retries only the
  // windows, including the detached reader hidden by replace-template.
  flags.failReplace = false
  fireEvent.click(library.getByRole('button', { name: 'Close' }))
  await app.clickAction('Show Example')
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Undock' })))
  library = await dialog()
  flags.failWindowClose.add('example-viewer')
  flags.failWindowClose.add('example-editor')
  vi.mocked(message).mockResolvedValueOnce('Close and discard Workflow')
  await closeExample()
  expect(library.getByRole('alert').textContent).toContain('Could not close example-editor')
  const create = library.getByRole<HTMLButtonElement>('button', { name: 'Create Example from Current Template' })
  expect(create.disabled).toBe(true)
  const replacements = calls.replacements.length
  const blankDrafts = calls.blankDrafts
  await act(async () => fireEvent.click(library.getByRole('button', { name: 'Retry' })))
  expect(library.queryByRole('region', { name: 'In Use' })).toBeNull()
  expect(library.queryByRole('alert')).toBeNull()
  expect(create.disabled).toBe(false)
  await waitFor(() => expect(document.activeElement).toBe(create))
  expect(calls.replacements).toHaveLength(replacements)
  expect(calls.blankDrafts).toBe(blankDrafts)
  expect(calls.windowCloses).toEqual(
    ['example-viewer', 'example-viewer', 'example-editor', 'example-editor'])
  expect(save).toHaveBeenCalledTimes(savesAfterSetup)
})

test('Close Example ignores rapid repeat activation while the choice is open', async () => {
  const { calls, dialog } = await mountResourceExampleClose()
  const library = await dialog()
  const button = within(library.getByRole('region', { name: 'In Use' }))
    .getByRole<HTMLButtonElement>('button', { name: 'Close Example' })
  const choice = deferred<string>()
  vi.mocked(message).mockReturnValueOnce(choice.promise)
  fireEvent.click(button)
  fireEvent.click(button)
  await waitFor(() => expect(message).toHaveBeenCalledTimes(1))
  expect(calls.probes).toBe(1)
  await act(async () => choice.resolve('Cancel'))
  expect(within(library.getByRole('region', { name: 'In Use' })).getByText('Training')).toBeTruthy()
  expect(library.queryByRole('alert')).toBeNull()
  expect(calls.replacements).toEqual([])
})

test('Switching directly to another Example does not force exporting package resources', async () => {
  const { calls, dialog } = await mountResourceExampleClose({ saveExample: false })
  const library = await dialog()
  fireEvent.click(await library.findByRole('button', { name: /Other exercise/ }))
  await act(async () => fireEvent.click(library.getByRole('button', { name: 'Open Example' })))
  expect(calls.opened).toEqual(['other'])
  expect(calls.probes).toBe(0)
  expect(message).not.toHaveBeenCalled()
  expect(save).not.toHaveBeenCalled()
  await expectCurrentExample('Other exercise')
})

test('Close Example choice is offered in Traditional Chinese', async () => {
  const app = await mountSerialExample([], 'zh-TW')
  const clickZh = async (name: string) => {
    const library = within(await screen.findByRole('dialog', { name: '範例庫' }))
    await act(async () => fireEvent.click(library.getByRole('button', { name })))
    return library
  }
  await act(async () => fireEvent.click(screen.getAllByRole('button', { name: /^範例庫/ })[0]))
  await clickZh('從目前範本建立範例')
  await act(async () => fireEvent.click(screen.getAllByRole('button', { name: /^範例庫/ })[0]))
  await clickZh('儲存範例…')
  await act(async () => fireEvent.click(screen.getAllByRole('button', { name: /^範例庫/ })[0]))
  const library = within(await screen.findByRole('dialog', { name: '範例庫' }))
  const original = vi.mocked(invoke).getMockImplementation()!
  let replacements = 0
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'create_workflow_draft')
      return JSON.stringify({ ...structuredClone(draft), name: 'Untitled',
        workflow: { ...structuredClone(draft.workflow), steps: [] } })
    if (command !== 'example_change') return original(command, args)
    const { change } = args as { change: { action: string; destination?: string | null } }
    if (change.action === 'close-example' && !change.destination) throw 'destination-required'
    if (change.action === 'replace-template') {
      replacements += 1
      return { version: { session: 2, revision: app.current.version.revision + 1 },
        draft: null, template: null, saved: true, warnings: [] }
    }
    return original(command, args)
  })
  vi.mocked(message).mockResolvedValueOnce('關閉並捨棄工作流程')
  await act(async () => fireEvent.click(
    within(library.getByRole('region', { name: '使用中' })).getByRole('button', { name: '關閉範例' })))
  expect(message).toHaveBeenCalledWith(expect.stringContaining('目前的工作流程使用範例內的執行資源'),
    { buttons: { yes: '儲存並保留工作流程', no: '關閉並捨棄工作流程', cancel: '取消' } })
  expect(replacements).toBe(1)
  expect(library.queryByRole('region', { name: '使用中' })).toBeNull()
  const create = library.getByRole<HTMLButtonElement>('button', { name: '從目前範本建立範例' })
  await waitFor(() => expect(document.activeElement).toBe(create))
  expect(save).toHaveBeenCalledTimes(1)
})

test('Example side tab collapses and restores the reader', async () => {
  const app = await mountSerialExample()
  expect(screen.queryByRole('button', { name: 'Show Example' })).toBeNull()
  await app.clickAction('Create Example')
  const sideTab = await screen.findByRole<HTMLButtonElement>('button', { name: 'Show Example' })
  await act(async () => fireEvent.click(sideTab))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Show Example' })).toBeNull()
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'teaching' } })
  // Continue Reading while docked must not collapse the reader.
  await clickExampleAction('Show Example')
  expect(screen.getByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(screen.getByRole<HTMLInputElement>('searchbox').value).toBe('teaching')
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Collapse' })))
  const collapsedTab = await screen.findByRole<HTMLButtonElement>('button', { name: 'Show Example' })
  await waitFor(() => expect(document.activeElement).toBe(collapsedTab))
  expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull()
  await act(async () => fireEvent.click(collapsedTab))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(screen.getByRole<HTMLInputElement>('searchbox').value).toBe('teaching')
  // No side tab while the reader is in its separate window; closing that
  // window brings the tab back.
  await app.clickAction('Undock')
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull())
  expect(screen.queryByRole('button', { name: 'Show Example' })).toBeNull()
  const dialog = await openExampleLibrary()
  const current = within(dialog.getByRole('region', { name: 'In Use' }))
  expect(current.getByRole<HTMLButtonElement>('button', { name: 'Already open in a separate window' }).disabled).toBe(true)
  fireEvent(screen.getByRole('dialog', { name: 'Example Library' }), new Event('cancel', { bubbles: true, cancelable: true }))
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull())
  expect(document.activeElement).toBe(exampleLibraryButton())
  await act(async () => exampleEvents.get('example-viewer-action')!({ payload: { action: 'hide', epoch: 1 } }))
  expect(await screen.findByRole('button', { name: 'Show Example' })).toBeTruthy()
  localStorage.removeItem('example-reading-session-' + app.current.reading_id)
})

// 01/03/05/10-16/21/22: the docked reader gains a library entry beside
// Undock/Collapse/Reading settings, both entries share availability and
// the same library, closing returns focus to the opening entry without
// scrolling, and width/Auto Follow survive collapse, detach, redock and
// a cancelled file choice. Existing tests only knew the header entry and
// the width slider, so none of these combinations were covered.
test('docked reader library entry, focus return and retained reading settings', async () => {
  const heading = (id: string, text: string) => ({ id, content: { type: 'heading', props: { level: 1, text, alignment: 'left' } } })
  const app = await mountSerialExample([
    heading('h-start', 'Start target'),
    heading('h-later', 'Later target'),
    heading('h-end', 'End'),
  ])
  await app.clickAction('Create Example')
  await app.clickAction('Show Example')
  const dock = () => document.querySelector<HTMLElement>('.ex-dock')!
  const chapter = (name: string) => screen.getByRole('button', { name }).getAttribute('aria-current')
  expect(exampleLibraryButtons()).toHaveLength(2)
  expect(readerLibraryButton().disabled).toBe(false)
  expect(exampleLibraryButton().disabled).toBe(false)
  const rows = Array.from(dock().querySelectorAll<HTMLElement>('.ex-reader-row'))
  expect(within(rows[0]).getAllByRole('button').map(button => button.textContent?.trim()))
    .toEqual(['Example Library', 'Undock', 'Collapse', 'Reading settings ▾'])
  expect(within(rows[1]).getAllByRole('button').map(button => button.textContent?.trim()))
    .toEqual(['Contents', '‹', '›', 'Search'])
  expect(dock().querySelector('input[type="range"]')).toBeNull()

  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'target' } })
  fireEvent.click(screen.getByRole('button', { name: 'Search' }))
  expect(screen.getByText('1 / 2')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Later target' }))
  expect(chapter('Later target')).toBe('true')

  const settings = () => screen.getByRole<HTMLButtonElement>('button', { name: 'Reading settings' })
  const widthSelect = () => screen.getByRole<HTMLSelectElement>('combobox', { name: 'Reading width' })
  fireEvent.click(settings())
  expect(widthSelect().value).toBe('440')
  fireEvent.change(widthSelect(), { target: { value: '720' } })
  expect(dock().style.width).toBe('720px')
  expect(chapter('Later target')).toBe('true')
  expect(screen.getByText('1 / 2')).toBeTruthy()
  fireEvent.click(autoFollowToggle())
  expect(autoFollowToggle().checked).toBe(false)
  fireEvent.keyDown(autoFollowToggle(), { key: 'Escape' })
  expect(document.activeElement).toBe(settings())

  // Collapse/expand and undock/redock keep width, follow, search, chapter.
  fireEvent.click(screen.getByRole('button', { name: 'Collapse' }))
  const sideTab = await screen.findByRole<HTMLButtonElement>('button', { name: 'Show Example' })
  await act(async () => fireEvent.click(sideTab))
  await screen.findByRole('button', { name: 'Undock' })
  expect(dock().style.width).toBe('720px')
  expect(chapter('Later target')).toBe('true')
  expect(screen.getByRole<HTMLInputElement>('searchbox').value).toBe('target')
  await app.clickAction('Undock')
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Reading settings' })).toBeNull())
  await act(async () => exampleEvents.get('example-viewer-action')!({ payload: { action: 'dock', epoch: 1 } }))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(dock().style.width).toBe('720px')
  fireEvent.click(settings())
  expect(widthSelect().value).toBe('720')
  expect(autoFollowToggle().checked).toBe(false)
  fireEvent.keyDown(autoFollowToggle(), { key: 'Escape' })

  // Closing the library returns focus to the entry that opened it.
  const readerEntry = readerLibraryButton()
  const focusSpy = vi.spyOn(readerEntry, 'focus')
  await act(async () => fireEvent.click(readerEntry))
  let dialog = within(await screen.findByRole('dialog', { name: 'Example Library' }))
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Close' })))
  expect(document.activeElement).toBe(readerEntry)
  expect(focusSpy).toHaveBeenCalledWith({ preventScroll: true })
  await act(async () => fireEvent.click(exampleLibraryButton()))
  dialog = within(await screen.findByRole('dialog', { name: 'Example Library' }))
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Close' })))
  expect(document.activeElement).toBe(exampleLibraryButton())

  // Continue Reading from the reader entry keeps the reader and place.
  await act(async () => fireEvent.click(readerLibraryButton()))
  dialog = within(await screen.findByRole('dialog', { name: 'Example Library' }))
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Continue Reading' })))
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull())
  expect(screen.getByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(chapter('Later target')).toBe('true')
  expect(document.activeElement).toBe(screen.getByRole('searchbox'))

  // Cancelling the file choice keeps the library, its filter, and the
  // reading settings; both entries are disabled together while busy.
  await act(async () => fireEvent.click(readerLibraryButton()))
  dialog = within(await screen.findByRole('dialog', { name: 'Example Library' }))
  fireEvent.change(dialog.getByLabelText('Search examples'), { target: { value: 'demo' } })
  const picker = deferred<string | null>()
  vi.mocked(open).mockReturnValueOnce(picker.promise)
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Open Example File…' })))
  await waitFor(() => expect(exampleLibraryButton().disabled).toBe(true))
  expect(readerLibraryButton().disabled).toBe(true)
  await act(async () => picker.resolve(null))
  await waitFor(() => expect(exampleLibraryButton().disabled).toBe(false))
  expect(screen.getByRole('dialog', { name: 'Example Library' })).toBeTruthy()
  expect(dialog.getByLabelText<HTMLInputElement>('Search examples').value).toBe('demo')
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Close' })))
  expect(document.activeElement).toBe(readerLibraryButton())
  fireEvent.click(settings())
  expect(widthSelect().value).toBe('720')
  expect(autoFollowToggle().checked).toBe(false)
  fireEvent.keyDown(autoFollowToggle(), { key: 'Escape' })

  // Esc-cancelling the library also returns focus to the reader entry.
  await act(async () => fireEvent.click(readerLibraryButton()))
  await screen.findByRole('dialog', { name: 'Example Library' })
  fireEvent(screen.getByRole('dialog', { name: 'Example Library' }),
    new Event('cancel', { bubbles: true, cancelable: true }))
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull())
  expect(document.activeElement).toBe(readerLibraryButton())

  // A failed opening from the reader entry keeps the library open and
  // resets neither width nor Auto Follow; a successful one closes it and
  // focus lands back on the (remounted) reader entry, width retained.
  const fixtureInvoke = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_change' &&
      (args as { change: { action: string } }).change.action === 'open') throw Error('Invalid Example')
    return fixtureInvoke(command, args)
  })
  vi.mocked(confirm).mockResolvedValue(true)
  vi.mocked(open).mockResolvedValueOnce('bad.example')
  await act(async () => fireEvent.click(readerLibraryButton()))
  dialog = within(await screen.findByRole('dialog', { name: 'Example Library' }))
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Open Example File…' })))
  await dialog.findByText(/Invalid Example/)
  expect(screen.getByRole('dialog', { name: 'Example Library' })).toBeTruthy()
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Close' })))
  expect(document.activeElement).toBe(readerLibraryButton())
  vi.mocked(invoke).mockImplementation(fixtureInvoke)
  vi.mocked(open).mockResolvedValueOnce('other.example')
  await act(async () => fireEvent.click(readerLibraryButton()))
  dialog = within(await screen.findByRole('dialog', { name: 'Example Library' }))
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Open Example File…' })))
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull())
  await waitFor(() => expect(document.activeElement).toBe(readerLibraryButton()))
  expect(dock().style.width).toBe('720px')
  fireEvent.click(settings())
  expect(widthSelect().value).toBe('720')
  expect(autoFollowToggle().checked).toBe(false)
  fireEvent.keyDown(autoFollowToggle(), { key: 'Escape' })

  // 13: with the reader collapsed, Save/Export from the header entry
  // return focus to that entry once the transaction unlocks, not to the
  // side tab. The cases above only closed the library while idle or
  // docked, where an entry is already enabled at close time; here both
  // entries are disabled while the transaction finishes and the side
  // tab is focusable, which used to count as a successful return.
  // Docked, opened from the reader entry: same transaction, focus
  // returns to the reader entry.
  await act(async () => fireEvent.click(readerLibraryButton()))
  dialog = within(await screen.findByRole('dialog', { name: 'Example Library' }))
  vi.mocked(save).mockResolvedValueOnce('saved.example')
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Save Example…' })))
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull())
  await waitFor(() => expect(document.activeElement).toBe(readerLibraryButton()))
  for (const [action, path] of [['Save Example…', 'saved.example'], ['Export HTML…', 'out.html']] as const) {
    fireEvent.click(screen.getByRole('button', { name: 'Collapse' }))
    expect(await screen.findByRole('button', { name: 'Show Example' })).toBeTruthy()
    await act(async () => fireEvent.click(exampleLibraryButton()))
    dialog = within(await screen.findByRole('dialog', { name: 'Example Library' }))
    vi.mocked(save).mockResolvedValueOnce(path)
    await act(async () => fireEvent.click(dialog.getByRole('button', { name: action })))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Example Library' })).toBeNull())
    await waitFor(() => expect(exampleLibraryButton().disabled).toBe(false))
    await waitFor(() => expect(document.activeElement).toBe(exampleLibraryButton()))
    await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Show Example' })))
    await screen.findByRole('button', { name: 'Undock' })
  }

  // If the reader entry disappears while the library is open (here the
  // reader is hidden by closing the Example), focus falls back to the
  // header entry instead of the side tab.
  await act(async () => fireEvent.click(readerLibraryButton()))
  dialog = within(await screen.findByRole('dialog', { name: 'Example Library' }))
  vi.mocked(confirm).mockResolvedValueOnce(true)
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Close Example' })))
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull())
  await act(async () => fireEvent.click(dialog.getByRole('button', { name: 'Close' })))
  expect(document.activeElement).toBe(exampleLibraryButton())
  localStorage.removeItem('example-reading-session-' + app.current.reading_id)
}, 20000)

test('Example Locate collapses the docked reader only when it covers the target', async () => {
  const app = await mountSerialExample()
  const stubRect = (element: Element, left: number, top: number, right: number, bottom: number) =>
    vi.spyOn(element as HTMLElement, 'getBoundingClientRect').mockReturnValue(
      { left, top, right, bottom, width: right - left, height: bottom - top, x: left, y: top,
        toJSON: () => ({}) } as DOMRect)
  const locate = async (kind: 'step' | 'tool', id: string) => {
    await act(async () => exampleEvents.get('example-locate')!(
      { payload: { version: app.current.version, target: { kind, id } } }))
  }
  const expand = async () => {
    const sideTab = await screen.findByRole<HTMLButtonElement>('button', { name: 'Show Example' })
    await act(async () => fireEvent.click(sideTab))
    await screen.findByRole('button', { name: 'Undock' })
    // Narrow-window geometry: the reader overlays x=280..700.
    stubRect(document.querySelector('.ex-dock')!, 280, 0, 700, 680)
  }
  const expectCollapsed = async () => {
    const sideTab = await screen.findByRole<HTMLButtonElement>('button', { name: 'Show Example' })
    expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull()
    await waitFor(() => expect(document.activeElement).toBe(sideTab))
  }
  await app.clickAction('Create Example')
  await expand()
  fireEvent.click(autoFollowToggle())
  tab('Workflow')
  const step = () => document.querySelector('[data-example-step="send"]')!
  // Fully visible beside the reader: Locate must not collapse it.
  stubRect(step(), 16, 100, 260, 160)
  await locate('step', 'step-1')
  expect(screen.getByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Show Example' })).toBeNull()
  // Partly covered: collapse to the side tab, keeping the reading state.
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'teaching' } })
  stubRect(step(), 200, 100, 400, 160)
  await locate('step', 'step-1')
  await expectCollapsed()
  await expand()
  expect(screen.getByRole<HTMLInputElement>('searchbox').value).toBe('teaching')
  expect(autoFollowToggle().checked).toBe(false)
  // Fully covered (the reported 700x680 geometry): collapse again.
  tab('Workflow')
  stubRect(step(), 319, 100, 562, 160)
  await locate('step', 'step-1')
  await expectCollapsed()
  // Tool targets follow the same rule.
  await expand()
  tab('Setup')
  stubRect(document.querySelector('[data-example-tool="serial"]')!, 319, 100, 562, 300)
  await locate('tool', 'tool-1')
  await expectCollapsed()
  await expand()
  expect(screen.getByRole<HTMLInputElement>('searchbox').value).toBe('teaching')
  localStorage.removeItem('example-reading-session-' + app.current.reading_id)
})

test('execution window keeps its displayed range during delayed and failed navigation', async () => {
  await mount()
  const original = vi.mocked(invoke).getMockImplementation()!
  const second = deferred<unknown>()
  let attempts = 0
  const rows = (runId: number, offset: number) => ({ run_id: runId, offset, total_executions: 401,
    executions: Array.from({ length: Math.min(200, 401-offset) }, (_, index) => ({
      ...metadata(runId).latest_execution!, step_id: `step-${401-offset-index}`,
    })) })
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'get_last_run_executions') {
      const { runId, offset } = args as { runId: number; offset: number }
      if (offset === 200 && ++attempts === 1) return second.promise
      return rows(runId, offset)
    }
    return original(command, args)
  })
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  await act(async () => state.run.resolve({ ...metadata(71), execution_count: 401, execution_revision: 401 }))
  await screen.findByText('step-401')
  expect(screen.getByText(/Showing 1–200 of 401/)).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Older' }))
  expect(screen.getByText(/Showing 1–200 of 401/)).toBeTruthy()
  await act(async () => second.reject(new Error('window unavailable')))
  await screen.findByText(/window unavailable/)
  expect(screen.getByText('step-401')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Retry' }))
  await screen.findByText('step-201')
  expect(screen.getByText(/Showing 201–400 of 401/)).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Older' }))
  await screen.findByText('step-1')
  expect(screen.getByText(/Showing 401–401 of 401/)).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Newer' }))
  await screen.findByText('step-201')
})

test('Messages read error preserves existing content and retries without contaminating another target', async () => {
  await previousRun()
  const original = vi.mocked(invoke).getMockImplementation()!
  let fail=true
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==='get_last_run_messages'){
      const {runId,target}=args as {runId:number;target:string}
      if(target==='message-2' && fail) throw Error('target unavailable')
      return {run_id:runId,target,revision:1,total_messages:1,offset:0,messages:[target+' content']}
    }
    return original(command,args)
  })
  fireEvent.click(screen.getByRole('tab',{name:'Message 2'}))
  await screen.findByText(/target unavailable/)
  expect(screen.queryByText('Message from run 7')).toBeNull()
  fail=false
  fireEvent.click(screen.getByRole('button',{name:'Retry'}))
  await screen.findByText('message-2 content')
  expect(screen.queryByText(/target unavailable/)).toBeNull()
})

test('collapsed Messages total should track latest metadata',async()=>{
  await mount()
  fireEvent.click(runButton('Simulation'))
  await waitFor(()=>expect(runCalls()).toHaveLength(1))
  await act(async()=>progressChannel().onmessage({type:'progress-batch',run:metadata(50,'running'),completed_step_ids:[]}))
  await screen.findByText('Message from run 50')
  const collapse=screen.getByRole('button',{name:'Messages'})
  const region=collapse.closest('section')!
  const count=()=>vi.mocked(invoke).mock.calls.filter(([cmd])=>cmd==='get_last_run_messages').length
  const before=count()
  fireEvent.click(collapse)
  const latest={...metadata(50,'running'),messages:[{target:'message-1' as const,total:5,revision:5}]}
  await act(async()=>progressChannel().onmessage({type:'progress-batch',run:latest,completed_step_ids:[]}))
  await act(async()=>state.run.resolve({...latest,status:'succeeded'}))
  expect(count()).toBe(before)
  expect(region.textContent).toMatch(/5 messages/i)
})

// Exercise the registered main-window handler, including the Tauri API's
// default destroy after its awaited handler returns without prevention.
async function requestMainClose() {
  const preventDefault = vi.fn()
  await mainClose.handler!({ preventDefault })
  if (!preventDefault.mock.calls.length) await mainClose.destroy()
}
async function mountDirtyTemplate() {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'example_snapshot'
    ? { version: { session: 0, revision: 0 }, draft: null, template: null, saved: true, warnings: [] }
    : original(command, args))
  render(<I18nProvider initialLanguage="en" windowLabel="main"><App /></I18nProvider>)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('create_workflow_draft'))
  tab('Workflow')
  await waitFor(() => expect(runButton('Simulation').disabled).toBe(false))
  await waitFor(() => expect(mainClose.handler).not.toBeNull())
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, out$/ }))
  fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'B1-unwritten' } })
  expect(screen.getByText('Template *')).toBeTruthy()
}
test.each(['New Template', 'Open Template', 'Quit'])('B1 cancel preserves unsaved Template: %s', async action => {
  await mountDirtyTemplate()
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  const calls = vi.mocked(invoke).mock.calls.length
  await act(async () => {
    if (action === 'Quit') await requestMainClose()
    else fireEvent.click(screen.getByRole('button', { name: action }))
  })
  expect(message).toHaveBeenCalledTimes(1)
  expect(open).not.toHaveBeenCalled()
  expect(save).not.toHaveBeenCalled()
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(vi.mocked(invoke).mock.calls.slice(calls).map(([command]) => command)).not.toContain('create_workflow_draft')
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe('B1-unwritten')
})

async function b1Action(action: string) {
  await act(async () => {
    if (action === 'Quit') await requestMainClose()
    else fireEvent.click(screen.getByRole('button', { name: action }))
  })
}
const b1Writes = () => vi.mocked(invoke).mock.calls.filter(([command]) => command === 'save_workflow_template')
const b1Actions = ['New Template', 'Open Template', 'Quit'] as const

test.each(b1Actions.flatMap(action => ['Save and Continue', 'Discard and Continue'].map(choice => [action, choice] as const)))(
  'B1 %s: %s completes only the authorized operation', async (action, choice) => {
    await mountDirtyTemplate()
    const original = vi.mocked(invoke).getMockImplementation()!
    const blank = { ...structuredClone(draft), name: 'Untitled', workflow: { ...draft.workflow, steps: [] } }
    const other = { ...structuredClone(draft), name: 'B' }
    const sequence: string[] = []
    const files = new Map([['A.json', JSON.stringify(draft)], ['B.json', JSON.stringify(other)]])
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      if (command === 'create_workflow_draft') { sequence.push('new'); return JSON.stringify(blank) }
      if (command === 'save_workflow_template') {
        sequence.push('write')
        const { path, templateJson } = args as { path: string; templateJson: string }
        files.set(path, templateJson)
        return templateJson
      }
      if (command === 'load_workflow_template') { sequence.push('read'); return files.get((args as { path: string }).path) }
      return original(command, args)
    })
    vi.mocked(message).mockResolvedValueOnce(choice)
    vi.mocked(save).mockImplementationOnce(async () => { sequence.push('save-picker'); return 'C.json' })
    vi.mocked(open).mockImplementationOnce(async () => { sequence.push('open-picker'); return 'B.json' })
    mainClose.destroy.mockImplementationOnce(async () => { sequence.push('quit') })
    await b1Action(action)
    const saving = choice === 'Save and Continue'
    expect(sequence).toEqual([
      ...(saving ? ['save-picker', 'write'] : []),
      ...(action === 'New Template' ? ['new'] : action === 'Open Template' ? ['open-picker', 'read'] : ['quit']),
    ])
    expect(files.get('A.json')).toBe(JSON.stringify(draft))
    if (saving) expect(allWorkflowSteps(JSON.parse(files.get('C.json')!).workflow.steps).find(step => step.id === 'out')).toMatchObject({ name: 'B1-unwritten' })
    else expect(files.has('C.json')).toBe(false)
    expect(b1Writes()).toHaveLength(saving ? 1 : 0)
    if (action !== 'Quit') expect(screen.queryByText('Template *')).toBeNull()
  },
)

test.each(b1Actions)('B1 save cancellation or write rejection never continues %s; retries safely', async action => {
  await mountDirtyTemplate()
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(message).mockResolvedValue('Save and Continue')
  vi.mocked(save).mockResolvedValueOnce(null) // Native picker also returns null when overwrite is declined.
  await b1Action(action)
  expect(b1Writes()).toHaveLength(0)
  expect(open).not.toHaveBeenCalled()
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(screen.getByText('Template *')).toBeTruthy()
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'save_workflow_template') throw Error('write refused: disk full')
    return original(command, args)
  })
  await b1Action(action)
  expect(b1Writes()).toHaveLength(1)
  expect(screen.getByText(/write refused: disk full/)).toBeTruthy()
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
  expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe('B1-unwritten')
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'create_workflow_draft')).toHaveLength(1)
  vi.mocked(invoke).mockImplementation(original)
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  await b1Action(action)
  expect(message).toHaveBeenCalledTimes(3)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(false)
})

test.each([null, '', '{', '{}', JSON.stringify({ ...draft, workflow: { ...draft.workflow, steps: [null] } })])(
  'B1 unconfirmed save reply %s cannot overwrite or replace the current Template', async reply => {
    await mountDirtyTemplate()
    const original = vi.mocked(invoke).getMockImplementation()!
    vi.mocked(message).mockResolvedValueOnce('Save and Continue')
    vi.mocked(invoke).mockImplementation(async (command, args) => command === 'save_workflow_template' ? reply : original(command, args))
    await b1Action('New Template')
    expect(b1Writes()).toHaveLength(1)
    expect(screen.getByText(/The Template save could not be confirmed/)).toBeTruthy()
    expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe('B1-unwritten')
    expect(screen.getByText('Template *')).toBeTruthy()
    expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'create_workflow_draft')).toHaveLength(1)
  },
)

test('B1 decision is held through simultaneous New/Open/Save/close; unknown or rejected dialog leaves retry available', async () => {
  await mountDirtyTemplate()
  const choice = deferred<string>()
  vi.mocked(message).mockReturnValueOnce(choice.promise)
  await b1Action('New Template')
  for (const action of ['New Template', 'Open Template', 'Save Template'])
    expect(screen.getByRole<HTMLButtonElement>('button', { name: action }).disabled).toBe(true)
  await b1Action('Open Template')
  await b1Action('Quit')
  await b1Action('Quit')
  expect(message).toHaveBeenCalledTimes(1)
  expect(mainClose.destroy).not.toHaveBeenCalled()
  await act(async () => choice.resolve('unexpected'))
  expect(screen.getByText('Template *')).toBeTruthy()
  vi.mocked(message).mockRejectedValueOnce(Error('Dialog unavailable'))
  await b1Action('Quit')
  expect(screen.getByText(/Dialog unavailable/)).toBeTruthy()
  expect(mainClose.destroy).not.toHaveBeenCalled()
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  await b1Action('Quit')
  expect(message).toHaveBeenCalledTimes(3)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(false)
})

test('B1 quit waits for a pending ordinary Save, and a failed native destroy allows explicit retry', async () => {
  await mountDirtyTemplate()
  const original = vi.mocked(invoke).getMockImplementation()!
  const response = deferred<string>()
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'save_workflow_template' ? response.promise : original(command, args))
  await b1Action('Save Template')
  expect(b1Writes()).toHaveLength(1)
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(message).not.toHaveBeenCalled()
  await act(async () => response.resolve((b1Writes()[0][1] as { templateJson: string }).templateJson))
  expect(screen.queryByText('Template *')).toBeNull()
  mainClose.destroy.mockRejectedValueOnce(Error('Native close denied'))
  await b1Action('Quit')
  expect(screen.getByText(/Native close denied/)).toBeTruthy()
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(2)
  expect(b1Writes()).toHaveLength(1)
})

test('B1 discard and cancelled/invalid Open retain Last Run; save and cancelled Open retains saved state', async () => {
  await mountDirtyTemplate()
  fireEvent.click(runButton('Simulation'))
  await finish(7)
  await screen.findByText('Message from run 7')
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(message).mockResolvedValue('Discard and Continue')
  vi.mocked(open).mockResolvedValueOnce(null)
  await b1Action('Open Template')
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(screen.getByText('Message from run 7')).toBeTruthy()
  vi.mocked(open).mockResolvedValueOnce('broken.json')
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'load_workflow_template' ? '{}' : original(command, args))
  await b1Action('Open Template')
  expect(screen.getByText(/Invalid Template reply/)).toBeTruthy()
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(screen.getByText('Message from run 7')).toBeTruthy()
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  vi.mocked(open).mockResolvedValueOnce(null)
  await b1Action('Open Template')
  expect(b1Writes()).toHaveLength(1)
  expect(screen.queryByText('Template *')).toBeNull()
  expect(screen.getByText('Message from run 7')).toBeTruthy()
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'clear_last_run')).toHaveLength(0)
})

test('B1 Example Template save is independent of Example discard: cancel retains the active Example', async () => {
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.clickAction('Save Example')
  const changed = { ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }
  await app.apply(changed, 'b1-resource')
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(screen.getByText('Examples *')).toBeTruthy()
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  vi.mocked(confirm).mockResolvedValueOnce(false)
  await app.clickAction('Open Template')
  const extracts = vi.mocked(invoke).mock.calls.filter(([command, args]) => command === 'example_change' &&
    (args as { change: { action: string } }).change.action === 'extract')
  expect(extracts).toHaveLength(1)
  expect(screen.queryByText('Template *')).toBeNull()
  expect(screen.getByText('Examples *')).toBeTruthy()
  expect(open).not.toHaveBeenCalled()
  await expectCurrentExample('Training')
})

test('B1 exact reversion is clean, and Untitled re-edit is protected with current Traditional Chinese labels', async () => {
  state.currentDraft.name = 'Untitled'
  await mountDirtyTemplate()
  fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'Voltage' } })
  expect(screen.queryByText('Template *')).toBeNull()
  vi.mocked(open).mockResolvedValueOnce(null)
  await b1Action('Open Template')
  expect(message).not.toHaveBeenCalled()
  fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'B1-unwritten' } })
  fireEvent.click(screen.getByRole('button', { name: 'Switch language to 繁體中文' }))
  vi.mocked(message).mockResolvedValueOnce('取消')
  await b1Action('Quit')
  expect(message).toHaveBeenCalledWith(expect.stringContaining('「Untitled」'), expect.objectContaining({
    title: '範本尚未儲存', buttons: { yes: '儲存並繼續', no: '捨棄並繼續', cancel: '取消' },
  }))
  expect(mainClose.destroy).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('button', { name: '切換語言為 English' }))
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  await b1Action('New Template')
  expect(message).toHaveBeenCalledWith(expect.stringContaining('“Untitled”'), expect.objectContaining({ title: 'Unsaved Template' }))
  expect(screen.getByText('Template *')).toBeTruthy()
})

test.each(['Save and Continue', 'Discard and Continue', 'Cancel'])('B1 Open same file: %s', async choice => {
  await mountDirtyTemplate()
  const path = '範本 A.json'
  let disk = JSON.stringify(draft)
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'save_workflow_template') {
      expect((args as { path: string }).path).toBe(path)
      disk = (args as { templateJson: string }).templateJson
      return disk
    }
    if (command === 'load_workflow_template') {
      expect((args as { path: string }).path).toBe(path)
      return disk
    }
    return original(command, args)
  })
  vi.mocked(open).mockResolvedValueOnce(path)
  vi.mocked(save).mockResolvedValueOnce(path)
  vi.mocked(message).mockResolvedValueOnce(choice)
  await b1Action('Open Template')
  if (choice === 'Cancel') {
    expect(open).not.toHaveBeenCalled()
    expect(screen.getByText('Template *')).toBeTruthy()
  } else {
    expect(screen.queryByText('Template *')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: /Step .*?, out$/ }))
  }
  expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe(choice === 'Discard and Continue' ? 'Voltage' : 'B1-unwritten')
  expect(b1Writes()).toHaveLength(choice === 'Save and Continue' ? 1 : 0)
})

test('B1 delayed save locks editing and aborts if a newer draft reaches the editor; New invalid candidate or failed Run cleanup preserves the draft', async () => {
  await mountDirtyTemplate()
  fireEvent.click(runButton('Simulation'))
  await finish(7)
  await screen.findByText('Message from run 7')
  const original = vi.mocked(invoke).getMockImplementation()!
  const reply = deferred<string>()
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'save_workflow_template' ? reply.promise : original(command, args))
  vi.mocked(open).mockResolvedValueOnce(null)
  await b1Action('Open Template')
  const input = screen.getByLabelText<HTMLInputElement>('Output name')
  expect(input.matches(':disabled')).toBe(true)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Open Template' }).disabled).toBe(true)
  // Even a synthetic change event reaching the disabled field cannot
  // make the earlier write authorize a replacement of newer contents.
  fireEvent.change(input, { target: { value: 'newer B1 edit' } })
  await act(async () => reply.resolve((b1Writes()[0][1] as { templateJson: string }).templateJson))
  // The UI either rejected the synthetic edit, or aborted the old decision.
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(false)
  if (!screen.queryByText('Template *')) {
    fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'newer B1 edit' } })
  } else {
    expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe('newer B1 edit')
  }
  vi.mocked(message).mockResolvedValue('Discard and Continue')
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'create_workflow_draft' ? '{}' : original(command, args))
  const clears = vi.mocked(invoke).mock.calls.filter(([command]) => command === 'clear_last_run').length
  await b1Action('New Template')
  expect(screen.getByText(/Invalid Template reply/)).toBeTruthy()
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'clear_last_run')).toHaveLength(clears)
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'clear_last_run') throw Error('Run cleanup refused')
    return original(command, args)
  })
  await b1Action('New Template')
  expect(screen.getByText(/Run cleanup refused/)).toBeTruthy()
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe('newer B1 edit')
})

test.each(b1Actions)('B1 independent Example confirmation cancels %s without discarding a dirty Template', async action => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.clickAction('Save Example')
  const changed = { ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }
  await app.apply(changed, 'b1-independent')
  vi.mocked(message).mockResolvedValueOnce('Discard and Continue')
  vi.mocked(confirm).mockResolvedValueOnce(false)
  const before = app.current
  await b1Action(action)
  expect(confirm).toHaveBeenCalledWith(expect.stringContaining('separate from saving the Template'))
  expect(app.current).toBe(before)
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(screen.getByText('Examples *')).toBeTruthy()
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
})

test('B1 pending Example application changing execution files invalidates an earlier discard decision', async () => {
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.apply({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }, 'b1-first')
  app.pending({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 3 } } })
  vi.mocked(message).mockResolvedValueOnce('Discard and Continue').mockResolvedValueOnce('Apply')
  await app.clickAction('New Template')
  expect(app.current.draft.files['resources/send.bin'].token).toBe(3)
  expect(screen.getByText(/The Template changed while this operation was pending/)).toBeTruthy()
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(invoke).not.toHaveBeenCalledWith('example_change', expect.objectContaining({ change: expect.objectContaining({ action: 'replace-template' }) }))
})

// Model the existing backend export receipt, permanent file read-back
// and ownership-checked close-example (destination=null, no re-export).
function quitExportFixture() {
  const original = vi.mocked(invoke).getMockImplementation()!
  let permanent: WorkflowDraft | undefined
  let cleared: Snapshot | undefined
  const actions: string[] = []
  const faults = { close: false, child: false, read: false, staleRead: false }
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'example_change') {
      const { change, version } = args as { change: { action: string; template?: string; destination?: string | null }; version: Version }
      actions.push(change.action)
      if (change.action === 'extract') {
        permanent = JSON.parse(change.template!)
        for (const step of allWorkflowSteps(permanent!.workflow.steps)) {
          if (step.type === 'tool-action' && step.action === 'send-file') step.arguments.path = '/permanent/example-resources-a/resources/send.bin'
          if (step.type === 'bg-interaction' && step.operation.kind === 'command' && step.operation.command === 'serial-send-file')
            step.operation.arguments.path = '/permanent/example-resources-a/resources/send.bin'
        }
      }
      if (change.action === 'close-example' || change.action === 'clear') {
        if (faults.close) throw Error('Example clear rejected')
        if (change.action === 'close-example') {
          expect(change.destination).toBeNull()
          expect(JSON.parse(change.template!)).toEqual(permanent)
        }
        cleared = { version: { session: version.session + 1, revision: version.revision + 1 }, draft: null, template: null, saved: true, warnings: [] }
        return cleared
      }
    }
    if (command === 'load_workflow_template' && (args as { path: string }).path === 'saved.json' && permanent) {
      if (faults.read) throw Error('Export read refused')
      if (faults.staleRead) return JSON.stringify(draft)
      return JSON.stringify(permanent)
    }
    if (command === 'check_serial_send_files') return []
    if (command === 'example_snapshot' && cleared) return cleared
    if (command === 'example_window' && cleared && (args as { label: string; action: string }).label === 'example-editor' &&
        (args as { action: string }).action === 'close' && faults.child) throw Error('Editor close rejected')
    return original(command, args)
  })
  return { actions, faults, get permanent() { return permanent }, get cleared() { return cleared } }
}

test('B1 an Example close failure after Template export does not close or replay the save; committed cleanup retries without another close', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.apply({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }, 'b1-before-close')
  const { actions, faults } = quitExportFixture()
  faults.close = true
  faults.child = true
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  await b1Action('Quit')
  expect(screen.getByText(/Example clear rejected/)).toBeTruthy()
  expect(screen.queryByText('Template *')).toBeNull()
  expect(screen.getByText('Examples *')).toBeTruthy()
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(actions).toEqual(['extract', 'close-example'])
  faults.close = false
  await b1Action('Quit')
  expect(screen.getByText(/Editor close rejected/)).toBeTruthy()
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(actions).toEqual(['extract', 'close-example', 'close-example'])
  faults.child = false
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  expect(actions).toEqual(['extract', 'close-example', 'close-example'])
})

test('B1 an empty Example extraction reply without its receipt does not mark the Template saved or quit', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.apply({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }, 'b1-extract')
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'example_change' &&
    (args as { change: { action: string } }).change.action === 'extract' ? null : original(command, args))
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  await b1Action('Quit')
  expect(screen.getByText(/Template export could not be confirmed/)).toBeTruthy()
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(invoke).not.toHaveBeenCalledWith('example_change', expect.objectContaining({ change: expect.objectContaining({ action: 'clear' }) }))
})

test('B1 main-window initialization cannot accept edits before its close guard and Example snapshot are ready', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  const initial = deferred<Snapshot>()
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'example_snapshot' ? initial.promise : original(command, args))
  render(<I18nProvider initialLanguage="en" windowLabel="main"><App /></I18nProvider>)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('create_workflow_draft'))
  tab('Workflow')
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(true)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(true)
  expect(runButton('Simulation').disabled).toBe(true)
  await waitFor(() => expect(mainClose.handler).not.toBeNull())
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  await act(async () => initial.resolve({ version: { session: 0, revision: 0 }, template: null, draft: null, saved: true, warnings: [] }))
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(false))
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, out$/ }))
  fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'new edit' } })
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  await b1Action('Quit')
  expect(message).toHaveBeenCalledTimes(1)
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(screen.getByText('Template *')).toBeTruthy()
})

test.each(['Save Template', 'New Template', 'Open Template', 'Quit'])('B1 stale canonical Save reply cannot overwrite or authorize %s', async action => {
  await mountDirtyTemplate()
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  vi.mocked(invoke).mockImplementation(async (command, args) =>
    command === 'save_workflow_template' ? JSON.stringify(draft) : original(command, args))
  await b1Action(action)
  expect(b1Writes()).toHaveLength(1)
  expect(screen.getByText(/Template save could not be confirmed/)).toBeTruthy()
  expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe('B1-unwritten')
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'create_workflow_draft')).toHaveLength(1)
})

test('B1 independent canonical verification accepts normalized defaults and key ordering but rejects a nested malformed save response', async () => {
  state.currentDraft.backgrounds = []
  await mountDirtyTemplate()
  const original = vi.mocked(invoke).getMockImplementation()!
  let wrong = true
  vi.mocked(message).mockResolvedValue('Save and Continue')
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'validate_workflow_draft' || command === 'save_workflow_template') {
      const value = JSON.parse((args as { templateJson: string }).templateJson)
      // TemplateWire skips empty backgrounds; serde map key order is
      // independent of the original frontend serialization.
      if (value.backgrounds?.length === 0) delete value.backgrounds
      if (wrong && command === 'save_workflow_template') value.workflow.interaction.buffer.enabled = 'invalid'
      return JSON.stringify(command === 'save_workflow_template'
        ? { workflow: value.workflow, name: value.name, tool_instances: value.tool_instances }
        : value)
    }
    return original(command, args)
  })
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(screen.getByText('Template *')).toBeTruthy()
  wrong = false
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  expect(screen.queryByText('Template *')).toBeNull()
  const submitted = JSON.parse((b1Writes().at(-1)![1] as { templateJson: string }).templateJson)
  expect(submitted.backgrounds).toEqual([])
})

test.each(['New Template', 'Open Template'])('B1 rejects malformed nested candidate before Run cleanup: %s', async action => {
  await mountDirtyTemplate()
  fireEvent.click(runButton('Simulation'))
  await finish(7)
  await screen.findByText('Message from run 7')
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(message).mockResolvedValueOnce('Discard and Continue')
  vi.mocked(open).mockResolvedValueOnce('candidate.json')
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === (action === 'New Template' ? 'create_workflow_draft' : 'load_workflow_template')) {
      const candidate = structuredClone(draft)
      ;(candidate.workflow.interaction.buffer as { enabled: unknown }).enabled = 'bad'
      return JSON.stringify(candidate)
    }
    return original(command, args)
  })
  await b1Action(action)
  expect(invoke).not.toHaveBeenCalledWith('clear_last_run', expect.anything())
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(screen.getByText('Message from run 7')).toBeTruthy()
})

test('B1 a Core-rejected nested candidate never clears Last Run or installs a new draft', async () => {
  await mountDirtyTemplate()
  fireEvent.click(runButton('Simulation'))
  await finish(7)
  await screen.findByText('Message from run 7')
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(message).mockResolvedValueOnce('Discard and Continue')
  vi.mocked(open).mockResolvedValueOnce('candidate.json')
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'load_workflow_template') {
      const candidate = structuredClone(draft)
      ;(allWorkflowSteps(candidate.workflow.steps).find(step => step.id === 'out') as unknown as { value: unknown }).value = { source: 'variable', variable: 9 }
      return JSON.stringify(candidate)
    }
    if (command === 'validate_workflow_draft') throw { message: 'Invalid nested operand', step_id: 'out' }
    return original(command, args)
  })
  await b1Action('Open Template')
  expect(screen.getByText(/Invalid nested operand/)).toBeTruthy()
  expect(invoke).not.toHaveBeenCalledWith('clear_last_run', expect.anything())
  expect(screen.getByText('Message from run 7')).toBeTruthy()
  expect(screen.getByText('Template *')).toBeTruthy()
})

test('B1 successful Example export and native close rejection preserve the verified permanent resource paths and a usable Template', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.apply({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }, 'b1-permanent')
  const { actions } = quitExportFixture()
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  mainClose.destroy.mockRejectedValueOnce(Error('Native close denied'))
  await b1Action('Quit')
  expect(screen.getByText(/Native close denied/)).toBeTruthy()
  expect(screen.queryByText('Template *')).toBeNull()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(false)
  await b1Action('Save Template')
  const write = b1Writes().at(-1)![1] as { templateJson: string }
  expect(JSON.parse(write.templateJson).workflow.steps[0].arguments.path).toBe('/permanent/example-resources-a/resources/send.bin')
  expect(actions).toEqual(['extract', 'close-example'])
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(2)
  expect(actions).toEqual(['extract', 'close-example'])
})

test('B1 stale exported read-back leaves Example active and does not replay the acknowledged extraction', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.apply({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }, 'b1-stale-export')
  const { actions, faults } = quitExportFixture()
  faults.staleRead = true
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  await b1Action('Quit')
  expect(screen.getByText(/permanent execution files could not be confirmed/)).toBeTruthy()
  expect(screen.getByText('Examples *')).toBeTruthy()
  expect(screen.queryByText('Template *')).toBeNull()
  expect(actions).toEqual(['extract'])
  expect(mainClose.destroy).not.toHaveBeenCalled()
  faults.staleRead = false
  await b1Action('Quit')
  expect(actions).toEqual(['extract', 'close-example'])
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
})

test('B1 failed Quit after explicit discard of staged resources gates stale Template and allows a clean replacement', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.apply({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }, 'b1-discard-gate')
  const { actions } = quitExportFixture()
  vi.mocked(message).mockResolvedValueOnce('Discard and Continue')
  mainClose.destroy.mockRejectedValueOnce(Error('Native close denied'))
  await b1Action('Quit')
  expect(screen.getByText(/former execution files may no longer exist/)).toBeTruthy()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(true)
  tab('Workflow')
  expect(runButton('Simulation').disabled).toBe(true)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(false)
  await b1Action('Save Template')
  expect(b1Writes()).toHaveLength(0)
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  await b1Action('New Template')
  expect(b1Writes()).toHaveLength(0)
  expect(save).not.toHaveBeenCalled()
  vi.mocked(message).mockResolvedValueOnce('Discard and Continue')
  await b1Action('Open Template')
  expect(screen.getByText(/former execution files may no longer exist/)).toBeTruthy()
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'load_workflow_template' ? JSON.stringify(draft) : original(command, args))
  vi.mocked(message).mockResolvedValueOnce('Discard and Continue')
  vi.mocked(open).mockResolvedValueOnce('replacement.json')
  await b1Action('Open Template')
  expect(screen.queryByText(/former execution files may no longer exist/)).toBeNull()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(false)
  expect(actions).toEqual(['clear'])
})

test('B1 preserves primary extraction refusal when the completion notification also rejects and releases the lock', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.apply({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }, 'b1-double-failure')
  const original = vi.mocked(invoke).getMockImplementation()!
  const originalEmit = vi.mocked(emitTo).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'example_change' &&
    (args as { change: { action: string } }).change.action === 'extract' ? Promise.reject(Error('primary extraction refusal')) : original(command, args))
  vi.mocked(emitTo).mockImplementation(async (target, event, payload) => {
    if (event === 'example-finish') throw Error('secondary completion delivery failure')
    return originalEmit(target, event, payload)
  })
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  await b1Action('Quit')
  expect(screen.getByText(/primary extraction refusal.*secondary completion delivery failure/s)).toBeTruthy()
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(false)
  vi.mocked(emitTo).mockImplementation(originalEmit)
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  await b1Action('Quit')
  expect(message).toHaveBeenCalledTimes(2)
})

test('B1 ordinary Example Save followed by a failed clean Quit still restores the verified exported resource without re-saving', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.apply({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }, 'b1-prior-export')
  const { actions } = quitExportFixture()
  await app.clickAction('Save Template')
  expect(screen.queryByText('Template *')).toBeNull()
  expect(actions).toEqual(['extract'])
  mainClose.destroy.mockRejectedValueOnce(Error('Native close denied'))
  await b1Action('Quit')
  expect(screen.getByText(/Native close denied/)).toBeTruthy()
  expect(message).not.toHaveBeenCalled()
  expect(actions).toEqual(['extract', 'close-example'])
  await b1Action('Save Template')
  expect(JSON.parse((b1Writes().at(-1)![1] as { templateJson: string }).templateJson).workflow.steps[0].arguments.path)
    .toBe('/permanent/example-resources-a/resources/send.bin')
})

test('B1 explicit discard of a resource-free Workflow does not lock standalone editing after failed Quit', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  tab('Workflow')
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Clear Workflow' })))
  const { actions } = quitExportFixture()
  expect(screen.getByText('Template *')).toBeTruthy()
  vi.mocked(message).mockResolvedValueOnce('Discard and Continue')
  mainClose.destroy.mockRejectedValueOnce(Error('Native close denied'))
  await b1Action('Quit')
  expect(screen.getByText(/Native close denied/)).toBeTruthy()
  expect(screen.queryByText(/former execution files may no longer exist/)).toBeNull()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(false)
  await b1Action('Save Template')
  expect(JSON.parse((b1Writes().at(-1)![1] as { templateJson: string }).templateJson).workflow.steps).toEqual([])
  expect(actions).toEqual(['clear'])
})

test('B1 confirmed export with missing permanent file warning leaves Example active before any clear', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.apply({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }, 'b1-missing-export')
  const { actions } = quitExportFixture()
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) =>
    command === 'check_serial_send_files' ? ['permanent dependency missing'] : original(command, args))
  vi.mocked(message).mockResolvedValueOnce('Save and Continue')
  await b1Action('Quit')
  expect(screen.getByText(/Exported Template resources could not be confirmed/)).toBeTruthy()
  expect(screen.getByText('Examples *')).toBeTruthy()
  expect(actions).toEqual(['extract'])
  expect(mainClose.destroy).not.toHaveBeenCalled()
})

test('B1 valid nested FG/BG export paths are the only content allowed to differ during recovery', async () => {
  const { verifiedExportTemplate } = await import('../src/templateReplies')
  const submitted: WorkflowDraft = {
    ...structuredClone(draft), tool_instances: [{ id: 'serial', tool: 'serial', setup: {
      transport: 'serial', baud: 115200, data_bits: 8, parity: 'none', stop_bits: 1, flow_control: 'none', timeout_ms: 1000,
    } }],
    workflow: { ...draft.workflow, steps: [{ type: 'for', id: 'loop', variable: 'i', range: { start: '1', stop: '2', step: '1' }, steps: [
      { type: 'tool-action', id: 'fg', target: 'serial', action: 'send-file', arguments: { path: '/retired/fg.bin' } },
      { type: 'bg-interaction', id: 'bg', background_id: 'bg-serial', timeout_ms: null,
        operation: { kind: 'command', command: 'serial-send-file', wait_for_completion: true, arguments: { path: '/retired/bg.bin' } } },
    ] }] },
  }
  const exported = structuredClone(submitted)
  const steps = allWorkflowSteps(exported.workflow.steps)
  const fg = steps.find(step => step.type === 'tool-action')!
  const bg = steps.find(step => step.type === 'bg-interaction')!
  if (fg.type !== 'tool-action' || bg.type !== 'bg-interaction' || bg.operation.kind !== 'command' || bg.operation.command !== 'serial-send-file') throw Error('Invalid fixture')
  fg.arguments.path = '/permanent/example-resources-x/resources/fg.bin'
  bg.operation.arguments.path = '/permanent/example-resources-x/resources/bg.bin'
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'load_workflow_template' ? JSON.stringify(exported)
    : command === 'check_serial_send_files' ? [] : original(command, args))
  expect(await verifiedExportTemplate('saved.json', JSON.stringify(submitted))).toEqual(exported)
  fg.arguments.path = '/retired/fg.bin'
  await expect(verifiedExportTemplate('saved.json', JSON.stringify(submitted))).rejects.toThrow(/Invalid exported Template resource path/)
  fg.arguments.path = '/permanent/example-resources-x/resources/fg.bin'
  bg.operation.wait_for_completion = false
  await expect(verifiedExportTemplate('saved.json', JSON.stringify(submitted))).rejects.toThrow(/Invalid exported Template reply/)
})

test.each(['create', 'open', 'open-library', 'load-template'] as const)(
  'B1 pending Quit child cleanup must succeed before a new Example operation: %s',
  async action => {
    mainClose.destroy.mockReset().mockResolvedValue(undefined)
    const app = await mountSerialExample()
    await app.clickAction('Create Example')
    expect(invoke).not.toHaveBeenCalledWith('example_window', expect.objectContaining({ action: 'close' }))
    await app.apply({ ...app.current.draft, files: { 'resources/send.bin': { ...app.file, token: 2 } } }, 'b1-pending-window')
    const { actions, faults } = quitExportFixture()
    const original = vi.mocked(invoke).getMockImplementation()!
    const events: string[] = []
    let oldViewer = 1, viewerFails = true
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      if (command === 'example_built_ins') return [{ id: 'demo', title: 'Demo exercise', category: '', description: '',
        language: 'en', tags: [], difficulty: 'beginner', required_tools: [] }]
      if (command === 'example_library_template') return { needs_destination: false, id: 'demo' }
      if (command === 'example_window') {
        const { label, action: windowAction } = args as { label: string; action: string }
        if (label === 'example-viewer' && windowAction === 'exists') return oldViewer || false
        if (label === 'example-viewer' && windowAction === 'close') {
          events.push('close-viewer')
          if (viewerFails) throw Error('Viewer close rejected')
          oldViewer = 0
          return true
        }
        if (label === 'example-editor' && windowAction === 'close') events.push('close-editor')
      }
      if (command === 'example_change') events.push((args as { change: { action: string } }).change.action)
      return original(command, args)
    })
    faults.child = true
    vi.mocked(message).mockResolvedValueOnce('Save and Continue')
    await b1Action('Quit')
    expect(screen.getByText(/Viewer close rejected.*Editor close rejected/s)).toBeTruthy()
    expect(mainClose.destroy).not.toHaveBeenCalled()
    expect(actions).toEqual(['extract', 'close-example'])
    // The permanent standalone Template remains usable while child cleanup is pending.
    await b1Action('Save Template')
    expect(JSON.parse((b1Writes().at(-1)![1] as { templateJson: string }).templateJson).workflow.steps[0].arguments.path)
      .toBe('/permanent/example-resources-a/resources/send.bin')
    expect(events.filter(event => event === 'close-editor')).toHaveLength(1)
    const operate = async () => {
      if (action === 'create') await app.clickAction('Create Example')
      else if (action === 'open') {
        vi.mocked(open).mockResolvedValueOnce('other.example')
        await chooseExampleFile()
      } else {
        const dialog = await openExampleLibrary()
        fireEvent.click(await dialog.findByRole('button', { name: /Demo exercise/ }))
        await act(async () => fireEvent.click(dialog.getByRole('button', { name: action === 'open-library' ? 'Open Example' : 'Load Template Only' })))
      }
    }
    await operate()
    expect(actions).toEqual(['extract', 'close-example'])
    expect(screen.getByText(/Viewer close rejected.*Editor close rejected/s)).toBeTruthy()
    viewerFails = false
    await operate()
    expect(actions).toEqual(['extract', 'close-example'])
    expect(screen.getByText(/Editor close rejected/)).toBeTruthy()
    expect(oldViewer).toBe(0)
    faults.child = false
    await operate()
    expect(actions).toEqual(['extract', 'close-example', action])
    expect(events.indexOf(action)).toBeGreaterThan(events.lastIndexOf('close-editor'))
    expect(events.filter(event => event === 'close-viewer')).toHaveLength(3)
    expect(mainClose.destroy).not.toHaveBeenCalled()
    const closedEditorCount = events.filter(event => event === 'close-editor').length
    vi.mocked(open).mockResolvedValueOnce('another.example')
    await chooseExampleFile()
    expect(actions.at(-1)).toBe('open')
    expect(events.filter(event => event === 'close-editor')).toHaveLength(closedEditorCount)
  },
)

test('B1 resource-free committed Quit also gates a new Example until old child cleanup completes', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  tab('Workflow')
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Clear Workflow' })))
  const { actions, faults } = quitExportFixture()
  faults.child = true
  vi.mocked(message).mockResolvedValueOnce('Discard and Continue')
  await b1Action('Quit')
  expect(screen.getByText(/Editor close rejected/)).toBeTruthy()
  expect(screen.queryByText(/former execution files may no longer exist/)).toBeNull()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Save Template' }).disabled).toBe(false)
  vi.mocked(open).mockResolvedValueOnce('other.example')
  await chooseExampleFile()
  expect(actions).toEqual(['clear'])
  expect(screen.getByText(/Editor close rejected/)).toBeTruthy()
  faults.child = false
  vi.mocked(open).mockResolvedValueOnce('other.example')
  await chooseExampleFile()
  expect(actions).toEqual(['clear', 'open'])
  expect(mainClose.destroy).not.toHaveBeenCalled()
})

async function mountBlankStartupFailure(failure: 'snapshot' | 'listener' = 'snapshot') {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  state.currentDraft = { ...structuredClone(draft), name: 'Untitled', workflow: { ...draft.workflow, steps: [] } }
  const original = vi.mocked(invoke).getMockImplementation()!
  const emptySnapshot: Snapshot = { version: { session: 0, revision: 0 }, draft: null, template: null, saved: true, warnings: [] }
  let reply = async () => { throw Error('Snapshot unavailable'); return emptySnapshot }
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'example_snapshot' ? reply() : original(command, args))
  if (failure === 'listener') rejectListener.add('example-submit')
  render(<I18nProvider initialLanguage="en" windowLabel="main"><App /></I18nProvider>)
  await screen.findByText(failure === 'listener' ? /Registration failed/ : /Snapshot unavailable/)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('create_workflow_draft'))
  await waitFor(() => expect(screen.queryByText(/Creating template draft/i)).toBeNull())
  await waitFor(() => expect(mainClose.handler).not.toBeNull())
  return { emptySnapshot, setReply: (next: typeof reply) => { reply = next } }
}

test.each(['snapshot', 'listener'] as const)(
  'B1 clean untouched startup can exit after persistent %s failure without releasing editing', async failure => {
    const startup = await mountBlankStartupFailure(failure)
    tab('Workflow')
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(true)
    expect(runButton('Simulation').disabled).toBe(true)
    const retry = deferred<Snapshot>()
    startup.setReply(() => retry.promise)
    await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
    await b1Action('Quit')
    expect(mainClose.destroy).not.toHaveBeenCalled()
    await act(async () => retry.reject(Error('Snapshot unavailable again')))
    await screen.findByText(/Snapshot unavailable again/)
    const closing = deferred<void>()
    mainClose.destroy.mockImplementationOnce(() => closing.promise)
    let first: Promise<void>
    await act(async () => { first = requestMainClose() })
    expect(mainClose.destroy).toHaveBeenCalledTimes(1)
    await b1Action('Quit')
    expect(mainClose.destroy).toHaveBeenCalledTimes(1)
    await act(async () => { closing.reject(Error('Close refused')); await first! })
    expect(screen.getByText(/Close refused/)).toBeTruthy()
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(true)
    await b1Action('Quit')
    expect(mainClose.destroy).toHaveBeenCalledTimes(2)
    expect(message).not.toHaveBeenCalled()
    expect(b1Writes()).toHaveLength(0)
  },
)

test('B1 failed startup retry success restores normal dirty close protection', async () => {
  const startup = await mountBlankStartupFailure()
  startup.setReply(async () => startup.emptySnapshot)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  tab('Workflow')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(false))
  state.currentDraft = structuredClone(draft)
  await b1Action('New Template')
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, out$/ }))
  fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'edited after retry' } })
  expect(screen.getByText('Template *')).toBeTruthy()
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  await b1Action('Quit')
  expect(message).toHaveBeenCalledTimes(1)
  expect(mainClose.destroy).not.toHaveBeenCalled()
})

function toggleMetersBackground() {
  tab('Setup')
  const expandMeter = screen.queryByRole('button', { name: 'Expand meters-1' })
  if (expandMeter) fireEvent.click(expandMeter)
  const meter = within(screen.getByRole('button', { name: 'Collapse meters-1' }).closest('fieldset')!)
  const expand = meter.queryByRole('button', { name: 'Expand Background Streaming' })
  if (expand) fireEvent.click(expand)
  return meter.getByLabelText('Enable Background Streaming') as HTMLInputElement
}

test.each(b1Actions)('B1 actual Background Streaming on/off restores clean Template before %s', async action => {
  state.currentDraft = backgroundDraft(1)
  delete state.currentDraft.backgrounds
  state.currentDraft.workflow.steps.shift()
  await mountDirtyTemplate()
  fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'Voltage' } })
  expect(screen.queryByText('Template *')).toBeNull()
  const checkbox = toggleMetersBackground()
  fireEvent.click(checkbox)
  expect(screen.getByText('Template *')).toBeTruthy()
  fireEvent.click(checkbox)
  expect(screen.queryByText('Template *')).toBeNull()
  tab('Workflow')
  vi.mocked(open).mockResolvedValueOnce(null)
  await b1Action(action)
  expect(message).not.toHaveBeenCalled()
  if (action === 'Quit') expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  if (action === 'Open Template') expect(open).toHaveBeenCalledTimes(1)
})

test.each([['string', 'missing.bin'], ['null', null], ['mixed array', ['missing.bin', 1]], ['thrown', new Error('File check refused')]] as const)(
  'B1 Serial file check %s failure preserves dirty draft and Last Run before Open', async (_, badReply) => {
    await mountDirtyTemplate()
    fireEvent.click(runButton('Simulation'))
    await finish(7)
    await screen.findByText('Message from run 7')
    tab('Output')
    fireEvent.click(screen.getByLabelText('Save charts with template'))
    const originalPanels = screen.getByTestId('chart-panels').textContent
    tab('Workflow')
    const candidate = structuredClone(draft)
    candidate.tool_instances = [{ id: 'serial', tool: 'serial', setup: { transport: 'serial', baud: 115200, data_bits: 8, parity: 'none', stop_bits: 1, flow_control: 'none', timeout_ms: 1000 } }]
    candidate.workflow.steps = [{ type: 'tool-action', id: 'send', target: 'serial', action: 'send-file', arguments: { path: 'missing.bin' } }]
    const original = vi.mocked(invoke).getMockImplementation()!
    let reply: unknown = badReply
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      if (command === 'load_workflow_template') return JSON.stringify(candidate)
      if (command === 'check_serial_send_files') {
        if (reply instanceof Error) throw reply
        return reply
      }
      return original(command, args)
    })
    vi.mocked(message).mockResolvedValueOnce('Discard and Continue')
    vi.mocked(open).mockResolvedValueOnce('candidate.json')
    await b1Action('Open Template')
    expect(invoke).not.toHaveBeenCalledWith('clear_last_run', expect.anything())
    expect(screen.getByText('Template *')).toBeTruthy()
    expect(screen.getByText('Message from run 7')).toBeTruthy()
    tab('Output')
    expect(screen.getByTestId('chart-panels').textContent).toBe(originalPanels)
    expect(screen.getByLabelText<HTMLInputElement>('Save charts with template').checked).toBe(true)
    tab('Workflow')
    reply = ['missing.bin']
    vi.mocked(message).mockResolvedValueOnce('Discard and Continue')
    vi.mocked(open).mockResolvedValueOnce('candidate.json')
    await b1Action('Open Template')
    expect(invoke).toHaveBeenCalledWith('clear_last_run', { runId: 7 })
    expect(screen.getByText(/Serial Send File warning/)).toBeTruthy()
    expect(screen.queryByText('Template *')).toBeNull()
  },
)

test('B1 clean startup failure allows immediate close, but an unusable snapshot is never treated as untouched startup', async () => {
  const startup = await mountBlankStartupFailure()
  mainClose.destroy.mockRejectedValueOnce(Error('Initial close refused'))
  await b1Action('Quit')
  expect(screen.getByText(/Initial close refused/)).toBeTruthy()
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  const partial: Snapshot = {
    ...startup.emptySnapshot, version: { session: 1, revision: 1 }, template: '{}', saved: false,
  }
  startup.setReply(async () => partial)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  await screen.findByText(/Invalid Template reply/)
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  // Same revision retry must validate, not skip the previous parse failure.
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  await screen.findByText(/Invalid Template reply/)
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  startup.setReply(async () => { throw Error('Later snapshot unavailable') })
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  await screen.findByText(/Later snapshot unavailable/)
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
})

test('B1 Example and Template baselines both ignore only reverted empty Background Streaming', async () => {
  const app = await mountSerialExample()
  await app.clickAction('Create Example')
  await app.clickAction('Save Example')
  expect(screen.queryByText('Template *')).toBeNull()
  expect(screen.queryByText('Examples *')).toBeNull()
  tab('Setup')
  const expandSerial = screen.queryByRole('button', { name: 'Expand serial' })
  if (expandSerial) fireEvent.click(expandSerial)
  const serial = within(screen.getByRole('button', { name: 'Collapse serial' }).closest('fieldset')!)
  const expand = serial.queryByRole('button', { name: 'Expand Background Streaming' })
  if (expand) fireEvent.click(expand)
  const checkbox = serial.getByLabelText('Enable Background Streaming')
  fireEvent.click(checkbox)
  expect(screen.getByText('Template *')).toBeTruthy()
  expect(screen.getByText('Examples *')).toBeTruthy()
  fireEvent.click(checkbox)
  expect(screen.queryByText('Template *')).toBeNull()
  expect(screen.queryByText('Examples *')).toBeNull()
  const applyCount = vi.mocked(invoke).mock.calls.filter(([cmd, args]) => cmd === 'example_change' &&
    (args as { change: { action: string } }).change.action === 'apply').length
  await app.clickAction('Save Example')
  expect(vi.mocked(invoke).mock.calls.filter(([cmd, args]) => cmd === 'example_change' &&
    (args as { change: { action: string } }).change.action === 'apply')).toHaveLength(applyCount)
})

test.each([
  ['missing draft', { draft: undefined }],
  ['boolean draft', { draft: false }],
  ['numeric draft', { draft: 0 }],
  ['empty template', { template: '' }],
  ['invalid version ordering', { version: { session: 2, revision: 1 } }],
  ['non-string warning', { warnings: [3] }],
] as const)('B1 startup malformed snapshot rejects %s and retains close/edit protection', async (_, invalid) => {
  const startup = await mountBlankStartupFailure()
  const valid = { ...startup.emptySnapshot, version: { session: 1, revision: 1 } }
  startup.setReply(async () => ({ ...valid, ...invalid }) as unknown as Snapshot)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  tab('Workflow')
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(true)
  expect(runButton('Simulation').disabled).toBe(true)
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  startup.setReply(async () => valid)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(false))
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  expect(message).not.toHaveBeenCalled()
})

test.each([
  ['missing identities/components', {}],
  ['null identity', { identities: [null], components: [] }],
  ['bad identity kind', { identities: [{ id: 'id', kind: 'unexpected', target: 'out' }], components: [] }],
  ['missing components', { identities: [] }],
  ['null component', { identities: [], components: [null] }],
  ['missing component props', { identities: [], components: [{ id: 'bad', content: { type: 'heading' } }] }],
  ['malformed nested components', { identities: [], components: [{ id: 'panel', content: { type: 'panel', props: { children: [null] } } }] }],
] as const)('B1 startup malformed Example document rejects %s before publishing the session', async (_, documentFields) => {
  const startup = await mountBlankStartupFailure()
  const template = JSON.stringify(draft)
  const manifest = { id: 'training', title: 'Training', category: '', description: '', language: 'en', tags: [], difficulty: 'beginner' }
  const valid: Snapshot = { ...startup.emptySnapshot, version: { session: 1, revision: 1 }, template,
    draft: { manifest, files: {}, document: JSON.stringify({ version: 1, identities: exampleIdentities(draft), components: [] }) } }
  const malformed: Snapshot = { ...valid, draft: { ...valid.draft!, document: JSON.stringify({ version: 1, ...documentFields }) } }
  startup.setReply(async () => malformed)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  tab('Workflow')
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(true)
  expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull()
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  startup.setReply(async () => valid)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(false))
  expect(mainClose.destroy).not.toHaveBeenCalled()
})

test.each([
  ['null manifest', { manifest: null }],
  ['null file record', { files: { 'assets/bad': null } }],
  ['invalid file token', { files: { 'assets/bad': { token: 'bad', size: 1, binding: null } } }],
] as const)('B1 startup Example rejects malformed %s before enabling controls', async (_, fields) => {
  const startup = await mountBlankStartupFailure()
  const valid: Snapshot = { ...startup.emptySnapshot, version: { session: 1, revision: 1 }, template: JSON.stringify(draft),
    draft: { manifest: { id: 'demo', title: 'Demo', category: '', description: '', language: 'en', tags: [], difficulty: 'beginner' },
      files: {}, document: JSON.stringify({ version: 1, identities: exampleIdentities(draft), components: [] }) } }
  startup.setReply(async () => ({ ...valid, draft: { ...valid.draft, ...fields } }) as unknown as Snapshot)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  tab('Workflow')
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(true)
  expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull()
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  startup.setReply(async () => valid)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' }).disabled).toBe(false))
})

test('B1 untouched startup can exit when both blank Template and Example snapshot initialization fail', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'create_workflow_draft') throw Error('Blank creation unavailable')
    if (command === 'example_snapshot') throw Error('Snapshot unavailable')
    return original(command, args)
  })
  render(<I18nProvider initialLanguage="en" windowLabel="main"><App /></I18nProvider>)
  await screen.findByText(/Blank creation unavailable/)
  await screen.findByText(/Snapshot unavailable/)
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  expect(message).not.toHaveBeenCalled()
  expect(b1Writes()).toHaveLength(0)
})

function startupExampleSnapshot(active: boolean): Snapshot {
  const loaded = structuredClone(draft)
  const output = allWorkflowSteps(loaded.workflow.steps).find(step => step.type === 'output')!
  if (output.type !== 'output') throw Error('invalid startup fixture')
  output.name = 'Authoritative output'
  loaded.output_views = { charts: [{ ...chartPanelToSavedChart(addChartPanel([], 'Results', ['Authoritative output'])[0]), id: 'chart-a', title: 'Authoritative chart' }] }
  return { version: { session: 1, revision: 1 }, template: JSON.stringify(loaded), saved: true, warnings: [],
    draft: active ? { manifest: { id: 'demo', title: 'Restored Example', category: '', description: '', language: 'en', tags: [], difficulty: 'beginner' },
      files: {}, document: JSON.stringify({ version: 1, identities: exampleIdentities(loaded),
        components: [{ id: 'heading', content: { type: 'heading', props: { level: 1, text: 'Authoritative teaching', alignment: 'left' } } }] }) } : null }
}
test.each([
  [true, 'snapshot-first', 'success'],
  [true, 'snapshot-first', 'failure'],
  [true, 'blank-first', 'success'],
  [true, 'blank-first', 'failure'],
  [false, 'snapshot-first', 'success'],
  [false, 'blank-first', 'failure'],
] as const)('B1 startup authoritative Template wins (Example=%s, %s, blank %s)', async (active, order, blankOutcome) => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  const original = vi.mocked(invoke).getMockImplementation()!
  const blankReply = deferred<string>(), exampleReply = deferred<Snapshot>()
  const blank = { ...structuredClone(draft), name: 'Untitled', workflow: { ...draft.workflow, steps: [] } }
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'create_workflow_draft' ? blankReply.promise
    : command === 'example_snapshot' ? exampleReply.promise : command === 'example_window' || command === 'example_references' ? false : original(command, args))
  render(<I18nProvider initialLanguage="en" windowLabel="main"><App /></I18nProvider>)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('create_workflow_draft'))
  const newButton = () => screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' })
  const settleBlank = () => blankOutcome === 'success' ? blankReply.resolve(JSON.stringify(blank)) : blankReply.reject(Error('Blank creation unavailable'))
  const settleSnapshot = () => exampleReply.resolve(startupExampleSnapshot(active))
  tab('Workflow')
  expect(newButton().disabled).toBe(true)
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  if (order === 'snapshot-first') {
    await act(async () => settleSnapshot())
    await waitFor(() => expect(newButton().disabled).toBe(false))
    expect(screen.queryByText(/Creating template draft/)).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: /Step .*?, out$/ }))
    expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe('Authoritative output')
    // A late blank completion must not even overwrite newer user edits.
    fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'User edit after snapshot' } })
    await act(async () => settleBlank())
    expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe('User edit after snapshot')
    expect(screen.getByText('Template *')).toBeTruthy()
    if (active) expect(screen.getByText('Examples *')).toBeTruthy()
  } else {
    await act(async () => settleBlank())
    expect(newButton().disabled).toBe(true)
    await b1Action('Quit')
    expect(mainClose.destroy).not.toHaveBeenCalled()
    await act(async () => settleSnapshot())
    await waitFor(() => expect(newButton().disabled).toBe(false))
    fireEvent.click(screen.getByRole('button', { name: /Step .*?, out$/ }))
    expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe('Authoritative output')
    expect(screen.queryByText('Template *')).toBeNull()
    expect(screen.queryByText('Examples *')).toBeNull()
  }
  expect(screen.queryByText(/Blank creation unavailable/)).toBeNull()
  expect(screen.queryByText(/Creating template draft/)).toBeNull()
  if (active) expect(screen.getByRole('button', { name: 'Undock' })).toBeTruthy()
  else expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull()
  expect(screen.getByLabelText<HTMLInputElement>('Output name').value).not.toBe('')
  // Before a Last Run, chart controls are hidden. Validate sends the
  // current actual Template, including its selected saved chart.
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Validate' })))
  const validations = vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'validate_workflow_draft')
  const validated = JSON.parse((validations.at(-1)![1] as { templateJson: string }).templateJson)
  expect(validated.output_views.charts[0]).toMatchObject({ id: 'chart-a', title: 'Authoritative chart' })
  expect(invoke).not.toHaveBeenCalledWith('clear_last_run', expect.anything())
  expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'create_workflow_draft')).toHaveLength(1)
  expect(b1Writes()).toHaveLength(0)
})

test('B1 pending blank failure blocks Quit until settled, then clean dual failure permits retryable close', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  const original = vi.mocked(invoke).getMockImplementation()!
  const blank = deferred<string>(), retry = deferred<Snapshot>()
  let snapshotCalls = 0
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'create_workflow_draft') return blank.promise
    if (command === 'example_snapshot') {
      if (++snapshotCalls === 1) throw Error('Snapshot unavailable')
      return retry.promise
    }
    return original(command, args)
  })
  render(<I18nProvider initialLanguage="en" windowLabel="main"><App /></I18nProvider>)
  await screen.findByText(/Snapshot unavailable/)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('create_workflow_draft'))
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  await act(async () => blank.reject(Error('Blank creation unavailable')))
  await screen.findByText(/Blank creation unavailable/)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  await act(async () => retry.reject(Error('Snapshot still unavailable')))
  await screen.findByText(/Snapshot still unavailable/)
  const closing = deferred<void>()
  mainClose.destroy.mockImplementationOnce(() => closing.promise)
  let close: Promise<void>
  await act(async () => { close = requestMainClose() })
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(1)
  await act(async () => { closing.reject(Error('Native close refused')); await close! })
  await screen.findByText(/Native close refused/)
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(2)
  expect(message).not.toHaveBeenCalled()
  expect(b1Writes()).toHaveLength(0)
})

test.each(['empty', 'malformed'] as const)('B1 failed blank plus %s snapshot retains the appropriate close protection', async snapshotResult => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  const original = vi.mocked(invoke).getMockImplementation()!
  const initial = deferred<Snapshot>()
  const empty: Snapshot = { version: { session: 0, revision: 0 }, draft: null, template: null, saved: true, warnings: [] }
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'create_workflow_draft') throw Error('Blank creation unavailable')
    if (command === 'example_snapshot') return initial.promise
    return original(command, args)
  })
  render(<I18nProvider initialLanguage="en" windowLabel="main"><App /></I18nProvider>)
  await screen.findByText(/Blank creation unavailable/)
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  await act(async () => initial.resolve(snapshotResult === 'empty' ? empty : { ...empty, draft: false } as unknown as Snapshot))
  await b1Action('Quit')
  expect(mainClose.destroy).toHaveBeenCalledTimes(snapshotResult === 'empty' ? 1 : 0)
  expect(message).not.toHaveBeenCalled()
})

test('B1 obsolete startup blank settling during a user New cannot unlock or replace that transaction', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  const original = vi.mocked(invoke).getMockImplementation()!
  const fallback = deferred<string>(), next = deferred<string>(), example = deferred<Snapshot>()
  const blank = { ...structuredClone(draft), name: 'Untitled', workflow: { ...draft.workflow, steps: [] } }
  let creates = 0
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'create_workflow_draft') return ++creates === 1 ? fallback.promise : next.promise
    if (command === 'example_snapshot') return example.promise
    if (command === 'example_window' || command === 'example_references') return false
    if (command === 'example_change' && (args as { change: { action: string } }).change.action === 'replace-template')
      return { version: { session: 2, revision: 2 }, draft: null, template: null, saved: true, warnings: [] }
    return original(command, args)
  })
  render(<I18nProvider initialLanguage="en" windowLabel="main"><App /></I18nProvider>)
  await waitFor(() => expect(creates).toBe(1))
  await act(async () => example.resolve(startupExampleSnapshot(true)))
  const newButton = () => screen.getByRole<HTMLButtonElement>('button', { name: 'New Template' })
  await waitFor(() => expect(newButton().disabled).toBe(false))
  await act(async () => fireEvent.click(newButton()))
  await waitFor(() => expect(creates).toBe(2))
  await act(async () => fallback.resolve(JSON.stringify(blank)))
  expect(newButton().disabled).toBe(true)
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(screen.getByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(invoke).not.toHaveBeenCalledWith('example_change', expect.objectContaining({ change: expect.objectContaining({ action: 'replace-template' }) }))
  await act(async () => next.resolve(JSON.stringify(blank)))
  await waitFor(() => expect(newButton().disabled).toBe(false))
  expect(screen.queryByRole('button', { name: 'Undock' })).toBeNull()
  expect(screen.queryByText('Template *')).toBeNull()
  expect(vi.mocked(invoke).mock.calls.filter(([cmd, args]) => cmd === 'example_change' &&
    (args as { change: { action: string } }).change.action === 'replace-template')).toHaveLength(1)
})

test('B1 dual startup failure can retry and recover an authoritative active Example without a new blank', async () => {
  mainClose.destroy.mockReset().mockResolvedValue(undefined)
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  const original = vi.mocked(invoke).getMockImplementation()!
  const recovered = deferred<Snapshot>()
  let snapshotCalls = 0
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'create_workflow_draft') throw Error('Blank creation unavailable')
    if (command === 'example_snapshot') {
      if (++snapshotCalls === 1) throw Error('Snapshot unavailable')
      return recovered.promise
    }
    if (command === 'example_window' || command === 'example_references') return false
    return original(command, args)
  })
  render(<I18nProvider initialLanguage="en" windowLabel="main"><App /></I18nProvider>)
  await screen.findByText(/Blank creation unavailable/)
  await screen.findByText(/Snapshot unavailable/)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry' })))
  await b1Action('Quit')
  expect(mainClose.destroy).not.toHaveBeenCalled()
  await act(async () => recovered.resolve(startupExampleSnapshot(true)))
  expect(await screen.findByRole('button', { name: 'Undock' })).toBeTruthy()
  expect(screen.queryByText(/Blank creation unavailable/)).toBeNull()
  expect(screen.queryByText(/Snapshot unavailable/)).toBeNull()
  tab('Workflow')
  fireEvent.click(screen.getByRole('button', { name: /Step .*?, out$/ }))
  expect(screen.getByLabelText<HTMLInputElement>('Output name').value).toBe('Authoritative output')
  expect(screen.queryByText('Template *')).toBeNull()
  fireEvent.change(screen.getByLabelText('Output name'), { target: { value: 'Recovered edit' } })
  vi.mocked(message).mockResolvedValueOnce('Cancel')
  await b1Action('Quit')
  expect(message).toHaveBeenCalledTimes(1)
  expect(mainClose.destroy).not.toHaveBeenCalled()
  expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'create_workflow_draft')).toHaveLength(1)
  expect(invoke).not.toHaveBeenCalledWith('clear_last_run', expect.anything())
})

// Core owns the capability rule; inject its structured reply only when the
// explicit check is requested, rather than re-implement model checks in JS.
function d04Draft() {
  state.currentDraft.tool_instances = [{ id: 'fg', tool: 'wavegen', simulation_model_id: 'keysight-33510b', setup: {} }]
  state.currentDraft.workflow.steps.unshift(
    { type: 'tool-action', id: 'second', target: 'fg', action: 'set-waveform',
      arguments: { channel: 2, waveform: 'sine', amplitude_vpp: 1, frequency_hz: 1000 }},
    { type: 'tool-action', id: 'observe', target: 'fg', action: 'status', arguments: { channel: 'all' } },
  )
  const original = vi.mocked(invoke).getMockImplementation()!
  const response = { message: 'Wavegen model only supports CH1', step_id: 'second', wavegen_channel: {
    instance_id: 'fg', model_id: 'keysight-33521b', model_name: 'Keysight 33521B', step_id: 'second',
    action: 'set-waveform', field: 'channel', value: 2,
  }}
  let problem: unknown = null
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    switch (command) {
      case 'get_tool_status': return [{ tool_id:'wavegen', executable_status:'available', compatibility:'compatible',
        path:'wavegen.exe', source:'configured', tool_version:'1.0', worker_schema_versions:[3], reason:null }]
      case 'preview_live_run': return [{ id: 'fg', tool: 'wavegen', resource: 'TCPIP0::example::INSTR',
        backend: 'system', identity: { model_id: 'keysight-33510b' }, warnings: ['wavegen_on'] }]
      case 'get_live_resources': return { fg: 'TCPIP0::example::INSTR' }
      case 'get_live_resource_identities': return { fg: { model_id: 'keysight-33510b', model: '33510B', manufacturer: 'Keysight' } }
      case 'simulation_models': return [
        {tool:'wavegen', id:'keysight-33510b', name:'Keysight 33510B'},
        {tool:'wavegen', id:'keysight-33521b', name:'Keysight 33521B'},
      ]
      case 'get_wavegen_capabilities': return { capabilities: { channel_count: (args as {modelId:string}).modelId === 'keysight-33521b' ? 1 : 2 } }
      case 'validate_workflow_draft':
        if ((args as {checkSimulation?:boolean}).checkSimulation && problem) throw problem
        return original(command,args)
      default: return original(command,args)
    }
  })
  return { response, setProblem: (value: unknown) => { problem = value } }
}

async function d04Model(value: string) {
  tab('Setup')
  const model = await screen.findByRole<HTMLSelectElement>('combobox', { name: 'Simulation Model' })
  await waitFor(() => expect(Array.from(model.options).some(option => option.value === value)).toBe(true))
  fireEvent.change(model, { target: { value } })
  tab('Workflow')
}

test('D04 Wavegen Validate and direct Run use the same opt-in check and retain Last Run', async () => {
  const mock = d04Draft()
  await mount()
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  await finish(7)
  await screen.findByText('Message from run 7')
  state.run = deferred<RunMetadataDto>()
  await d04Model('keysight-33521b')
  mock.setProblem(mock.response)
  // No selected step is needed for the summary to show the error.
  fireEvent.click(screen.getByRole('button', { name:'Validate' }))
  await screen.findByText(/Validation failed: Wavegen instance fg uses Keysight 33521B.*Step second.*CH2/)
  expect(screen.queryByText('Valid')).toBeNull()
  const secondCard = screen.getByRole('button', { name:/Step 1:/ })
  expect(secondCard.getAttribute('aria-invalid')).toBe('true')
  fireEvent.click(secondCard)
  expect(within(screen.getByRole('region',{name:'Properties'})).getByText(/Wavegen instance fg uses Keysight 33521B/)).toBeTruthy()
  fireEvent.click(runButton('Simulation'))
  await screen.findByText(/Validation failed: Wavegen instance fg uses Keysight 33521B.*Step second/)
  expect(runCalls()).toHaveLength(1)
  expect(screen.queryByText('Run failed')).toBeNull()
  await waitFor(() => expect(runButton('Simulation').disabled).toBe(false))
  tab('Output')
  expect(snapshot().runId).toBe(7)
  await screen.findByTitle('10.6')
  await d04Model('keysight-33510b')
  mock.setProblem(null)
  expect(screen.queryByText(/Validation failed:/)).toBeNull()
  fireEvent.click(screen.getByRole('button',{name:'Validate'}))
  await screen.findByText('Valid')
  fireEvent.click(runButton('Simulation'))
  await waitFor(() => expect(runCalls()).toHaveLength(2))
  await finish(8)
})

test('D04 Wavegen conflicting draft can save and reopen without a simulation-valid indicator', async () => {
  const mock = d04Draft()
  await mount()
  await d04Model('keysight-33521b')
  mock.setProblem(mock.response)
  const saved = await savedDraft()
  expect(saved.tool_instances[0].simulation_model_id).toBe('keysight-33521b')
  expect(saved.workflow.steps[0]).toEqual(state.currentDraft.workflow.steps[0])
  expect(saved.workflow.steps[1]).toEqual(state.currentDraft.workflow.steps[1])
  expect(screen.queryByText('Valid')).toBeNull()
  const validationCalls = vi.mocked(invoke).mock.calls.filter(([command]) => command === 'validate_workflow_draft')
  expect(validationCalls.at(-1)![1]).not.toHaveProperty('checkSimulation')
  state.currentDraft = saved
  vi.mocked(open).mockResolvedValue('saved.json')
  fireEvent.click(screen.getByRole('button',{name:'Open Template'}))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('load_workflow_template',{path:'saved.json'}))
  await waitFor(() => expect(runButton('Simulation').disabled).toBe(false))
  expect(screen.queryByText('Valid')).toBeNull()
  fireEvent.click(screen.getByRole('button',{name:'Validate'}))
  await screen.findByText(/Validation failed: Wavegen instance fg.*Step second/)
})

test('D04 Wavegen summary uses actual All or Setup location, translates and clears on mode change', async () => {
  const mock = d04Draft()
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('create_workflow_draft'))
  tab('Workflow')
  await waitFor(() => expect(runButton('Simulation').disabled).toBe(false))
  await d04Model('keysight-33521b')
  mock.setProblem({ ...mock.response, step_id:'observe', wavegen_channel:{ ...mock.response.wavegen_channel, action:'status', field:'channel', value:'all' } })
  fireEvent.click(screen.getByRole('button',{name:'Validate'}))
  await screen.findByText(/Validation failed:.*Step observe.*All channels/)
  fireEvent.click(screen.getByRole('button',{name:'Switch language to 繁體中文'}))
  await screen.findByText(/Wavegen 實例 fg.*步驟 observe.*全部通道/)
  fireEvent.click(screen.getByRole('button',{name:'切換語言為 English'}))
  mock.setProblem({ ...mock.response, step_id:null, wavegen_channel:{ ...mock.response.wavegen_channel, action:'set-output' } })
  fireEvent.click(screen.getByRole('button',{name:'Validate'}))
  await screen.findByText(/Validation failed:.*Output Setup requests CH2/)
  expect(screen.queryByRole('img',{name:'Validation warning'})).toBeNull()
  fireEvent.click(screen.getByRole('button',{name:'Live'}))
  expect(screen.queryByText(/Validation failed:/)).toBeNull()
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button',{name:'Validate'}).disabled).toBe(false))
  fireEvent.click(screen.getByRole('button',{name:'Validate'}))
  await screen.findByText('Valid')
  const calls = vi.mocked(invoke).mock.calls.filter(([command]) => command === 'validate_workflow_draft')
  expect(calls.at(-1)![1]).not.toHaveProperty('checkSimulation')
  fireEvent.click(screen.getByRole('button',{name:'Simulation'}))
  expect(screen.queryByText('Valid')).toBeNull()
})

test('D04 Wavegen Live Run uses saved target and omits the Simulation check', async () => {
  const mock = d04Draft()
  await mount()
  await d04Model('keysight-33521b')
  mock.setProblem(mock.response)
  await selectLive()
  fireEvent.click(runButton('Live'))
  await waitFor(() => expect(runCalls()).toHaveLength(1))
  expect(runCalls()[0][0]).toBe('run_workflow_live')
  const calls = vi.mocked(invoke).mock.calls.filter(([command]) => command === 'validate_workflow_draft')
  expect(calls.at(-1)![1]).not.toHaveProperty('checkSimulation')
  expect(vi.mocked(confirm).mock.calls.at(-1)?.[0]).toContain('Wavegen signal or Sync')
  expect(runCalls()[0][1]).toMatchObject({ confirmedTargets: [{ id: 'fg', resource: 'TCPIP0::example::INSTR' }] })
  await finish(9)
})

test.each(['reject','resolve'])('D04 Wavegen delayed validation %s cannot restore feedback after same-turn mode switch', async outcome => {
  const mock = d04Draft()
  await mount()
  const validation = deferred<string>()
  const original = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation((command,args) =>
    command === 'validate_workflow_draft' && (args as {checkSimulation?:boolean}).checkSimulation
      ? validation.promise : original(command,args))
  // Native controls are locked as soon as the validating state commits.
  // Dispatch two same-turn activations to exercise the generation fence
  // before the disabled render can take effect.
  const validate = screen.getByRole('button',{name:'Validate'})
  const live = screen.getByRole('button',{name:'Live'})
  act(() => {
    validate.dispatchEvent(new MouseEvent('click',{bubbles:true}))
    live.dispatchEvent(new MouseEvent('click',{bubbles:true}))
  })
  expect(live.getAttribute('aria-pressed')).toBe('true')
  if (outcome === 'reject') await act(async () => validation.reject(mock.response))
  else await act(async () => validation.resolve(JSON.stringify(state.currentDraft)))
  expect(screen.queryByText(/Validation failed:/)).toBeNull()
  expect(screen.queryByText('Valid')).toBeNull()
  fireEvent.click(screen.getByRole('button',{name:'Validate'}))
  await screen.findByText('Valid')
  const validations = vi.mocked(invoke).mock.calls.filter(([command]) => command === 'validate_workflow_draft')
  expect(validations.at(-1)![1]).not.toHaveProperty('checkSimulation')
})
