import { useState } from 'react'
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { expect, test, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import OutputCharts, { LiveMonitors } from '../src/OutputCharts'
import { addBackgroundChartPanel, addChartPanel, chartPanelToSavedChart, savedChartsToPanels } from '../src/chartPanels'
import type { ChartPanel } from '../src/chartPanels'
import type { BackgroundConfig, OutputStep, RunPageMetadata } from '../src/workflow'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async (command: string) => {
  if (command === 'get_background_output') return { datasets: [], workers: [], rows: [], monitor: [] }
  throw new Error('Unexpected IPC: ' + command)
}) }))
vi.mock('../src/ChartPlot', () => ({ default: () => <div role="img" aria-label="Chart plot" /> }))

const backgrounds: BackgroundConfig[] = [
  { id: 'background-1', tool_instance_id: 'meter-1', live_monitor: false, limit_count: 100 },
]
const pages = ['Main', 'Aux'].map(name => ({
  name, outputs: [{ type: 'output', id: name, name: 'Voltage', page: name,
    value: { source: 'literal', value: 1 } } as OutputStep],
}))
const metadata: RunPageMetadata[] = pages.map(page => ({
  name: page.name, output_names: ['Voltage'], numeric_outputs: ['Voltage'], timestamp_outputs: [],
  row_count: 0, revision: 0, iteration_rows: false, summaries: [],
}))
const interleaved = () => {
  let panels: ChartPanel[] = []
  panels = addBackgroundChartPanel(panels, 'background-1')
  panels = addChartPanel(panels, 'Main', ['Voltage'])
  panels = addBackgroundChartPanel(panels, 'background-1')
  panels = addChartPanel(panels, 'Aux', ['Voltage'])
  return panels
}

test('Chart cards and their controls follow displayed numbers across Foreground and Background sources', () => {
  function View() {
    const [panels, setPanels] = useState(interleaved)
    return <OutputCharts runId={7} pages={pages} metadata={metadata}
      backgrounds={backgrounds} currentDraftBackgrounds={backgrounds} toolKinds={{ 'meter-1': 'meters' }}
      panels={panels} onPanelsChange={setPanels} chartData={new Map()} running={false}
      onSavingChange={() => {}} saveChartsWithTemplate={false} onSaveChartsWithTemplateChange={() => {}}
      selections={new Map()} />
  }
  render(<View />)
  const charts = within(screen.getByRole('region', { name: 'Charts' }))
  const cards = () => charts.getAllByRole('region', { name: /^Chart [0-9]+$/ })
  const sources = () => cards().map(card => within(card).getByText(/^(Foreground|Background)$/).textContent)
  expect(cards().map(card => card.getAttribute('aria-label'))).toEqual(['Chart 1', 'Chart 2', 'Chart 3', 'Chart 4'])
  expect(sources()).toEqual(['Background', 'Foreground', 'Background', 'Foreground'])
  expect(charts.getAllByRole('button', { name: 'Settings' }).length).toBe(4)

  fireEvent.click(charts.getByRole('button', { name: 'Remove Chart 2' }))
  expect(cards().map(card => card.getAttribute('aria-label'))).toEqual(['Chart 1', 'Chart 2', 'Chart 3'])
  expect(sources()).toEqual(['Background', 'Background', 'Foreground'])
  fireEvent.change(charts.getByRole('combobox', { name: 'Ground' }), { target: { value: 'foreground' } })
  fireEvent.click(charts.getByRole('button', { name: '+ Add Chart' }))
  expect(cards().map(card => card.getAttribute('aria-label'))).toEqual(['Chart 1', 'Chart 2', 'Chart 3', 'Chart 4'])
  expect(sources()).toEqual(['Background', 'Background', 'Foreground', 'Foreground'])
})

