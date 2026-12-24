import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, expect, test, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import ChartSettings from '../src/ChartSettings'
import ResultChart from '../src/ResultChart'
import { addChartPanel } from '../src/chartPanels'
import { createPageChartData } from '../src/chartData'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('../src/ChartPlot', () => ({ default: () => <div>Plot</div> }))

beforeEach(() => {
  vi.clearAllMocks()
  HTMLDialogElement.prototype.showModal = function () { this.setAttribute('open', '') }
  HTMLDialogElement.prototype.close = function () { this.removeAttribute('open') }
})

test('Chart Settings blocks a running non-Line type change in the UI and Apply', () => {
  const panel = { ...addChartPanel([], 'A', ['V'])[0], type: 'scatter' as const, scatterXOutput: 'V' }
  const onApply = vi.fn()
  render(<ChartSettings panel={panel} numericNames={['V']} outputs={[]} running hasRows={false}
    onApply={onApply} onClose={vi.fn()} />)
  const chartType = screen.getByRole('combobox', { name: 'Chart type' })
  expect((chartType.querySelector('option[value="histogram"]') as HTMLOptionElement).disabled).toBe(true)
  fireEvent.change(chartType, { target: { value: 'histogram' } })
  fireEvent.click(screen.getByRole('button', { name: 'Apply' }))
  expect(onApply).not.toHaveBeenCalled()
  expect(screen.getByRole('alert')).toBeTruthy()
  expect(panel.type).toBe('scatter')
})

test('Chart Settings treats uncommitted Elapsed X bounds as raw seconds', () => {
  const panel = { ...addChartPanel([], 'A', ['V'])[0], type: 'scatter' as const, scatterXOutput: 'V' }
  const onApply = vi.fn()
  render(<ChartSettings panel={panel} numericNames={['V', 'Elapsed']}
    scatterXNames={['V', 'Elapsed']} outputs={[
      { type: 'output', id: 'elapsed', name: 'Elapsed', page: 'A',
        value: { source: 'elapsed-time' }, time_format: { kind: 'elapsed-time', format: 'days-decimal' } },
    ]} running={false} hasRows onApply={onApply} onClose={vi.fn()} />)
  fireEvent.click(screen.getByRole('tab', { name: 'Series' }))
  fireEvent.change(screen.getByRole('combobox', { name: 'X source' }), { target: { value: 'Elapsed' } })
  fireEvent.click(screen.getByRole('tab', { name: 'Axes' }))
  expect(screen.getByText(/X-axis Minimum, Maximum, and Major unit use raw seconds/)).toBeTruthy()
  const axis = within(screen.getByRole('group', { name: 'X Axis' }))
  fireEvent.change(axis.getByRole('textbox', { name: 'Minimum' }), { target: { value: '2.857' } })
  fireEvent.click(screen.getByRole('button', { name: 'Apply' }))
  expect(onApply).toHaveBeenCalledWith(expect.objectContaining({
    xAxis: expect.objectContaining({ min: 2.857 }),
  }))
})

const name = ['V']
const slots = new Map<number, HTMLElement>()
const onPanelsChange = vi.fn()
const onSavingChange = vi.fn()
const panel = addChartPanel([], 'A', name)[0]
function chartView(runId: number, rowCount: number, revision: number,
  cache: Map<string, ReturnType<typeof createPageChartData>>, running = true) {
  return <ResultChart runId={runId} revision={revision} rowCount={rowCount} page="A"
    numericNames={name} timestampNames={[]} outputs={[]} panels={[panel]}
    onPanelsChange={onPanelsChange} onSavingChange={onSavingChange}
    chartData={cache} portalSlots={slots} running={running} />
}

test('live Line loads only newly committed rows through the actual ResultChart', async () => {
  const cache = new Map<string, ReturnType<typeof createPageChartData>>()
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    expect(command).toBe('get_last_run_chart_series')
    const request = args as { runId: number; page: string; outputs: string[]; startRow: number }
    return { run_id: request.runId, page: request.page, start_row: request.startRow,
      series: { V: request.startRow === 0 ? [11, 12] : [13] } }
  })
  const { rerender } = render(chartView(1, 2, 1, cache))
  await waitFor(() => expect(cache.get('A')?.length('V')).toBe(2))
  rerender(chartView(1, 3, 2, cache))
  await waitFor(() => expect(cache.get('A')?.length('V')).toBe(3))
  expect(vi.mocked(invoke).mock.calls.map(([, args]) => (args as { startRow: number }).startRow)).toEqual([0, 2])
  expect([...cache.get('A')!.getSeries('V')]).toEqual([11, 12, 13])
})