test('saved mixed-source Charts retain their order when restored', () => {
  const restored = savedChartsToPanels(interleaved().map(chartPanelToSavedChart))
  render(<OutputCharts runId={7} pages={pages} metadata={metadata}
    backgrounds={backgrounds} currentDraftBackgrounds={backgrounds} toolKinds={{ 'meter-1': 'meters' }}
    panels={restored} onPanelsChange={() => {}} chartData={new Map()} running={false}
    onSavingChange={() => {}} saveChartsWithTemplate={true} onSaveChartsWithTemplateChange={() => {}}
    selections={new Map()} />)
  const charts = within(screen.getByRole('region', { name: 'Charts' }))
  const cards = charts.getAllByRole('region', { name: /^Chart [0-9]+$/ })
  expect(cards.map(card => within(card).getByText(/^(Foreground|Background)$/).textContent))
    .toEqual(['Background', 'Foreground', 'Background', 'Foreground'])
  expect(cards.map(card => card.getAttribute('aria-label')))
    .toEqual(['Chart 1', 'Chart 2', 'Chart 3', 'Chart 4'])
})

test('a saved Background Chart selects a Capture Dataset when the current source becomes compatible again', async () => {
  HTMLDialogElement.prototype.showModal = function () { this.setAttribute('open', '') }
  HTMLDialogElement.prototype.close = function () { this.removeAttribute('open') }
  const ipc = vi.mocked(invoke)
  ipc.mockClear().mockResolvedValueOnce({
    datasets: [{ id: 'capture-1', background_id: 'background-1', tool_kind: 'meters', row_count: 1 }],
    workers: [], rows: [], monitor: [],
  }).mockResolvedValueOnce({
    total_count: 1, visible_count: 1, returned_count: 1, sampled: false, raw_limit: 100, raw_limit_exceeded: false,
    domain: { min: 0, max: 1 }, points: [{ x: 0, value: 1, sample_index: 1, timestamp_utc: '2026-01-01T00:00:00Z', elapsed_s: 0, unit: 'V' }],
  })
  const panels = addBackgroundChartPanel([], 'background-1')
  const view = (currentDraftBackgrounds: BackgroundConfig[]) => <OutputCharts runId={7} pages={[]} metadata={[]}
    backgrounds={backgrounds} currentDraftBackgrounds={currentDraftBackgrounds} toolKinds={{ 'meter-1': 'meters' }}
    panels={panels} onPanelsChange={() => {}} chartData={new Map()} running={false}
    onSavingChange={() => {}} saveChartsWithTemplate onSaveChartsWithTemplateChange={() => {}}
    exampleActive draftPages={[]} selections={new Map()} />
  const { rerender } = render(view([{ ...backgrounds[0], tool_instance_id: 'meter-2' }]))
  await waitFor(() => expect(ipc).toHaveBeenCalledWith('get_background_output', expect.anything()))
  fireEvent.click(screen.getByRole('button', { name: 'Source settings' }))
  const capture = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Capture Dataset' })
  expect(capture.value).toBe('')
  expect(ipc).not.toHaveBeenCalledWith('get_background_chart_series', expect.anything())

  rerender(view(backgrounds))
  await screen.findByRole('option', { name: /capture-1/ })
  expect(capture.value).toBe('capture-1')
  await waitFor(() => expect(ipc).toHaveBeenCalledWith('get_background_chart_series', expect.objectContaining({
    runId: 7, backgroundId: 'background-1', datasetId: 'capture-1',
  })))
  expect(await screen.findByRole('img', { name: 'Chart plot' })).toBeTruthy()
})