test('stale Chart replies cannot populate the next run cache', async () => {
  let finishOld!: (value: unknown) => void
  const oldCache = new Map<string, ReturnType<typeof createPageChartData>>()
  const nextCache = new Map<string, ReturnType<typeof createPageChartData>>()
  vi.mocked(invoke).mockImplementation((command, args) => {
    expect(command).toBe('get_last_run_chart_series')
    const request = args as { runId: number; page: string; startRow: number }
    if (request.runId === 1) return new Promise(resolve => { finishOld = resolve })
    return Promise.resolve({ run_id: 2, page: 'A', start_row: 0, series: { V: [22] } })
  })
  const { rerender } = render(chartView(1, 1, 1, oldCache))
  await waitFor(() => expect(finishOld).toBeTypeOf('function'))
  rerender(chartView(2, 1, 1, nextCache))
  await waitFor(() => expect(nextCache.get('A')?.length('V')).toBe(1))
  await act(async () => finishOld({ run_id: 1, page: 'A', start_row: 0, series: { V: [11] } }))
  expect(oldCache.get('A')?.length('V') ?? 0).toBe(0)
  expect([...nextCache.get('A')!.getSeries('V')]).toEqual([22])
})

test('ordinary chart shows partial-read failure in its actual panel and retries from retained data', async () => {
  const cache=new Map<string,ReturnType<typeof createPageChartData>>()
  const slot=document.createElement('div');document.body.appendChild(slot);slots.set(panel.id,slot)
  let fail=true
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    const {runId,startRow}=args as {runId:number;startRow:number}
    expect(command).toBe('get_last_run_chart_series')
    if(startRow===2 && fail) throw Error('chart read failed')
    return {run_id:runId,page:'A',start_row:startRow,series:{V:startRow===0?[11,12]:[13]}}
  })
  try {
    const view=render(chartView(1,2,1,cache))
    await waitFor(()=>expect(cache.get('A')?.length('V')).toBe(2))
    view.rerender(chartView(1,3,2,cache,false))
    await screen.findByText(/chart read failed/)
    expect([...cache.get('A')!.getSeries('V')]).toEqual([11,12])
    fail=false
    fireEvent.click(screen.getByRole('button',{name:'Retry'}))
    await waitFor(()=>expect([...cache.get('A')!.getSeries('V')]).toEqual([11,12,13]))
    expect(screen.queryByText(/chart read failed/)).toBeNull()
    view.unmount()
  } finally {slots.delete(panel.id);slot.remove()}
})

test.each(['histogram', 'boxplot'] as const)('independent %s and line read errors stay isolated in either direction', async (type) => {
  for (const seriesFails of [true, false]) {
    const a = document.createElement('div'), b = document.createElement('div')
    document.body.append(a, b)
    const statistic = {...panel, id: panel.id + 1, type, title: 'Stats'}
    const portals = new Map([[panel.id, a], [statistic.id, b]])
    vi.mocked(invoke).mockImplementation(async command => {
      if (command === 'get_last_run_histogram' || command === 'get_last_run_box_plot') {
        if (!seriesFails) throw Error('Statistic failure only')
        return type === 'histogram'
          ? {run_id: 1, page: 'A', output: 'V', sample_count: 2, mean: 2, std_dev: 1, bins: [{start: 1, end: 3, count: 2}]}
          : {run_id: 1, page: 'A', items: [{output: 'V', count: 2, lower_whisker: 1, q1: 1.25, median: 1.5, q3: 1.75, upper_whisker: 2, outliers: []}]}
      }
      if (command === 'get_last_run_chart_series') {
        if (seriesFails) throw Error('Ordinary series failure only')
        return {run_id: 1, page: 'A', start_row: 0, series: {V: [11, 12]}}
      }
      throw Error(String(command))
    })
    try {
      const view = render(<ResultChart runId={1} revision={2} rowCount={2} page="A" numericNames={name} timestampNames={[]} outputs={[]} panels={[panel, statistic]}
        onPanelsChange={onPanelsChange} onSavingChange={onSavingChange} chartData={new Map()} portalSlots={portals} running={false} />)
      const fault = seriesFails ? 'Ordinary series failure only' : 'Statistic failure only'
      await waitFor(() => expect((seriesFails ? a : b).textContent).toContain(fault))
      const successful = seriesFails ? b : a
      await within(successful).findByText('Plot')
      expect(successful.textContent).not.toContain(fault)
      expect(within(successful).queryByRole('button', { name: 'Retry' })).toBeNull()
      view.unmount()
    } finally { a.remove(); b.remove() }
  }
})

function rawChartFixture() {
  const names = ['A', 'B']
  const first = addChartPanel([], 'P', ['A'])[0]
  const second = { ...first, id: first.id + 1, title: 'B', outputs: ['B'] }
  const combo = { ...first, id: first.id + 2, title: 'A + B', type: 'combo' as const, outputs: names }
  const scatter = { ...first, id: first.id + 3, title: 'B against A', type: 'scatter' as const,
    scatterXOutput: 'A', outputs: ['B'] }
  const portals = new Map<number, HTMLElement>()
  for (const panel of [first, second, combo, scatter]) {
    const slot = document.createElement('div')
    document.body.append(slot)
    portals.set(panel.id, slot)
  }
  const cache = new Map<string, ReturnType<typeof createPageChartData>>()
  const props = { runId: 1, revision: 2, rowCount: 2, page: 'P', numericNames: names,
    timestampNames: [], outputs: [], onPanelsChange, onSavingChange, chartData: cache,
    portalSlots: portals, running: false }
  return { first, second, combo, scatter, cache, props,
    slot: (id: number) => within(portals.get(id)!),
    cleanup: () => { for (const slot of portals.values()) slot.remove() } }
}

type RawRequest = { runId: number; page: string; outputs: string[]; startRow: number; limit: number }
function rawReply(request: RawRequest, rows = request.limit) {
  return { run_id: request.runId, page: request.page, start_row: request.startRow, row_count: rows,
    series: Object.fromEntries(request.outputs.map(name =>
      [name, Array.from({ length: rows }, (_, index) => request.startRow + index + 1)])) }
}

test.each([false, true])('loaded independent raw chart stays clean while another dependency fails (reverse=%s)', async reverse => {
  const { first, second, combo, scatter, cache, props, slot, cleanup } = rawChartFixture()
  const loaded = reverse ? second : first, missing = reverse ? first : second
  const seen: RawRequest[] = []
  let rejectRead!: (reason: Error) => void
  let attempt = 0
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    expect(command).toBe('get_last_run_chart_series')
    const request = args as RawRequest
    seen.push(request)
    if (request.outputs.includes(missing.outputs[0])) {
      if (++attempt === 1) return new Promise((_, reject) => { rejectRead = reject })
      if (attempt === 2) throw Error('retry failed again')
    }
    return rawReply(request)
  })
  const view = render(<ResultChart {...props} panels={[loaded]} />)
  try {
    await waitFor(() => expect(cache.get('P')?.length(loaded.outputs[0])).toBe(2))
    view.rerender(<ResultChart {...props} panels={[loaded, missing, combo, scatter]} />)
    await waitFor(() => expect(rejectRead).toBeTypeOf('function'))
    for (const id of [missing.id, combo.id, scatter.id]) expect(slot(id).getByText('Loading results…')).toBeTruthy()
    expect(slot(loaded.id).queryByText('Loading results…')).toBeNull()
    await act(async () => rejectRead(Error('independent read fault')))
    for (const id of [missing.id, combo.id, scatter.id]) await slot(id).findByText(/independent read fault/)
    expect(slot(loaded.id).queryByRole('alert')).toBeNull()
    expect(slot(loaded.id).queryByRole('button', { name: 'Retry' })).toBeNull()
    expect(slot(loaded.id).getByText('Plot')).toBeTruthy()
    fireEvent.click(slot(combo.id).getByRole('button', { name: 'Retry' }))
    await slot(missing.id).findByText(/retry failed again/)
    fireEvent.click(slot(scatter.id).getByRole('button', { name: 'Retry' }))
    await waitFor(() => expect(cache.get('P')?.length(missing.outputs[0])).toBe(2))
    for (const id of [loaded.id, missing.id, combo.id, scatter.id]) {
      expect(slot(id).queryByRole('alert')).toBeNull()
      expect(slot(id).queryByRole('button', { name: 'Retry' })).toBeNull()
      expect(slot(id).getByText('Plot')).toBeTruthy()
    }
    expect(seen.map(request => request.outputs)).toEqual([loaded.outputs, missing.outputs, missing.outputs, missing.outputs])
    expect([...cache.get('P')!.getSeries(loaded.outputs[0])]).toEqual([1, 2])
  } finally { view.unmount(); cleanup() }
})