test('Serial Live Monitor follows new RX until manually scrolled up, then resumes at the bottom', async () => {
  let rxHex = '41'
  vi.mocked(invoke).mockImplementation(async command => {
    if (command !== 'get_background_output') throw new Error('Unexpected IPC: ' + command)
    return { datasets: [], workers: [], rows: [],
      monitor: [{ timestamp_utc: '2026-11-08T00:00:00Z', rx_hex: rxHex, rx_bytes: rxHex.length / 2 }] }
  })
  const serialBackground: BackgroundConfig = {
    id: 'bg-serial', tool_instance_id: 'serial-1', live_monitor: true, limit_count: null,
  }
  const view = (running: boolean) => <LiveMonitors runId={42} backgrounds={[serialBackground]}
    toolKinds={{ 'serial-1': 'serial' }} running={running} />
  const { rerender } = render(view(false))
  const rx = await screen.findByLabelText('Serial RX bg-serial') as HTMLPreElement
  await waitFor(() => expect(rx.textContent).toBe('41'))
  Object.defineProperty(rx, 'scrollHeight', { configurable: true, value: 1200 })
  Object.defineProperty(rx, 'clientHeight', { configurable: true, value: 350 })

  rxHex = '4242'
  rerender(view(true))
  await waitFor(() => expect(rx.textContent).toBe('42 42'))
  expect(rx.scrollTop).toBe(1200)

  rx.scrollTop = 200
  fireEvent.scroll(rx)
  rxHex = '4343'
  rerender(view(false))
  rerender(view(true))
  await waitFor(() => expect(rx.textContent).toBe('43 43'))
  expect(rx.scrollTop).toBe(200)

  rx.scrollTop = 850
  fireEvent.scroll(rx)
  rxHex = '4444'
  rerender(view(false))
  rerender(view(true))
  await waitFor(() => expect(rx.textContent).toBe('44 44'))
  expect(rx.scrollTop).toBe(1200)

  rx.scrollTop = 200
  fireEvent.scroll(rx)
  fireEvent.change(screen.getByRole('combobox', { name: 'Serial Live Monitor Display bg-serial' }),
    { target: { value: 'text' } })
  expect(rx.textContent).toBe('DD')
  expect(rx.scrollTop).toBe(1200)
})

test('Last Run edits a saved Example Chart using current definitions, without changing session-only controls', () => {
  HTMLDialogElement.prototype.showModal = function () { this.setAttribute('open', '') }
  HTMLDialogElement.prototype.close = function () { this.removeAttribute('open') }
  const currentOutputs: OutputStep[] = [
    { type: 'output', id: 'voltage', name: 'Voltage', page: 'Main', value: { source: 'literal', value: 1 } },
    { type: 'output', id: 'current', name: 'Current', page: 'Main', value: { source: 'literal', value: 2 } },
  ]
  function View() {
    const [include, setInclude] = useState(true)
    const [panels, setPanels] = useState<ChartPanel[]>(() => [{ ...addChartPanel([], 'Main', ['Voltage'])[0], persistentId: 'chart-a' }])
    return <>
      <OutputCharts runId={7} pages={[pages[0]]} metadata={[metadata[0]]}
        backgrounds={[]} currentDraftBackgrounds={[]} toolKinds={{}}
        panels={panels} onPanelsChange={setPanels} chartData={new Map()} running={false}
        onSavingChange={() => {}} saveChartsWithTemplate={include} onSaveChartsWithTemplateChange={setInclude}
        exampleActive draftPages={[{ name: 'Main', outputs: currentOutputs }]}
        selections={new Map()} />
      <output aria-label="Saved Chart">{JSON.stringify(panels.map(chartPanelToSavedChart))}</output>
    </>
  }
  render(<View />)
  const chart = () => within(screen.getByRole('region', { name: 'Chart 1' }))
  const settings = () => within(screen.getByRole('dialog', { name: 'Chart Settings' }))
  const voltage = () => chart().getByRole<HTMLInputElement>('checkbox', { name: 'Voltage' })
  const saved = () => JSON.parse(screen.getByLabelText('Saved Chart').textContent!)[0]
  expect(voltage().disabled).toBe(true)
  fireEvent.click(chart().getByRole('button', { name: 'Settings' }))
  expect(settings().getByRole<HTMLOptionElement>('option', { name: 'Combo' }).disabled).toBe(true)
  fireEvent.click(settings().getByRole('button', { name: 'Cancel' }))
  fireEvent.click(chart().getByRole('checkbox', { name: 'Current' }))
  expect(saved()).toMatchObject({ id: 'chart-a', outputs: ['Voltage', 'Current'] })
  expect(chart().getByText('The Last Run does not contain all selected Chart data.')).toBeTruthy()
  fireEvent.click(chart().getByRole('button', { name: 'Settings' }))
  fireEvent.change(settings().getByRole('combobox', { name: 'Chart type' }), { target: { value: 'combo' } })
  fireEvent.click(settings().getByRole('button', { name: 'Apply' }))
  expect(saved()).toMatchObject({ id: 'chart-a', type: 'combo', outputs: ['Voltage', 'Current'] })
  expect(voltage().disabled).toBe(true)
  expect(chart().getByRole<HTMLInputElement>('checkbox', { name: 'Current' }).disabled).toBe(true)
  // Session-only editing retains the original permissive behavior.
  fireEvent.click(screen.getByLabelText('Save charts with template'))
  expect(voltage().disabled).toBe(false)
  fireEvent.click(voltage())
  expect(saved()).toMatchObject({ id: 'chart-a', outputs: ['Current'] })
})