test('separate raw request groups preserve partial data, independent failures and independently scoped Retry', async () => {
  const { first, second, combo, cache, props, slot, cleanup } = rawChartFixture()
  const seen: RawRequest[] = []
  let failA = true, failB = true
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    expect(command).toBe('get_last_run_chart_series')
    const request = args as RawRequest
    seen.push(request)
    if (failA && request.outputs.includes('A') && request.startRow > 0) throw Error('A tail fault')
    if (failB && request.outputs.includes('B')) throw Error('B initial fault')
    return rawReply(request)
  })
  const view = render(<ResultChart {...props} rowCount={1} revision={1} panels={[first]} />)
  try {
    await waitFor(() => expect(cache.get('P')?.length('A')).toBe(1))
    view.rerender(<ResultChart {...props} panels={[first, second, combo]} />)
    await slot(first.id).findByText(/A tail fault/)
    await slot(second.id).findByText(/B initial fault/)
    expect(slot(first.id).queryByText(/B initial fault/)).toBeNull()
    expect(slot(second.id).queryByText(/A tail fault/)).toBeNull()
    expect(slot(combo.id).getByRole('alert').textContent).toContain('A tail fault')
    expect(slot(combo.id).getByRole('alert').textContent).toContain('B initial fault')
    expect([...cache.get('P')!.getSeries('A')]).toEqual([1])
    expect(cache.get('P')?.length('B')).toBe(0)
    failA = false
    fireEvent.click(slot(first.id).getByRole('button', { name: 'Retry' }))
    await waitFor(() => expect(cache.get('P')?.length('A')).toBe(2))
    expect(slot(first.id).queryByRole('alert')).toBeNull()
    expect(slot(second.id).getByRole('alert').textContent).toContain('B initial fault')
    expect(slot(combo.id).getByRole('alert').textContent).not.toContain('A tail fault')
    expect(seen.map(({ outputs, startRow }) => [outputs, startRow])).toEqual([
      [['A'], 0], [['A'], 1], [['B'], 0], [['A'], 1],
    ])
    failB = false
    fireEvent.click(slot(second.id).getByRole('button', { name: 'Retry' }))
    await waitFor(() => expect(cache.get('P')?.length('B')).toBe(2))
    expect(slot(combo.id).getByText('Plot')).toBeTruthy()
    expect(slot(combo.id).queryByRole('alert')).toBeNull()
    expect(seen.map(({ outputs, startRow }) => [outputs, startRow])).toEqual([
      [['A'], 0], [['A'], 1], [['B'], 0], [['A'], 1], [['B'], 0],
    ])
  } finally { view.unmount(); cleanup() }
})

test.each([false, true])('late raw group response after replacing selected outputs cannot affect new chart (reject=%s)', async rejects => {
  const { first, second, cache, props, slot, cleanup } = rawChartFixture()
  let finishOld!: () => void
  const seen: string[][] = []
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    expect(command).toBe('get_last_run_chart_series')
    const request = args as RawRequest
    seen.push(request.outputs)
    if (request.outputs.includes('A')) return new Promise((resolve, reject) => {
      finishOld = () => rejects ? reject(Error('old A fault')) : resolve(rawReply(request))
    })
    return rawReply(request)
  })
  const view = render(<ResultChart {...props} panels={[first]} />)
  try {
    await waitFor(() => expect(finishOld).toBeTypeOf('function'))
    view.rerender(<ResultChart {...props} panels={[second]} />)
    await waitFor(() => expect(cache.get('P')?.length('B')).toBe(2))
    await act(async () => finishOld())
    expect(cache.get('P')?.length('A')).toBe(0)
    expect([...cache.get('P')!.getSeries('B')]).toEqual([1, 2])
    expect(slot(second.id).queryByRole('alert')).toBeNull()
    expect(slot(second.id).queryByRole('button', { name: 'Retry' })).toBeNull()
    expect(seen).toEqual([['A'], ['B']])
  } finally { view.unmount(); cleanup() }
})