const definitionOutput = (id: string, name: string, page: string): OutputStep => ({
  type: 'output', id, name, page, value: { source: 'literal', value: 1 },
})

test('Saved Example Histogram uses the first valid selected Output in Chart Settings', () => {
  HTMLDialogElement.prototype.showModal = function () { this.setAttribute('open', '') }
  HTMLDialogElement.prototype.close = function () { this.removeAttribute('open') }
  const voltage = definitionOutput('voltage', 'Voltage', 'Main')
  const current = definitionOutput('current', 'Current', 'Main')
  const renamed = { ...voltage, name: 'NewVoltage' }
  const customTitle = 'Custom X'
  function View({ outputs }: { outputs: OutputStep[] }) {
    const [panels, setPanels] = useState<ChartPanel[]>(() => {
      const panel = addChartPanel([], 'Main', ['Voltage', 'Current'])[0]
      return [{ ...panel, title: 'Teaching Chart', persistentId: 'chart-a',
        outputs: ['Voltage', 'Current'], xAxis: { ...panel.xAxis, title: customTitle } }]
    })
    return <>
      <OutputCharts runId={7} pages={[pages[0]]} metadata={[metadata[0]]}
        backgrounds={[]} currentDraftBackgrounds={[]} toolKinds={{}}
        panels={panels} onPanelsChange={setPanels} chartData={new Map()} running={false}
        onSavingChange={() => {}} saveChartsWithTemplate onSaveChartsWithTemplateChange={() => {}}
        exampleActive draftPages={[{ name: 'Main', outputs }]} selections={new Map()} />
      <output aria-label="Saved Chart">{JSON.stringify(panels.map(chartPanelToSavedChart))}</output>
    </>
  }
  const { rerender } = render(<View outputs={[voltage, current]} />)
  const chart = () => within(screen.getByRole('region', { name: 'Chart 1' }))
  const settings = () => within(screen.getByRole('dialog', { name: 'Chart Settings' }))
  const open = () => fireEvent.click(chart().getByRole('button', { name: 'Settings' }))
  const choose = (value: string) => fireEvent.change(settings().getByRole('combobox', { name: 'Chart type' }), { target: { value } })
  const apply = () => fireEvent.click(settings().getByRole('button', { name: 'Apply' }))
  const saved = () => JSON.parse(screen.getByLabelText('Saved Chart').textContent!)[0]
  const original = saved()
  open()
  choose('histogram')
  fireEvent.click(settings().getByRole('tab', { name: 'Series' }))
  expect(settings().getByText('Voltage')).toBeTruthy()
  expect(settings().queryByText('Current')).toBeNull()
  fireEvent.click(settings().getByRole('button', { name: 'Cancel' }))
  expect(saved()).toEqual(original)

  rerender(<View outputs={[renamed, current]} />)
  open()
  choose('histogram')
  fireEvent.click(settings().getByRole('tab', { name: 'Series' }))
  expect(settings().getByText('Current')).toBeTruthy()
  expect(settings().queryByText('Voltage')).toBeNull()
  apply()
  expect(saved()).toMatchObject({ id: 'chart-a', type: 'histogram', outputs: ['Current'],
    x_axis: { title: customTitle } })
  expect(savedChartsToPanels([saved()])[0]).toMatchObject({ persistentId: 'chart-a', outputs: ['Current'], type: 'histogram' })

  // No selected Output remains. Do not substitute an unselected one.
  rerender(<View outputs={[renamed]} />)
  open()
  expect(settings().getByRole<HTMLButtonElement>('button', { name: 'Apply' }).disabled).toBe(true)
  choose('line')
  apply()
  expect(saved()).toMatchObject({ id: 'chart-a', type: 'line', outputs: ['Current'] })
  open()
  expect(settings().getByRole<HTMLOptionElement>('option', { name: 'Histogram' }).disabled).toBe(true)
  fireEvent.click(settings().getByRole('button', { name: 'Cancel' }))
  fireEvent.click(chart().getByRole('checkbox', { name: 'NewVoltage' }))
  fireEvent.click(within(chart().getByText('Current (Reference unavailable)').closest('div')!).getByRole('button', { name: 'Remove' }))
  open()
  choose('histogram')
  apply()
  expect(saved()).toMatchObject({ id: 'chart-a', type: 'histogram', outputs: ['NewVoltage'],
    x_axis: { title: customTitle } })
})