test.each([false, true])('retry of failed raw group does not cancel or reissue a pending independent group (reject=%s)', async rejectB => {
  const { first, second, combo, cache, props, slot, cleanup } = rawChartFixture()
  const seen: RawRequest[] = []
  let failA = true
  let finishB!: () => void
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    expect(command).toBe('get_last_run_chart_series')
    const request = args as RawRequest
    seen.push(request)
    if (request.outputs.includes('A') && request.startRow > 0 && failA) {
      failA = false
      throw Error('A first tail failed')
    }
    if (request.outputs.includes('B')) return new Promise((resolve, reject) => {
      finishB = () => rejectB ? reject(Error('B independent failure')) : resolve(rawReply(request))
    })
    return rawReply(request)
  })
  const view = render(<ResultChart {...props} rowCount={1} revision={1} panels={[first]} />)
  try {
    await waitFor(() => expect(cache.get('P')?.length('A')).toBe(1))
    view.rerender(<ResultChart {...props} panels={[first, second, combo]} />)
    await slot(first.id).findByText(/A first tail failed/)
    await waitFor(() => expect(finishB).toBeTypeOf('function'))
    expect(slot(second.id).getByText('Loading results…')).toBeTruthy()
    fireEvent.click(slot(first.id).getByRole('button', { name: 'Retry' }))
    expect(slot(first.id).getByText('Loading results…')).toBeTruthy()
    expect(seen.map(({ outputs }) => outputs)).toEqual([['A'], ['A'], ['B']])
    await act(async () => finishB())
    await waitFor(() => expect(cache.get('P')?.length('A')).toBe(2))
    expect(slot(first.id).queryByRole('alert')).toBeNull()
    expect(seen.map(({ outputs, startRow }) => [outputs, startRow])).toEqual([
      [['A'], 0], [['A'], 1], [['B'], 0], [['A'], 1],
    ])
    if (rejectB) {
      expect(slot(second.id).getByRole('alert').textContent).toContain('B independent failure')
      expect(slot(combo.id).getByRole('alert').textContent).toContain('B independent failure')
    } else {
      expect(slot(second.id).queryByRole('alert')).toBeNull()
      expect(slot(combo.id).getByText('Plot')).toBeTruthy()
    }
  } finally { view.unmount(); cleanup() }
})

test('malformed batch fails only its actual names atomically and an overlapping chart reports the group once', async () => {
  const { first, second, combo, cache, props, slot, cleanup } = rawChartFixture()
  const seen: string[][] = []
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    expect(command).toBe('get_last_run_chart_series')
    const request = args as RawRequest
    seen.push(request.outputs)
    if (seen.length === 1) return { ...rawReply(request), series: { A: [1, 2] } }
    return rawReply(request)
  })
  const view = render(<ResultChart {...props} panels={[first, second, combo]} />)
  try {
    const mismatch = /Result response does not match the requested source or range/
    await slot(first.id).findByText(mismatch)
    await slot(second.id).findByText(mismatch)
    const combined = slot(combo.id).getByRole('alert').textContent!
    expect(combined.match(new RegExp(mismatch.source, 'g'))).toHaveLength(1)
    expect(cache.get('P')?.length('A')).toBe(0)
    expect(cache.get('P')?.length('B')).toBe(0)
    fireEvent.click(slot(first.id).getByRole('button', { name: 'Retry' }))
    await waitFor(() => expect(cache.get('P')?.length('A')).toBe(2))
    expect(slot(first.id).queryByRole('alert')).toBeNull()
    expect(slot(second.id).getByRole('alert').textContent).toMatch(mismatch)
    fireEvent.click(slot(combo.id).getByRole('button', { name: 'Retry' }))
    await waitFor(() => expect(cache.get('P')?.length('B')).toBe(2))
    expect(slot(combo.id).queryByRole('alert')).toBeNull()
    expect(seen).toEqual([['A', 'B'], ['A'], ['B']])
  } finally { view.unmount(); cleanup() }
})