test('Output can reassign a saved Combo to a new Page without using historical data', () => {
  const single = definitionOutput('single', 'Single value', 'Single')
  const a = definitionOutput('pair-a', 'First', 'Pair')
  const b = definitionOutput('pair-b', 'Second', 'Pair')
  const remaining = definitionOutput('remaining', 'Current', 'Main')
  function View({ outputs }: { outputs: OutputStep[] }) {
    const [panels, setPanels] = useState<ChartPanel[]>(() => [{ ...addChartPanel([], 'Main', ['Voltage'])[0],
      title: 'Combo repair', type: 'combo', outputs: ['Voltage', 'Current'], persistentId: 'combo-a' }])
    return <>
      <OutputCharts runId={7} pages={[pages[0]]} metadata={[metadata[0]]}
        backgrounds={[]} currentDraftBackgrounds={[]} toolKinds={{}}
        panels={panels} onPanelsChange={setPanels} chartData={new Map()} running={false}
        onSavingChange={() => {}} saveChartsWithTemplate onSaveChartsWithTemplateChange={() => {}}
        exampleActive draftPages={[...new Set(outputs.map(output => output.page))].map(name => ({
          name, outputs: outputs.filter(output => output.page === name),
        }))} selections={new Map()} />
      <output aria-label="Saved Chart">{JSON.stringify(panels.map(chartPanelToSavedChart))}</output>
    </>
  }
  const { rerender } = render(<View outputs={[remaining, single, a, b]} />)
  const chart = () => within(screen.getByRole('region', { name: 'Chart 1' }))
  const source = () => chart().getByLabelText<HTMLSelectElement>('Reassign source')
  const saved = () => JSON.parse(screen.getByLabelText('Saved Chart').textContent!)[0]
  const before = saved()
  // Only one Output remains on the original page, and Single cannot
  // supply two Outputs either. Pair is the only legal replacement.
  expect(Array.from(source().options).map(option => option.value)).toEqual(['', 'Pair'])
  rerender(<View outputs={[single]} />)
  expect(chart().queryByLabelText('Reassign source')).toBeNull()
  expect(chart().getByRole('button', { name: 'Remove Chart 1' })).toBeTruthy()
  expect(saved()).toEqual(before)
  rerender(<View outputs={[single, a, b]} />)
  expect(Array.from(source().options).map(option => option.value)).toEqual(['', 'Pair'])
  fireEvent.change(source(), { target: { value: 'Pair' } })
  expect(saved()).toMatchObject({ id: 'combo-a', type: 'combo', page: 'Pair', outputs: ['First', 'Second'] })
  expect(chart().queryByLabelText('Reassign source')).toBeNull()
  expect(chart().getByText('The Last Run does not contain all selected Chart data.')).toBeTruthy()
  expect(chart().queryByRole('img')).toBeNull()
  expect(chart().getByRole<HTMLInputElement>('checkbox', { name: 'First' }).checked).toBe(true)
  expect(chart().getByRole<HTMLInputElement>('checkbox', { name: 'Second' }).checked).toBe(true)
  expect(savedChartsToPanels([saved()])[0]).toMatchObject({ persistentId: 'combo-a', page: 'Pair', type: 'combo', outputs: ['First', 'Second'] })
})
