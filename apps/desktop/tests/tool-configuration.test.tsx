import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { isInaccessible } from '@testing-library/dom'
import { expect, test, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { confirm, open, save } from '@tauri-apps/plugin-dialog'
import App from '../src/App'
import { loadReadbackPeers } from '../src/electronicload'
import WavegenActionEditor from '../src/WavegenActionEditor'
import WavegenSetupFields from '../src/toolSetup/WavegenSetupFields'
import { useState } from 'react'
import { waveforms, waveformDefaults, type WavegenSetup } from '../src/wavegen'
import { curatedResultFields } from '../src/inputValue'
import ElectronicLoadActionEditor from '../src/ElectronicLoadActionEditor'
import ScopesActionEditor from '../src/ScopesActionEditor'
import ScopesSetupFields from '../src/toolSetup/ScopesSetupFields'
import { ScopesCapabilityProvider } from '../src/toolSetup/scopesCapabilities'
import PowersSetupFields from '../src/toolSetup/PowersSetupFields'
import ErrorQueueSetup from '../src/ErrorQueueSetup'
import { ExpressionOperandEditor } from '../src/InputValueEditor'
import { I18nProvider } from '../src/i18n/I18nProvider'
import type { ExpressionOperandWire } from '../src/inputValue'
import ToolSetupEditor from '../src/ToolSetupEditor'
import type { ToolInstance } from '../src/toolSetup/types'
import BackgroundSetup from '../src/BackgroundSetup'
import type { BackgroundConfig, ToolActionStep, WorkflowStep } from '../src/workflow'
import { addBackgroundChartPanel, chartPanelToSavedChart } from '../src/chartPanels'
import { createToolConfigurationFixture } from './support/toolConfigurationFixture'
import loadCapabilities from '../../../tests/fixtures/electronicload/capabilities.json'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(), Channel: class {} }))
vi.mock('@tauri-apps/api/app', () => ({ getVersion: async () => '0.2.0' }))
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ setTheme: async () => {} }) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn(), open: vi.fn(), save: vi.fn() }))

const { state, original, empty, backgroundMeter, toolStatus, click, tab, calls, savedDraft, serialBackgroundDraft } = createToolConfigurationFixture()

test('Scope Single Wait shows fixed integer inputs without force or capability queries', () => {
  let step: ToolActionStep = { type: 'tool-action', id: 'trigger', target: 'scopes-1',
    action: 'single-wait', arguments: { trigger_timeout_ms: 5000, trigger_poll_interval_ms: 100 } }
  const changes = vi.fn((next: ToolActionStep) => { step = next })
  const view = () => <ScopesActionEditor step={step} instances={[]} earlierSteps={[]}
    earlierVariables={[]} disabled={false} onChange={changes} stepLabel={item => item.id}
    executionMode="simulate" modelId={undefined} scopesExecutableKey="scopes.exe" />
  const { rerender } = render(view())
  const trigger = screen.getByRole('spinbutton', { name: 'Trigger Timeout (ms)' }) as HTMLInputElement
  const poll = screen.getByRole('spinbutton', { name: 'Poll Interval (ms)' }) as HTMLInputElement
  expect(trigger.value).toBe('5000')
  expect(poll.value).toBe('100')
  expect(screen.getByRole('spinbutton', { name: 'Poll Interval (ms)', description: /no greater than Trigger Timeout/ })).toBe(poll)
  expect(screen.getByRole('spinbutton', { name: 'Trigger Timeout (ms)', description: /successful Step result.*No force trigger/ })).toBe(trigger)
  expect(screen.queryByRole('checkbox', { name: /Force Trigger/i })).toBeNull()
  expect(vi.mocked(invoke)).not.toHaveBeenCalledWith('get_scopes_capabilities', expect.anything())
  fireEvent.change(trigger, { target: { value: '12000' } })
  rerender(view())
  expect(step.arguments.trigger_timeout_ms).toBe(12000)
  fireEvent.change(screen.getByRole('spinbutton', { name: 'Poll Interval (ms)' }), { target: { value: '250' } })
  rerender(view())
  expect(step.arguments.trigger_poll_interval_ms).toBe(250)
  const count = changes.mock.calls.length
  fireEvent.change(screen.getByRole('spinbutton', { name: 'Poll Interval (ms)' }), { target: { value: '-1' } })
  expect(changes).toHaveBeenCalledTimes(count)
  expect(step.arguments).toEqual({ trigger_timeout_ms: 12000, trigger_poll_interval_ms: 250 })
  expect(step.bindings).toBeUndefined()
})

test.each([
  ['en', 'Slope', ['Positive', 'Negative', 'Either', 'Alternate']],
  ['zh-TW', '斜率', ['正向', '負向', '任一方向', '交替']],
] as const)('Scope slope choices render in %s and keep their original values', async (locale, field, labels) => {
  const step: ToolActionStep = { type: 'tool-action', id: 'trigger', target: 'scopes-1',
    action: 'trigger-edge', arguments: { source_channel: 1, level: 0, slope: 'positive' } }
  const onChange = vi.fn()
  vi.mocked(invoke).mockResolvedValueOnce({
    analog_channels: 2, trigger_edge_slopes: ['positive', 'negative', 'either', 'alternate'],
  })
  render(<I18nProvider initialLanguage={locale}><ScopesActionEditor step={step}
    instances={[]} earlierSteps={[]} earlierVariables={[]} disabled={false}
    onChange={onChange} stepLabel={item => item.id} executionMode="simulate"
    modelId={undefined} scopesExecutableKey="scopes.exe" /></I18nProvider>)
  const slope = screen.getByRole('combobox', { name: field }) as HTMLSelectElement
  await waitFor(() => expect(slope.disabled).toBe(false))
  expect([...slope.options].filter(option => option.value).map(option => option.textContent)).toEqual([...labels])
  fireEvent.change(slope, { target: { value: 'alternate' } })
  expect(onChange).toHaveBeenCalledWith(expect.objectContaining({
    arguments: expect.objectContaining({ slope: 'alternate' }),
  }))
})

test('status Result hints show comparison types and values without rewriting IF operands', () => {
  const scope: ToolActionStep = { type: 'tool-action', id: 'single', target: 'scopes-1', action: 'single-wait', arguments: {} }
  const power: ToolActionStep = { type: 'tool-action', id: 'protection', target: 'powers-1', action: 'protection-status', arguments: {} }
  const cases = [
    [scope, '/outcome', /String.*natural.*timeout/],
    [scope, '/timed_out', /Boolean.*true.*false/],
    [scope, '/capture_allowed', /Boolean.*true.*false/],
    [power, '/protection_tripped', /Boolean.*true.*false/],
    [power, '/over_voltage_tripped', /Boolean.*true.*false/],
    [power, '/over_current_tripped', /Boolean.*true.*false/],
  ] as const
  for (const [step, pointer, hint] of cases) {
    const onChange = vi.fn()
    const { unmount } = render(<ExpressionOperandEditor side="Left"
      value={{ source: 'step-output', step_id: step.id, pointer }}
      onChange={onChange} disabled={false} earlierSteps={[step]}
      instances={original.tool_instances} earlierVariables={[]} stepLabel={item => item.id} />)
    expect(screen.getByText(hint)).toBeTruthy()
    expect(onChange).not.toHaveBeenCalled()
    unmount()
  }

  let value: ExpressionOperandWire = { source: 'step-output', step_id: 'single', pointer: '/outcome' }
  const onChange = vi.fn((next: ExpressionOperandWire) => { value = next })
  const view = () => <ExpressionOperandEditor side="Left" value={value} onChange={onChange}
    disabled={false} earlierSteps={[scope]} instances={original.tool_instances}
    earlierVariables={[]} stepLabel={item => item.id} />
  const { rerender, unmount } = render(view())
  fireEvent.change(screen.getByRole('combobox', { name: 'Result' }), { target: { value: '/timed_out' } })
  rerender(view())
  expect(value).toEqual({ source: 'step-output', step_id: 'single', pointer: '/timed_out' })
  expect(screen.getByText(/Boolean.*true.*false/)).toBeTruthy()
  expect(screen.queryByText(/String.*natural.*timeout/)).toBeNull()
  const calls = onChange.mock.calls.length
  fireEvent.change(screen.getByRole('combobox', { name: 'Result' }), { target: { value: 'custom' } })
  expect(onChange).toHaveBeenCalledTimes(calls)
  expect(screen.queryByText(/Boolean.*true.*false/)).toBeNull()
  unmount()

  const { unmount: closeZh } = render(<I18nProvider initialLanguage="zh-TW">
    <ExpressionOperandEditor side="Left" value={{ source: 'step-output', step_id: 'single', pointer: '/outcome' }}
      onChange={vi.fn()} disabled={false} earlierSteps={[scope]} instances={original.tool_instances}
      earlierVariables={[]} stepLabel={item => item.id} />
  </I18nProvider>)
  expect(screen.getByText(/String.*natural.*timeout/)).toBeTruthy()
  closeZh()
})

test.each(['root', 'nested', 'unreferenced'])('Background binding removal respects %s references', kind => {
  const action: WorkflowStep = { type: 'background', id: 'on', background_id: 'background-1', action: 'worker-on', capture: false }
  const steps: WorkflowStep[] = kind === 'root' ? [action] : kind === 'nested' ? [
    { type: 'for', id: 'for', variable: 'i', range: { start: '0', stop: '1', step: '1' }, steps: [
      { type: 'while', id: 'while', left: { source: 'literal', value: true }, operator: 'equal',
        right: { source: 'literal', value: true }, max_iterations: 1, steps: [action] },
    ] },
  ] : []
  const onChange = vi.fn()
  render(<BackgroundSetup instance={backgroundMeter}
    value={[{ id: 'background-1', tool_instance_id: 'meters-1', live_monitor: false, limit_count: 10 }]}
    steps={steps} onChange={onChange} />)
  fireEvent.click(screen.getByRole('button', { name: 'Expand Background Streaming' }))
  const binding = screen.getByLabelText('Enable Background Streaming') as HTMLInputElement
  expect(binding.disabled).toBe(kind !== 'unreferenced')
  if (kind === 'unreferenced') {
    fireEvent.click(binding)
    expect(onChange).toHaveBeenCalledWith([])
  }
  else expect(onChange).not.toHaveBeenCalled()
})

const instance = (id: string) => within(screen.getByRole('button', {
  name: new RegExp(`^(?:Expand|Collapse) ${id}$`),
}).closest('fieldset')!)

test('all Tool instances place Background Streaming between tool setup and Live Device', () => {
  const serial: ToolInstance = { id: 'serial-1', tool: 'serial', setup: {
    transport: 'serial', baud: 9600, data_bits: 8, parity: 'none', stop_bits: 1, flow_control: 'none', timeout_ms: 1000,
  } }
  const instances = [backgroundMeter, ...original.tool_instances, serial]
  render(<ToolSetupEditor value={instances} steps={[]} onChange={vi.fn()} disabled={false}
    configuredToolTypes={instances.map(item => item.tool)} resourceIdentities={{}} executionMode="simulate"
    metersExecutableKey="" powersExecutableKey="" scopesExecutableKey="" onBackgroundsChange={vi.fn()}
    renderResource={item => <h4>Live Device {item.id}</h4>} renderPowersDeviceStatus={() => null} />)
  const headings = { meters: 'Measurement Setup', powers: 'Protection Setup', scopes: 'Channel Configuration',
    serial: 'Communication Setup', wavegen: 'Output Setup', electronicload: 'Protection Setup' }
  const toolTypes = screen.getByRole('combobox', { name: 'Tool type' }) as HTMLSelectElement
  expect([...toolTypes.options].find(option => option.value === 'scopes')?.textContent).toBe('Scopes')
  expect([...toolTypes.options].find(option => option.value === 'meters')?.textContent).toBe('Meters')
  for (const item of instances) {
    const card = instance(item.id)
    const setup = card.getByText(headings[item.tool])
    if (item.tool === 'wavegen') {
      expect(card.queryByLabelText('Enable Background Streaming')).toBeNull()
      expect(setup.compareDocumentPosition(card.getByText('Live Device ' + item.id)) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
      continue
    }
    const background = card.getByRole('heading', { name: /Background Streaming$/ })
    const resource = card.getByRole('heading', { name: `Live Device ${item.id}` })
    expect(setup.compareDocumentPosition(background) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(background.compareDocumentPosition(resource) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect((card.getByLabelText('Enable Background Streaming') as HTMLInputElement).disabled)
      .toBe(item.tool === 'powers')
  }
})

test('Electronic Load cards preserve independent setups and expose their own Live Device', async () => {
  let items: ToolInstance[] = [
    { id: 'load-1', tool: 'electronicload', setup: { average: 4, protection: { software_current_enabled: false }, von: { voltage: 2.5, latch: 'off' } } },
    { id: 'load-2', tool: 'electronicload', setup: { average: 8 } },
  ]
  const change = vi.fn((next: ToolInstance[]) => { items = next })
  vi.mocked(invoke).mockResolvedValueOnce(loadCapabilities).mockResolvedValueOnce(loadCapabilities)
  let executionMode: 'simulate' | 'live' = 'simulate'
  const view = () => <ToolSetupEditor value={items} steps={[]} onChange={change} disabled={false}
    configuredToolTypes={['electronicload']} resourceIdentities={{}} executionMode={executionMode}
    metersExecutableKey="" powersExecutableKey="" scopesExecutableKey="" loadExecutableKey="electronicload.exe"
    onBackgroundsChange={vi.fn()} renderResource={item => <h4>Live Device {item.id}</h4>}
    renderPowersDeviceStatus={() => null} />
  const { rerender } = render(view())
  await screen.findAllByText('IT8812C')
  const first = instance('load-1')
  const second = instance('load-2')
  for (const [card, id] of [[first, 'load-1'], [second, 'load-2']] as const) {
    expect(card.getByRole('button', { name: 'Expand Protection Setup' }).getAttribute('aria-expanded')).toBe('false')
    expect(card.queryByText(/Background Streaming/)).toBeNull()
    expect(card.getByRole('heading', { name: `Live Device ${id}` })).toBeTruthy()
    fireEvent.click(card.getByRole('button', { name: 'Expand Auxiliary Setup' }))
  }
  const average = /Average count/
  const averageInput = first.getByRole<HTMLInputElement>('spinbutton', { name: average, description: /whole number.*2–16/ })
  expect([averageInput.min, averageInput.max, averageInput.step]).toEqual(['2', '16', '1'])
  fireEvent.change(averageInput, { target: { value: '5' } })
  rerender(view())
  fireEvent.click(first.getByRole('button', { name: 'Expand Protection Setup' }))
  expect(first.getByRole('button', { name: 'Collapse Auxiliary Setup' }).getAttribute('aria-expanded')).toBe('true')
  fireEvent.click(first.getByRole('button', { name: 'Collapse Protection Setup' }))
  fireEvent.click(first.getByRole('button', { name: 'Collapse load-1' }))
  expect(first.getByText(/Electronic Load · Protection configured · Average count: 5 · VON: 2.5 V \/ Latch OFF/)).toBeTruthy()
  fireEvent.click(second.getByRole('button', { name: 'Collapse load-2' }))
  expect(second.getByText(/No protection settings configured · Average count: 8 · VON: Unchanged/i)).toBeTruthy()
  fireEvent.click(first.getByRole('button', { name: 'Expand load-1' }))
  fireEvent.click(second.getByRole('button', { name: 'Expand load-2' }))
  expect((first.getByRole('spinbutton', { name: average }) as HTMLInputElement).value).toBe('5')
  expect((second.getByRole('spinbutton', { name: average }) as HTMLInputElement).value).toBe('8')

  // Without a confirmed Live model, do not imply that the Simulation range applies.
  executionMode = 'live'
  rerender(view())
  const unknownAverage = first.getByRole<HTMLInputElement>('spinbutton', {
    name: average, description: /whole number.*supported average count range is not yet available/,
  })
  expect([unknownAverage.min, unknownAverage.max, unknownAverage.step]).toEqual(['', '', '1'])
  expect(unknownAverage.value).toBe('5')
  expect(first.getByRole<HTMLButtonElement>('button', { name: 'Average Status' }).disabled).toBe(true)
})

test('Electronic Load manual operations require the selected resource to be saved and confirmed', async () => {
  state.tools.push(toolStatus('electronicload'))
  state.newDraft = { ...original, tool_instances: [{ id: 'load-1', tool: 'electronicload', setup: {} }] }
  const identity = { manufacturer: 'ITECH', model: 'IT8812C', model_id: 'itech-it8812c', serial: null, identity: null }
  const a = 'USB0::A::INSTR'
  const b = 'ASRL4::INSTR'
  state.resources['load-1'] = a
  state.identities['load-1'] = identity
  let failVonRead = false
  let failProtectionClear = false
  const existing = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'get_electronicload_capabilities') return loadCapabilities
    if (command === 'discover_electronicload_resources') return {
      resources: [a, b].map(resource => ({ ...identity, resource, product_supported: true })), probe_errors: [],
    }
    if (command === 'identify_and_save_electronicload_resource') {
      expect(args).toEqual({ instanceId: 'load-1', resource: b, expectedModelId: identity.model_id })
      state.resources['load-1'] = b
      state.identities['load-1'] = identity
      return undefined
    }
    if (command === 'electronicload_settings_operation') {
      const operation = (args as { command: string }).command
      if (operation === 'average-status') return { average_count: 7 }
      if (operation === 'von-status') {
        if (failVonRead) throw new Error('VON readback unavailable')
        return { threshold_v: '2.50', latch: 'off' }
      }
      if (operation === 'protection-status') return {
        input_state: 'OFF', condition: { raw: 194, flags: ['OC', 'RUN'] },
        settings: { software_current_enabled: true, software_current_limit: '5.00', software_current_delay: '0',
          software_power_limit: '200', software_power_delay: '0', hardware_power_limit: '250' },
      }
      if (failProtectionClear) throw new Error('Protection clear unavailable')
      return { input_state: 'OFF', condition: { raw: 0, flags: [] } }
    }
    if (command === 'read_and_drain_errors') {
      const { confirmedResource } = args as { confirmedResource: string }
      if (confirmedResource !== state.resources['load-1']) throw new Error('Confirmed resource changed')
      return { status: 'drained', entries: [{ code: '-100', message: `Queue evidence for ${confirmedResource}` }], error: null }
    }
    return existing(command, args)
  })
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand powers details' })
  tab('Setup')
  click('Live')
  const card = instance('load-1')
  fireEvent.click(card.getByRole('button', { name: 'Expand Protection Setup' }))
  fireEvent.click(card.getByRole('button', { name: 'Expand Auxiliary Setup' }))
  const operation = (name: string) => card.getByRole<HTMLButtonElement>('button', { name })
  const names = ['Protection Status', 'Clear Protection', 'Average Status', 'VON Status']
  await waitFor(() => expect(operation('Clear Protection').disabled).toBe(false))
  const drain = () => operation('Read & Drain Errors')
  const readQueueA = async () => {
    await waitFor(() => expect(drain().disabled).toBe(false))
    fireEvent.click(drain())
    expect(await card.findByText(`Queue evidence for ${a}`)).toBeTruthy()
    await waitFor(() => expect(drain().disabled).toBe(false))
  }
  await readQueueA()
  fireEvent.click(operation('List Resources'))
  await card.findByRole('combobox', { name: 'Discovered Resources' })
  await waitFor(() => expect(operation('List Resources').disabled).toBe(false))
  const expectUnconfirmed = () => {
    for (const name of names) expect(operation(name).disabled).toBe(true)
    expect(drain().disabled).toBe(true)
    expect(card.queryByText(`Queue evidence for ${a}`)).toBeNull()
    const count = calls().filter(([command]) => command === 'read_and_drain_errors').length
    fireEvent.click(drain())
    expect(calls().filter(([command]) => command === 'read_and_drain_errors')).toHaveLength(count)
  }
  // Both typed and discovered unsaved targets must expire the old queue evidence.
  // Editing must also keep keyboard focus when target readiness first changes.
  const resourceInput = () => card.getByRole<HTMLInputElement>('textbox', { name: 'Live Resource' })
  act(() => resourceInput().focus())
  expect(document.activeElement).toBe(resourceInput())
  fireEvent.change(resourceInput(), { target: { value: a.slice(0, -1) } })
  expect(document.activeElement).toBe(resourceInput())
  expectUnconfirmed()
  fireEvent.change(resourceInput(), { target: { value: a.slice(0, -2) } })
  expect(document.activeElement).toBe(resourceInput())
  expect(resourceInput().value).toBe(a.slice(0, -2))
  expectUnconfirmed()
  fireEvent.change(resourceInput(), { target: { value: b } })
  expect(resourceInput().value).toBe(b)
  expectUnconfirmed()
  fireEvent.change(card.getByRole('combobox', { name: 'Discovered Resources' }), { target: { value: a } })
  await waitFor(() => expect(drain().disabled).toBe(false))
  expect(card.queryByText(`Queue evidence for ${a}`)).toBeNull()
  await readQueueA()
  fireEvent.change(card.getByRole('combobox', { name: 'Discovered Resources' }), { target: { value: b } })
  expectUnconfirmed()
  expect(calls().filter(([command]) => command === 'electronicload_settings_operation')).toHaveLength(0)
  fireEvent.click(operation('Save Resource'))
  await waitFor(() => expect(operation('Clear Protection').disabled).toBe(false))
  expect(drain().disabled).toBe(false)
  expect(card.queryByText(`Queue evidence for ${a}`)).toBeNull()
  vi.mocked(confirm).mockResolvedValueOnce(false)
  fireEvent.click(operation('Clear Protection'))
  await waitFor(() => expect(operation('Clear Protection').disabled).toBe(false))
  expect(vi.mocked(confirm).mock.calls.at(-1)?.[0]).toContain(b)
  expect(calls().filter(([command]) => command === 'electronicload_settings_operation')).toHaveLength(0)
  fireEvent.click(operation('Clear Protection'))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('electronicload_settings_operation', {
    instanceId: 'load-1', executionMode: 'live', command: 'protection-clear', confirm: true,
    confirmedResource: b, confirmedModelId: 'itech-it8812c',
  }))
  const clearResult = await card.findByRole('region', { name: 'Clear Protection Result' })
  expect(within(clearResult).getByText('OFF')).toBeTruthy()
  expect(within(clearResult).getByText('No active conditions')).toBeTruthy()
  expect(within(clearResult).getByText('Raw condition register (includes unlisted bits)')).toBeTruthy()
  expect(within(clearResult).getByText('0')).toBeTruthy()
  fireEvent.click(operation('Protection Status'))
  const protectionReadback = within(card.getByRole('region', { name: 'Protection Status' }))
  // The register contains OC, RUN and an unlisted bit. Preserve the complete
  // raw value without inventing a meaning for that bit.
  expect(await protectionReadback.findByText('Overcurrent (OC), Reported condition (RUN)')).toBeTruthy()
  expect(protectionReadback.getByText('194')).toBeTruthy()
  expect(protectionReadback.getByText('5.00 A')).toBeTruthy()
  expect(card.queryByRole('region', { name: 'Clear Protection Result' })).toBeNull()
  // Cancelling a clear must not discard the latest successful status.
  vi.mocked(confirm).mockResolvedValueOnce(false)
  fireEvent.click(operation('Clear Protection'))
  await waitFor(() => expect(operation('Clear Protection').disabled).toBe(false))
  expect(protectionReadback.getByText('194')).toBeTruthy()
  expect(card.queryByRole('region', { name: 'Clear Protection Result' })).toBeNull()
  // A failed clear supersedes the old status without claiming success.
  failProtectionClear = true
  fireEvent.click(operation('Clear Protection'))
  const failedClear = within(await card.findByRole('region', { name: 'Clear Protection Result' }))
  expect((await failedClear.findByRole('alert')).textContent).toContain('Protection clear unavailable')
  expect(failedClear.queryByText('Protection clear completed.')).toBeNull()
  expect(protectionReadback.queryByText('194')).toBeNull()
  failProtectionClear = false
  fireEvent.click(operation('Protection Status'))
  expect(await protectionReadback.findByText('194')).toBeTruthy()
  expect(card.queryByRole('region', { name: 'Clear Protection Result' })).toBeNull()
  fireEvent.click(operation('Average Status'))
  const auxiliaryReadback = () => within(card.getByRole('region', { name: 'Auxiliary Readback' }))
  expect(await auxiliaryReadback().findByText('7')).toBeTruthy()
  fireEvent.click(operation('VON Status'))
  expect(await auxiliaryReadback().findByText('2.50 V')).toBeTruthy()
  expect(auxiliaryReadback().getByText('7')).toBeTruthy()
  expect(auxiliaryReadback().getByText('OFF')).toBeTruthy()
  expect(card.getByRole<HTMLInputElement>('spinbutton', { name: 'Average count' }).value).toBe('')
  failVonRead = true
  fireEvent.click(operation('VON Status'))
  expect((await auxiliaryReadback().findByRole('alert')).textContent).toContain('VON readback unavailable')
  expect(auxiliaryReadback().getByText('7')).toBeTruthy()
  expect(auxiliaryReadback().queryByText('2.50 V')).toBeNull()
  await waitFor(() => expect(drain().disabled).toBe(false))
  fireEvent.click(drain())
  expect(await card.findByText(`Queue evidence for ${b}`)).toBeTruthy()
  expect(card.queryByText(`Queue evidence for ${a}`)).toBeNull()
  await waitFor(() => expect(drain().disabled).toBe(false))
  const drainCount = calls().filter(([command]) => command === 'read_and_drain_errors').length
  vi.mocked(confirm).mockImplementationOnce(async () => {
    state.resources['load-1'] = a // External config changes while the confirmation is open.
    return true
  })
  fireEvent.click(drain())
  await waitFor(() => expect(calls().filter(([command]) => command === 'read_and_drain_errors')).toHaveLength(drainCount + 1))
  expect(calls().filter(([command]) => command === 'read_and_drain_errors').at(-1)).toEqual(['read_and_drain_errors', {
    toolId: 'electronicload', instanceId: 'load-1', executionMode: 'live',
    confirmedResource: b, confirmedModelId: 'itech-it8812c',
  }])
  expect(vi.mocked(confirm).mock.calls.at(-1)?.[0]).toContain(b)
  expect(await card.findByText(/Confirmed resource changed/)).toBeTruthy()
  expect(card.queryByText(`Queue evidence for ${b}`)).toBeNull()
  await waitFor(() => expect(drain().disabled).toBe(false))
  click('Simulation')
  expect(auxiliaryReadback().queryByText('7')).toBeNull()
  expect(auxiliaryReadback().queryByRole('alert')).toBeNull()
  expect(card.queryByText('194')).toBeNull()
  click('Live')
  expect(auxiliaryReadback().queryByText('7')).toBeNull()
}, 15000)

test('Electronic Load readback peers recognize explicit resource spelling without conflating serials or interfaces', () => {
  const resources = {
    original: 'USB0::0x1234::0x5678::Unit-A::INSTR',
    decimal: 'usb00::4660::22136::Unit-A::00::instr',
    otherSerial: 'USB0::4660::22136::unit-a::INSTR',
    otherInterface: 'USB0::4660::22136::Unit-A::1::INSTR',
    otherBoard: 'USB1::4660::22136::Unit-A::INSTR',
    asrl: 'ASRL4::INSTR',
    asrlAlias: ' asrl04::instr ',
    otherPort: 'ASRL5::INSTR',
    blank: '',
  }
  expect(loadReadbackPeers(resources, [resources.original])).toEqual(['original', 'decimal'])
  expect(loadReadbackPeers(resources, [resources.asrl])).toEqual(['asrl', 'asrlAlias'])
  expect(loadReadbackPeers(resources, ['', undefined, null])).toEqual([])
})

async function mountElectronicLoadReadbacks() {
  state.tools.push(toolStatus('electronicload'))
  state.newDraft = { ...original, tool_instances: [
    { id: 'load-1', tool: 'electronicload', setup: { average: 4 } },
    { id: 'load-2', tool: 'electronicload', setup: {} },
    { id: 'load-peer', tool: 'electronicload', setup: {} },
  ], workflow: { ...original.workflow, steps: [
    { type: 'tool-action', id: 'measure', target: 'load-1', action: 'measure', arguments: {} },
  ] } }
  const identity = { manufacturer: 'ITECH', model: 'IT8812C', model_id: 'itech-it8812c', serial: null, identity: null }
  state.resources = { 'load-1': 'ASRL4::INSTR', 'load-2': 'ASRL5::INSTR', 'load-peer': 'asrl04::instr' }
  state.identities = { 'load-1': identity, 'load-2': identity, 'load-peer': identity }
  let currentAverage = 2
  const replies = {
    failRun: false, failIdentify: false, failClear: false, failQueue: false,
    queueGate: undefined as Promise<void> | undefined,
    clearGate: undefined as Promise<void> | undefined,
  }
  let sharedQueueReads = 0
  const existing = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'get_electronicload_capabilities') return loadCapabilities
    if (command === 'identify_and_save_electronicload_resource') {
      if (replies.failIdentify) throw new Error('Identify unavailable')
      state.identities['load-1'] = identity
      currentAverage = 8
      return undefined
    }
    if (command === 'electronicload_settings_operation') {
      const { command: operation, instanceId } = args as { command: string; instanceId: string }
      if (operation === 'average-status') return { average_count: instanceId === 'load-2' ? 16 : currentAverage }
      if (operation === 'von-status') return { threshold_v: '2.50', latch: 'off' }
      if (operation === 'protection-status') return {
        input_state: 'OFF', condition: { raw: 194, flags: ['OC'] },
        settings: { software_current_enabled: true, software_current_limit: '5.00', software_current_delay: '0',
          software_power_limit: '200', software_power_delay: '0', hardware_power_limit: '250' },
      }
      if (operation === 'protection-clear') {
        if (replies.clearGate) await replies.clearGate
        if (replies.failClear) throw new Error('Clear unavailable')
        return { input_state: 'OFF', condition: { raw: 0, flags: [] } }
      }
    }
    if (command === 'read_and_drain_errors') {
      const { instanceId, confirmedResource } = args as { instanceId: string; confirmedResource: string }
      expect(confirmedResource).toBe(state.resources[instanceId])
      if (replies.queueGate) await replies.queueGate
      if (replies.failQueue) throw new Error('Queue response lost')
      if (instanceId === 'load-2') return {
        status: 'drained', entries: [{ code: '-100', message: 'Different device queue' }], error: null,
      }
      const firstDrain = sharedQueueReads++ === 0
      return {
        status: firstDrain ? 'not_fully_drained' : 'drained',
        entries: [{ code: '-100', message: firstDrain ? 'Shared queue first drain' : 'Shared queue remaining entry' }],
        error: null,
        read_evidence: { read_count: firstDrain ? 20 : 2, max_reads: 20,
          empty_confirmed: !firstDrain, limit_reached: firstDrain },
      }
    }
    if (command === 'run_workflow_live') {
      currentAverage = 4
      if (replies.failRun) throw new Error('Run response lost after setup')
      return { run_id: 1, status: 'succeeded', error: null, completed_successfully: true, manual_exportable: false,
        execution_count: 0, execution_revision: 0, latest_execution: null, pages: [], step_summaries: [], messages: [] }
    }
    if (command === 'get_last_run_executions') return { run_id: 1, offset: 0, total_executions: 0, executions: [] }
    return existing(command, args)
  })
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand powers details' })
  tab('Setup')
  click('Live')
  const first = instance('load-1')
  const second = instance('load-2')
  const peer = instance('load-peer')
  for (const card of [first, peer]) fireEvent.click(card.getByRole('button', { name: 'Expand Protection Setup' }))
  for (const card of [first, second, peer]) fireEvent.click(card.getByRole('button', { name: 'Expand Auxiliary Setup' }))
  const auxiliary = (card = first) => within(card.getByRole('region', { name: 'Auxiliary Readback' }))
  const operate = async (card: typeof first, name: string) => {
    const button = card.getByRole<HTMLButtonElement>('button', { name })
    await waitFor(() => expect(button.disabled).toBe(false))
    await act(async () => fireEvent.click(button))
    expect(card.getByRole<HTMLButtonElement>('button', { name }).disabled).toBe(false)
  }
  const readFirst = async (average: string) => {
    await operate(first, 'Average Status')
    expect(await auxiliary().findByText(average)).toBeTruthy()
    await operate(first, 'VON Status')
    expect(await auxiliary().findByText('2.50 V')).toBeTruthy()
    await operate(first, 'Clear Protection')
    expect(await first.findByRole('region', { name: 'Clear Protection Result' })).toBeTruthy()
  }
  const peerProtection = () => within(peer.getByRole('region', { name: 'Protection Status' }))
  const readPeer = async (average: string) => {
    await operate(peer, 'Average Status')
    expect(await auxiliary(peer).findByText(average)).toBeTruthy()
    await operate(peer, 'VON Status')
    expect(await auxiliary(peer).findByText('2.50 V')).toBeTruthy()
    await operate(peer, 'Protection Status')
    expect(await peerProtection().findByText('194')).toBeTruthy()
  }
  const expectPeerExpired = (oldAverage: string) => {
    expect(auxiliary(peer).queryByText(oldAverage)).toBeNull()
    expect(auxiliary(peer).queryByText('2.50 V')).toBeNull()
    expect(peerProtection().queryByText('194')).toBeNull()
  }
  const expectExpired = (oldAverage: string) => {
    expectPeerExpired(oldAverage)
    expect(auxiliary().queryByText(oldAverage)).toBeNull()
    expect(auxiliary().queryByText('2.50 V')).toBeNull()
    expect(first.queryByRole('region', { name: 'Clear Protection Result' })).toBeNull()
    expect(auxiliary(second).getByText('16')).toBeTruthy()
    expect(first.getByRole<HTMLInputElement>('spinbutton', { name: 'Average count' }).value).toBe('4')
    expect(first.getByRole('button', { name: 'Collapse Protection Setup' })).toBeTruthy()
  }
  await operate(second, 'Average Status')
  expect(await auxiliary(second).findByText('16')).toBeTruthy()

  return { replies, first, second, peer, auxiliary, operate, readFirst, readPeer, peerProtection, expectPeerExpired, expectExpired }
}

test('Electronic Load readbacks expire selectively when draining a shared Error Queue', async () => {
  const { replies, first, second, peer, auxiliary, operate, readPeer, peerProtection } = await mountElectronicLoadReadbacks()
  await operate(first, 'Average Status')
  await readPeer('2')
  // Draining an aliased Live resource consumes the same physical queue.
  await operate(second, 'Read & Drain Errors')
  expect(await second.findByText('Different device queue')).toBeTruthy()
  await operate(first, 'Read & Drain Errors')
  expect(await first.findByText('Shared queue first drain')).toBeTruthy()
  const beforeCancel = calls().filter(([command]) => command === 'read_and_drain_errors').length
  vi.mocked(confirm).mockResolvedValueOnce(false)
  await operate(peer, 'Read & Drain Errors')
  expect(calls().filter(([command]) => command === 'read_and_drain_errors')).toHaveLength(beforeCancel)
  expect(first.getByText('Shared queue first drain')).toBeTruthy()
  await operate(peer, 'Read & Drain Errors')
  expect(await peer.findByText('Shared queue remaining entry')).toBeTruthy()
  expect(first.queryByText('Shared queue first drain')).toBeNull()
  expect(second.getByText('Different device queue')).toBeTruthy()
  expect(auxiliary().getByText('2')).toBeTruthy()
  expect(auxiliary(peer).getByText('2')).toBeTruthy()
  expect(auxiliary(peer).getByText('2.50 V')).toBeTruthy()
  expect(peerProtection().getByText('194')).toBeTruthy()

  // Repeating a drain on the same card retains evidence until confirmation,
  // then removes the old result while IPC is still pending.
  vi.mocked(confirm).mockResolvedValueOnce(false)
  const queueCallsBeforeRepeat = calls().filter(([command]) => command === 'read_and_drain_errors').length
  await operate(peer, 'Read & Drain Errors')
  expect(calls().filter(([command]) => command === 'read_and_drain_errors')).toHaveLength(queueCallsBeforeRepeat)
  expect(peer.getByText('Shared queue remaining entry')).toBeTruthy()
  let releaseQueue!: () => void
  replies.queueGate = new Promise<void>(resolve => { releaseQueue = resolve })
  fireEvent.click(peer.getByRole('button', { name: 'Read & Drain Errors' }))
  await waitFor(() => expect(calls().filter(([command]) => command === 'read_and_drain_errors')).toHaveLength(queueCallsBeforeRepeat + 1))
  expect(await peer.findByText('Read & Drain Errors in progress…')).toBeTruthy()
  expect(peer.queryByText('Shared queue remaining entry')).toBeNull()
  expect(peer.queryByText(/Reads 2\/20/)).toBeNull()
  expect(second.getByText('Different device queue')).toBeTruthy()
  expect(auxiliary(peer).getByText('2')).toBeTruthy()
  expect(peerProtection().getByText('194')).toBeTruthy()
  await act(async () => { releaseQueue() })
  replies.queueGate = undefined
  expect(await peer.findByText('Shared queue remaining entry')).toBeTruthy()
  expect(peer.queryByText('Read & Drain Errors in progress…')).toBeNull()

  // A failed dispatch can still have consumed entries; do not keep peer evidence.
  replies.failQueue = true
  await operate(first, 'Read & Drain Errors')
  expect(await first.findByText(/Queue response lost/)).toBeTruthy()
  expect(peer.queryByText('Shared queue remaining entry')).toBeNull()
  expect(second.getByText('Different device queue')).toBeTruthy()
  expect(auxiliary(peer).getByText('2')).toBeTruthy()
  expect(peerProtection().getByText('194')).toBeTruthy()
}, 15000)

test('Electronic Load readbacks expire selectively when clearing protection on a shared resource', async () => {
  const { replies, first, second, peer, auxiliary, operate, readPeer, peerProtection } = await mountElectronicLoadReadbacks()
  await operate(first, 'Average Status')
  await operate(first, 'VON Status')
  await readPeer('2')
  await operate(second, 'Read & Drain Errors')
  replies.failQueue = true
  await operate(first, 'Read & Drain Errors')
  // Clear affects only the shared device's protection evidence, not its auxiliary readings.
  await operate(first, 'Protection Status')
  const firstProtection = () => within(first.getByRole('region', { name: 'Protection Status' }))
  expect(await firstProtection().findByText('194')).toBeTruthy()
  const clearCalls = () => calls().filter(([name, args]) => name === 'electronicload_settings_operation' && (args as { command: string })?.command === 'protection-clear').length
  const beforeClear = clearCalls()
  vi.mocked(confirm).mockResolvedValueOnce(false)
  await operate(first, 'Clear Protection')
  expect(clearCalls()).toBe(beforeClear)
  expect(firstProtection().getByText('194')).toBeTruthy()
  expect(peerProtection().getByText('194')).toBeTruthy()
  let releaseClear!: () => void
  replies.clearGate = new Promise<void>(resolve => { releaseClear = resolve })
  fireEvent.click(first.getByRole('button', { name: 'Clear Protection' }))
  await waitFor(() => expect(clearCalls()).toBe(beforeClear + 1))
  expect(await first.findByText('Clear Protection in progress…')).toBeTruthy()
  expect(firstProtection().queryByText('194')).toBeNull()
  expect(first.queryByRole('region', { name: 'Clear Protection Result' })).toBeNull()
  expect(peerProtection().queryByText('194')).toBeNull()
  expect(auxiliary().getByText('2')).toBeTruthy()
  expect(auxiliary().getByText('2.50 V')).toBeTruthy()
  expect(first.getByText(/Queue response lost/)).toBeTruthy()
  expect(second.getByText('Different device queue')).toBeTruthy()
  await act(async () => { releaseClear() })
  replies.clearGate = undefined
  expect(await first.findByRole('region', { name: 'Clear Protection Result' })).toBeTruthy()
  expect(first.queryByText('Clear Protection in progress…')).toBeNull()
  expect(peerProtection().queryByText('194')).toBeNull()
  expect(auxiliary(peer).getByText('2')).toBeTruthy()
  expect(auxiliary(peer).getByText('2.50 V')).toBeTruthy()
  await operate(peer, 'Protection Status')
  expect(await peerProtection().findByText('194')).toBeTruthy()
  replies.failClear = true
  const beforeFailedClear = clearCalls()
  replies.clearGate = new Promise<void>(resolve => { releaseClear = resolve })
  fireEvent.click(first.getByRole('button', { name: 'Clear Protection' }))
  await waitFor(() => expect(clearCalls()).toBe(beforeFailedClear + 1))
  expect(await first.findByText('Clear Protection in progress…')).toBeTruthy()
  expect(first.queryByRole('region', { name: 'Clear Protection Result' })).toBeNull()
  await act(async () => { releaseClear() })
  replies.clearGate = undefined
  expect(await first.findByText(/Clear unavailable/)).toBeTruthy()
  expect(first.queryByText('Clear Protection in progress…')).toBeNull()
  expect(peerProtection().queryByText('194')).toBeNull()
  expect(auxiliary(peer).getByText('2')).toBeTruthy()
  replies.failClear = false
  await operate(peer, 'Protection Status')
  expect(await peerProtection().findByText('194')).toBeTruthy()
}, 15000)

test('Electronic Load readbacks expire after re-identification and dispatched Live Runs on a shared resource', async () => {
  const { replies, first, second, peer, auxiliary, operate, readFirst, readPeer, peerProtection, expectPeerExpired, expectExpired } = await mountElectronicLoadReadbacks()
  await readFirst('2')
  await readPeer('2')
  // Re-identification with the real DTO shape: unchanged address/model, no serial.
  await operate(first, 'Save Resource')
  expectExpired('2')
  await readFirst('8')
  await readPeer('8')

  const runButton = () => screen.getByRole<HTMLButtonElement>('button', { name: 'Run Live' })
  const startLiveRun = async () => {
    tab('Workflow')
    // Manual device operations restart Live Preflight; wait for the actual Run gate.
    await waitFor(() => expect(runButton().disabled).toBe(false))
    fireEvent.click(runButton())
  }
  const confirmationsBeforeCancel = vi.mocked(confirm).mock.calls.length
  vi.mocked(confirm).mockResolvedValueOnce(false)
  await startLiveRun()
  await waitFor(() => expect(confirm).toHaveBeenCalledTimes(confirmationsBeforeCancel + 1))
  await waitFor(() => expect(runButton().disabled).toBe(false))
  expect(calls().filter(([command]) => command === 'run_workflow_live')).toHaveLength(0)
  tab('Setup')
  expect(auxiliary().getByText('8')).toBeTruthy()
  expect(auxiliary().getByText('2.50 V')).toBeTruthy()
  expect(first.getByRole('region', { name: 'Clear Protection Result' })).toBeTruthy()
  expect(auxiliary(peer).getByText('8')).toBeTruthy()
  expect(peerProtection().getByText('194')).toBeTruthy()

  await startLiveRun()
  await waitFor(() => expect(calls().filter(([command]) => command === 'run_workflow_live')).toHaveLength(1))
  await waitFor(() => expect(runButton().disabled).toBe(false))
  tab('Setup')
  expectExpired('8')
  await readFirst('4')
  await readPeer('4')

  // A lost response is not proof that the device remained unchanged.
  replies.failRun = true
  await startLiveRun()
  await waitFor(() => expect(calls().filter(([command]) => command === 'run_workflow_live')).toHaveLength(2))
  expect(await screen.findByText(/Run response lost after setup/)).toBeTruthy()
  await waitFor(() => expect(runButton().disabled).toBe(false))
  tab('Setup')
  expectExpired('4')
  await operate(first, 'Average Status')
  expect(await auxiliary().findByText('4')).toBeTruthy()
  await readPeer('4')
  replies.failIdentify = true
  await operate(first, 'Save Resource')
  expect(await screen.findByText(/Identify unavailable/)).toBeTruthy()
  expectPeerExpired('4')
  expect(auxiliary().queryByText('4')).toBeNull()
  expect(first.getByRole<HTMLButtonElement>('button', { name: 'Average Status' }).disabled).toBe(true)
  expect(auxiliary(second).getByText('16')).toBeTruthy()
}, 15000)

test.each(['clear', 'identify', 'change-path', 'reset', 'refresh'] as const)(
  'Electronic Load does not retain confirmed readbacks after %s followed by a failed refresh',
  async mutation => {
    state.tools.push(toolStatus('electronicload'))
    state.newDraft = { ...original, tool_instances: [{ id: 'load-1', tool: 'electronicload', setup: { average: 4 } }],
      workflow: { ...original.workflow, steps: [{ type: 'tool-action', id: 'measure', target: 'load-1', action: 'measure', arguments: {} }] } }
    const identity = { manufacturer: 'ITECH', model: 'IT8812C', model_id: 'itech-it8812c', serial: null, identity: null }
    state.resources['load-1'] = 'ASRL4::INSTR'
    state.identities['load-1'] = identity
    let failRefresh = false
    let failIdentifyRefresh = mutation === 'identify'
    let queueMessage = 'previous queue evidence'
    const executableMutation = mutation !== 'clear' && mutation !== 'identify'
    const oldCandidate = 'USB0::0x1234::0x5678::OLDLOAD::INSTR'
    const newCandidate = 'USB0::0x1234::0x5678::NEWLOAD::INSTR'
    const probeResource = 'USB0::0x1234::0x5678::FAILEDLOAD::INSTR'
    const probeDiagnostic = `${probeResource} (probe_failed)`
    let freshDiscovery = false
    let preflightReply: Promise<string[]> | undefined
    const preflightCalls = () => calls().filter(([name]) => name === 'check_live_preflight').length
    const existing = vi.mocked(invoke).getMockImplementation()!
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      if (command === 'check_live_preflight' && preflightReply) return preflightReply
      if (command === 'get_electronicload_capabilities') return loadCapabilities
      if (command === 'electronicload_settings_operation') return { average_count: failRefresh ? 8 : 2 }
      if (command === 'read_and_drain_errors') return { status: 'drained', entries: [{ code: '-100', message: queueMessage }], error: null }
      if (command === 'discover_electronicload_resources') return {
        resources: [{ ...identity, resource: freshDiscovery ? newCandidate : oldCandidate, product_supported: true }],
        probe_errors: freshDiscovery ? [] : [{ resource: probeResource, code: 'probe_failed' }],
      }
      if (command === 'remove_live_resource') {
        delete state.resources['load-1']
        delete state.identities['load-1']
        failRefresh = true
        return undefined
      }
      if (command === 'identify_and_save_electronicload_resource') {
        state.resources['load-1'] = 'ASRL4::INSTR'
        state.identities['load-1'] = identity
        if (failIdentifyRefresh) { failRefresh = true; failIdentifyRefresh = false }
        return undefined
      }
      if (command === 'set_tool_executable' || command === 'reset_tool_executable') {
        // Exercise both a changed executable and a reset resolving to the same path/version.
        if (mutation === 'change-path') state.tools = state.tools.map(tool => tool.tool_id === 'electronicload' ? { ...tool, path: 'replacement.exe' } : tool)
        failRefresh = true
        return undefined
      }
      if (failRefresh && command === (mutation === 'change-path' || mutation === 'reset' ? 'get_tool_status' : 'get_live_resources')) {
        throw new Error('Configuration refresh unavailable')
      }
      return existing(command, args)
    })
    render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
    await screen.findByRole('button', { name: 'Expand powers details' })
    tab('Setup')
    click('Live')
    const card = instance('load-1')
    fireEvent.click(card.getByRole('button', { name: 'Expand Auxiliary Setup' }))
    const average = () => card.getByRole<HTMLButtonElement>('button', { name: 'Average Status' })
    const auxiliary = () => within(card.getByRole('region', { name: 'Auxiliary Readback' }))
    const operation = (name: string) => card.getByRole<HTMLButtonElement>('button', { name })
    const readQueue = async (message: string) => {
      await waitFor(() => expect(operation('Read & Drain Errors').disabled).toBe(false))
      fireEvent.click(operation('Read & Drain Errors'))
      expect(await card.findByText(message)).toBeTruthy()
      await waitFor(() => expect(operation('Read & Drain Errors').disabled).toBe(false))
    }
    await waitFor(() => expect(average().disabled).toBe(false))
    fireEvent.click(average())
    expect(await auxiliary().findByText('2')).toBeTruthy()
    await waitFor(() => expect(average().disabled).toBe(false))
    await readQueue('previous queue evidence')
    const drainCount = calls().filter(([command]) => command === 'read_and_drain_errors').length
    vi.mocked(confirm).mockResolvedValueOnce(false)
    fireEvent.click(operation('Read & Drain Errors'))
    await waitFor(() => expect(operation('Read & Drain Errors').disabled).toBe(false))
    expect(calls().filter(([command]) => command === 'read_and_drain_errors')).toHaveLength(drainCount)
    expect(card.getByText('previous queue evidence')).toBeTruthy()

    if (mutation === 'clear' || mutation === 'identify') {
      fireEvent.click(card.getByRole('button', { name: mutation === 'clear' ? 'Clear Resource' : 'Save Resource' }))
    } else {
      fireEvent.click(operation('List Resources'))
      expect(await card.findByRole('option', { name: /OLDLOAD/ })).toBeTruthy()
      expect(await card.findByText(probeDiagnostic)).toBeTruthy()
      await waitFor(() => expect(operation('List Resources').disabled).toBe(false))
      tab('Tools')
      click('Expand electronicload details')
      // Cancelling the path picker is not a configuration mutation.
      vi.mocked(open).mockResolvedValueOnce(null)
      click('Change Path...')
      await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Change Path...' }).disabled).toBe(false))
      tab('Setup')
      expect(auxiliary().getByText('2')).toBeTruthy()
      expect(card.getByText('previous queue evidence')).toBeTruthy()
      expect(card.getByRole('option', { name: /OLDLOAD/ })).toBeTruthy()
      expect(card.getByText(probeDiagnostic)).toBeTruthy()
      tab('Tools')
      freshDiscovery = true
      if (mutation === 'refresh') {
        failRefresh = true
        click('Refresh')
      } else {
        if (mutation === 'change-path') vi.mocked(open).mockResolvedValueOnce('replacement.exe')
        click(mutation === 'change-path' ? 'Change Path...' : 'Remove Tool')
      }
    }
    expect((await screen.findAllByText(/Configuration refresh unavailable/)).length).toBeGreaterThan(0)
    tab('Setup')
    expect(auxiliary().queryByText('2')).toBeNull()
    expect(average().disabled).toBe(true)
    expect(operation('Read & Drain Errors').disabled).toBe(true)
    expect(card.queryByText('previous queue evidence')).toBeNull()
    if (executableMutation) {
      expect(card.getByText(/Electronic Load executable is not confirmed or unavailable/)).toBeTruthy()
      expect(card.queryByText('Save the Live Resource first.')).toBeNull()
      const before = calls().filter(([command]) => command === 'discover_electronicload_resources' || command === 'identify_and_save_electronicload_resource').length
      for (const name of ['List Resources', 'Save Resource']) {
        expect(operation(name).disabled).toBe(true)
        fireEvent.click(operation(name))
      }
      expect(calls().filter(([command]) => command === 'discover_electronicload_resources' || command === 'identify_and_save_electronicload_resource')).toHaveLength(before)
      expect(operation('Clear Resource').disabled).toBe(false)
      expect(card.queryByRole('combobox', { name: 'Discovered Resources' })).toBeNull()
      expect(card.queryByText(probeDiagnostic)).toBeNull()
      expect(card.getByRole<HTMLInputElement>('textbox', { name: 'Live Resource' }).disabled).toBe(false)
    }
    expect(card.getByRole<HTMLInputElement>('spinbutton', { name: 'Average count' }).value).toBe('4')
    tab('Workflow')
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Run Live' }).disabled).toBe(true)
    if (executableMutation) {
      click('Simulation')
      expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Run Simulation' }).disabled).toBe(true)
      click('Live')
    }

    failRefresh = false
    tab('Tools')
    click('Refresh')
    await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Refresh' }).disabled).toBe(false))
    tab('Setup')
    if (mutation === 'clear') {
      expect(average().disabled).toBe(true)
      fireEvent.change(card.getByRole('textbox', { name: 'Live Resource' }), { target: { value: 'ASRL4::INSTR' } })
      fireEvent.click(card.getByRole('button', { name: 'Save Resource' }))
    }
    await waitFor(() => expect(average().disabled).toBe(false))
    expect(auxiliary().queryByText('2')).toBeNull()
    fireEvent.click(average())
    expect(await auxiliary().findByText('2')).toBeTruthy()
    expect(card.queryByText('previous queue evidence')).toBeNull()
    expect(card.queryByText(/Electronic Load executable is not confirmed or unavailable/)).toBeNull()
    expect(card.queryByRole('combobox', { name: 'Discovered Resources' })).toBeNull()
    expect(card.queryByText(probeDiagnostic)).toBeNull()
    await waitFor(() => expect(operation('List Resources').disabled).toBe(false))
    fireEvent.click(operation('List Resources'))
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('discover_electronicload_resources'))
    await waitFor(() => expect(operation('List Resources').disabled).toBe(false))
    if (executableMutation) {
      expect(await card.findByRole('option', { name: /NEWLOAD/ })).toBeTruthy()
      expect(card.queryByRole('option', { name: /OLDLOAD/ })).toBeNull()
      expect(card.queryByText(probeDiagnostic)).toBeNull()
    }
    queueMessage = 'new queue evidence'
    await readQueue(queueMessage)
    // Same saved address/model still represents a newly confirmed target after Identify.
    fireEvent.click(operation('Save Resource'))
    await waitFor(() => expect(operation('Save Resource').disabled).toBe(false))
    expect(card.queryByText('new queue evidence')).toBeNull()
    queueMessage = 'reidentified queue evidence'
    await readQueue(queueMessage)
    click('Simulation')
    expect(card.queryByText(queueMessage)).toBeNull()
    let resolvePreflight!: (errors: string[]) => void
    const holdPreflight = () => {
      preflightReply = new Promise<string[]>(resolve => { resolvePreflight = resolve })
    }
    // Reset and Refresh use the recovered configuration only after Preflight replies.
    const verifyDelayedReply = mutation === 'reset' || mutation === 'refresh'
    if (verifyDelayedReply) holdPreflight()
    const beforeLive = preflightCalls()
    click('Live')
    expect(card.queryByText(queueMessage)).toBeNull()
    tab('Workflow')
    const runLive = () => screen.getByRole<HTMLButtonElement>('button', { name: 'Run Live' })
    if (verifyDelayedReply) {
      await waitFor(() => expect(preflightCalls()).toBeGreaterThan(beforeLive))
      expect(runLive().disabled).toBe(true)
      if (mutation === 'refresh') {
        await act(async () => resolvePreflight(['Electronic Load is unavailable']))
        expect(screen.getByText('Electronic Load is unavailable')).toBeTruthy()
        expect(runLive().disabled).toBe(true)

        click('Simulation')
        holdPreflight()
        const beforeRetry = preflightCalls()
        click('Live')
        await waitFor(() => expect(preflightCalls()).toBeGreaterThan(beforeRetry))
        expect(runLive().disabled).toBe(true)
      }
      await act(async () => resolvePreflight([]))
    }
    await waitFor(() => expect(runLive().disabled).toBe(false))
  }, 15000,
)

test('Electronic Load USB and ASRL discovery distinguishes empty results, failed probes, and partial success', async () => {
  state.tools.push(toolStatus('electronicload'))
  state.newDraft = { ...original, tool_instances: [{ id: 'load-1', tool: 'electronicload', setup: {} }] }
  const resource = 'USB0::0x1234::0x5678::LOAD1::INSTR'
  const asrl = 'ASRL4::INSTR'
  const unsupported = 'ASRL5::INSTR'
  const failedResource = 'USB0::0x1234::0x5678::<redacted>::INSTR'
  const probeError = { resource: failedResource, code: 'probe_failed' }
  const emptyDiscovery = { resources: [], probe_errors: [] }
  const skipped = { resource: 'ASRL6::INSTR', code: 'discovery_budget_exhausted' }
  const replies = [
    emptyDiscovery,
    { resources: [], probe_errors: [probeError] },
    { resources: [
      ...[resource, asrl].map(address => ({ resource: address, manufacturer: 'ITECH', model: 'IT8812C',
        model_id: 'itech-it8812c', product_supported: true })),
      { resource: unsupported, manufacturer: 'Other', model: 'Unknown', model_id: null, product_supported: false },
    ], probe_errors: [probeError] },
    { resources: [{ resource, manufacturer: 'ITECH', model: 'IT8812C', model_id: 'itech-it8812c', product_supported: true }],
      probe_errors: [probeError, skipped] },
    { resources: [], probe_errors: [skipped] },
    emptyDiscovery,
  ]
  let releaseDiscovery: (() => void) | undefined
  const existing = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'get_electronicload_capabilities') return loadCapabilities
    if (command === 'discover_electronicload_resources') {
      const reply = replies.shift()
      if (!reply) throw new Error('Unexpected discovery request')
      if (reply.resources.length > 0 && reply.probe_errors.some(error => error.code === skipped.code)) {
        await new Promise<void>(resolve => { releaseDiscovery = resolve })
      }
      return reply
    }
    return existing(command, args)
  })
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand powers details' })
  tab('Setup')
  click('Live')
  const card = instance('load-1')
  const backend = card.getByRole<HTMLSelectElement>('combobox', { name: 'VISA Backend' })
  expect(backend.disabled).toBe(true)
  expect(Array.from(backend.options, option => option.value)).toEqual(['system'])
  expect(card.getByText(/identification queries to USB and ASRL INSTR/)).toBeTruthy()
  expect(card.getByText(/Older executables scan USB only/)).toBeTruthy()
  expect(calls().filter(([command]) => command === 'discover_electronicload_resources')).toHaveLength(0)
  const scan = async () => {
    const button = card.getByRole<HTMLButtonElement>('button', { name: 'List Resources' })
    await waitFor(() => expect(button.disabled).toBe(false))
    fireEvent.click(button)
  }
  const noResources = 'No live resources found.'
  const diagnostic = `${failedResource} (probe_failed)`

  await scan()
  expect(await card.findByText(noResources)).toBeTruthy()
  expect(card.queryByText(/Device identification failed/)).toBeNull()

  await scan()
  expect(await card.findByText(`Device identification failed. ${diagnostic}`)).toBeTruthy()
  try {
    click('Switch language to 繁體中文')
    expect(card.getByText(`無法完成設備識別。 ${diagnostic}`)).toBeTruthy()
    expect(card.queryByText(/Device identification failed/)).toBeNull()
    expect(card.getByText(/舊版執行檔僅掃描 USB/)).toBeTruthy()
    click('切換語言為 English')
    expect(card.getByText(`Device identification failed. ${diagnostic}`)).toBeTruthy()
  } finally {
    localStorage.removeItem('orchestrator-tool.locale')
  }
  expect(card.queryByText(noResources)).toBeNull()
  expect(card.queryByRole('combobox', { name: 'Discovered Resources' })).toBeNull()

  await scan()
  expect(await card.findByText(diagnostic)).toBeTruthy()
  const candidates = await card.findByRole('combobox', { name: 'Discovered Resources' })
  expect(within(candidates).getByRole<HTMLOptionElement>('option', { name: /LOAD1/ }).value).toBe(resource)
  expect(within(candidates).getByRole<HTMLOptionElement>('option', { name: /ASRL4::INSTR/ }).value).toBe(asrl)
  expect(within(candidates).getByRole<HTMLOptionElement>('option', { name: /ASRL5::INSTR/ }).disabled).toBe(true)
  expect(within(candidates).queryByRole('option', { name: /redacted/ })).toBeNull()
  expect(card.queryByText(noResources)).toBeNull()
  expect(card.queryByText(/Device identification failed/)).toBeNull()

  await scan()
  await waitFor(() => expect(releaseDiscovery).toBeDefined())
  try {
    click('Switch language to 繁體中文')
    await act(async () => { releaseDiscovery?.() })
    expect(await card.findByText(/掃描尚未完成：已達掃描時間預算/)).toBeTruthy()
    expect(card.queryByText(/Scan incomplete: time budget exhausted/)).toBeNull()
    expect(card.getByRole<HTMLOptionElement>('option', { name: /LOAD1/ }).value).toBe(resource)
    expect(card.getByText(/discovery_budget_exhausted/)).toBeTruthy()
    click('切換語言為 English')
    expect(card.getByText(/Scan incomplete: time budget exhausted/)).toBeTruthy()
  } finally {
    localStorage.removeItem('orchestrator-tool.locale')
  }
  expect(card.getByRole<HTMLOptionElement>('option', { name: /LOAD1/ }).value).toBe(resource)
  expect(card.queryByText(noResources)).toBeNull()
  expect(card.getByText(/discovery_budget_exhausted/)).toBeTruthy()

  await scan()
  expect(await card.findByText(/Scan incomplete: time budget exhausted/)).toBeTruthy()
  expect(card.queryByText(noResources)).toBeNull()
  expect(card.queryByText(/Device identification failed/)).toBeNull()
  expect(card.queryByRole('combobox', { name: 'Discovered Resources' })).toBeNull()

  await scan()
  expect(await card.findByText(noResources)).toBeTruthy()
  expect(card.queryByText(/probe_failed/)).toBeNull()
  expect(card.queryByRole('combobox', { name: 'Discovered Resources' })).toBeNull()
}, 15000)

test('Electronic Load mode changes replace stale numeric bindings and expose the matching fields', async () => {
  let step: ToolActionStep = { type: 'tool-action', id: 'load-set', target: 'load-1', action: 'set-load',
    arguments: { mode: 'CC', range: 'low', rise_slew: 0.1, fall_slew: 0.1 },
    bindings: { current: { source: 'variable', variable: 'limit' } } }
  vi.mocked(invoke).mockResolvedValueOnce(loadCapabilities)
  const view = () => <I18nProvider initialLanguage="zh-TW"><ElectronicLoadActionEditor step={step}
    instances={[{ id: 'load-1', tool: 'electronicload', setup: {} }]}
    earlierSteps={[{ type: 'tool-action', id: 'previous-measure', target: 'load-1', action: 'measure', arguments: {} }]}
    earlierVariables={['limit']} backgrounds={[]}
    disabled={false} onChange={next => { step = next }} stepLabel={item => item.id}
    executionMode="simulate" executableKey="electronicload.exe" /></I18nProvider>
  const { rerender } = render(view())
  await screen.findByText(/低 0–6 A/)
  expect(screen.getByRole('combobox', { name: '量程' })).toBeTruthy()
  expect(screen.getByText(/上升斜率/)).toBeTruthy()
  for (const source of screen.getAllByRole<HTMLSelectElement>('combobox', { name: '資料來源' })) {
    const options = Array.from(source.options, option => option.value)
    expect(options).not.toContain('timestamp')
    expect(options).toEqual(expect.arrayContaining(['literal', 'variable', 'step-output', 'expression', 'elapsed-time']))
  }
  fireEvent.change(screen.getByDisplayValue('變數'), { target: { value: 'step-output' } })
  rerender(view())
  fireEvent.change(screen.getByRole('combobox', { name: '結果' }), { target: { value: '/current_a' } })
  rerender(view())
  expect(step.bindings?.current).toEqual({ source: 'step-output', step_id: 'previous-measure', pointer: '/current_a' })
  fireEvent.change(screen.getByDisplayValue('先前步驟結果'), { target: { value: 'expression' } })
  rerender(view())
  const operator = screen.getByRole<HTMLSelectElement>('combobox', { name: '運算子' })
  expect(Array.from(operator.options, option => option.value)).toEqual([
    'add', 'subtract', 'multiply', 'divide', 'round', 'floor', 'ceil', 'trunc',
  ])
  fireEvent.change(operator, { target: { value: 'multiply' } })
  rerender(view())
  expect(step.bindings?.current).toEqual({
    source: 'expression', left: { source: 'literal', value: 0 }, operator: 'multiply', right: { source: 'literal', value: 0 },
  })
  fireEvent.change(screen.getByRole('combobox', { name: '模式' }), { target: { value: 'CW' } })
  rerender(view())
  expect(step.arguments).toEqual({ mode: 'CW' })
  expect(step.bindings).toBeUndefined()
  expect(screen.getByText('功率 (W)')).toBeTruthy()
  expect(screen.queryByRole('combobox', { name: '量程' })).toBeNull()
  expect(screen.queryByText(/上升斜率/)).toBeNull()
})

test('Setup groups preserve settings through collapse and tabs, and reset on New Template', async () => {
  state.tools.push(toolStatus('serial'))
  const instances: ToolInstance[] = [backgroundMeter, { id: 'serial-1', tool: 'serial', setup: {
    transport: 'tcp', baud: 9600, data_bits: 7, parity: 'even', stop_bits: 2,
    flow_control: 'none', timeout_ms: 1000, connect_timeout_ms: 3000, io_timeout_ms: 2500,
  } }]
  state.newDraft = { ...original, tool_instances: instances, backgrounds: [
    { id: 'background-1', tool_instance_id: 'meters-1', live_monitor: true, limit_count: 10 },
  ] }
  state.loadedDraft = structuredClone(state.newDraft)
  render(<App />)
  await screen.findByRole('button', { name: 'Expand meters details' })
  tab('Setup')
  const groups = [['meters-1', 'Measurement Setup', 'Trigger Mode'], ['serial-1', 'Communication Setup', 'Transport']]
  for (const [id, title, field] of groups) {
    const card = instance(id)
    expect(card.getByRole('button', { name: 'Expand Background Streaming' }).getAttribute('aria-expanded')).toBe('false')
    expect(isInaccessible(card.getByLabelText('Enable Background Streaming'))).toBe(true)
    expect(card.getByRole('button', { name: 'Collapse Live Device' }).getAttribute('aria-expanded')).toBe('true')
    const resource = card.getByRole('textbox', { name: id === 'meters-1' ? 'Live Resource' : 'TCP Host' })
    fireEvent.change(resource, { target: { value: id === 'meters-1' ? 'USB::pending' : '127.0.0.1' } })
    fireEvent.click(card.getByRole('button', { name: 'Expand Background Streaming' }))
    fireEvent.click(card.getByRole('button', { name: 'Collapse Live Device' }))
    expect(isInaccessible(resource)).toBe(true)
    expect(card.getByRole('button', { name: `Collapse ${title}` }).getAttribute('aria-expanded')).toBe('true')
    fireEvent.click(card.getByRole('button', { name: `Collapse ${title}` }))
    expect(card.queryByRole('combobox', { name: field })).toBeNull()
    expect(isInaccessible(card.getByLabelText('Enable Background Streaming'))).toBe(false)
    expect(card.getByRole('button', { name: 'Expand Live Device' })).toBeTruthy()
    fireEvent.click(card.getByRole('button', { name: `Collapse ${id}` }))
  }
  tab('Tools'); tab('Setup')
  for (const [id, title] of groups) {
    fireEvent.click(instance(id).getByRole('button', { name: `Expand ${id}` }))
    const card = instance(id)
    expect(card.getByRole('button', { name: `Expand ${title}` }).getAttribute('aria-expanded')).toBe('false')
    expect(card.getByRole('button', { name: 'Collapse Background Streaming' }).getAttribute('aria-expanded')).toBe('true')
    fireEvent.click(card.getByRole('button', { name: 'Expand Live Device' }))
    expect((card.getByRole('textbox', { name: id === 'meters-1' ? 'Live Resource' : 'TCP Host' }) as HTMLInputElement).value)
      .toBe(id === 'meters-1' ? 'USB::pending' : '127.0.0.1')
    fireEvent.click(card.getByRole('button', { name: 'Collapse Live Device' }))
  }
  const saved = await savedDraft()
  expect(saved.tool_instances).toEqual(instances)
  expect(saved.backgrounds).toEqual(state.newDraft.backgrounds)
  const previous = instance('meters-1').getByRole('button', { name: 'Expand Measurement Setup' })
  click('New Template')
  await waitFor(() => expect(previous.isConnected).toBe(false))
  tab('Setup')
  for (const [id, title, field] of groups) {
    const card = instance(id)
    expect(card.getByRole('button', { name: 'Expand Background Streaming' }).getAttribute('aria-expanded')).toBe('false')
    expect(card.getByRole('button', { name: 'Collapse Live Device' }).getAttribute('aria-expanded')).toBe('true')
    expect(card.getByRole('button', { name: `Collapse ${title}` }).getAttribute('aria-expanded')).toBe('true')
    expect(card.getByRole('combobox', { name: field })).toBeTruthy()
    fireEvent.click(card.getByRole('button', { name: 'Expand Background Streaming' }))
    fireEvent.click(card.getByRole('button', { name: 'Collapse Live Device' }))
    fireEvent.click(card.getByRole('button', { name: `Collapse ${title}` }))
  }
})
function focusClick(control: HTMLElement) {
  fireEvent.pointerDown(control)
  act(() => control.focus()) // Native focus() dispatches blur/focusout before click, including relatedTarget.
  fireEvent.pointerUp(control)
  fireEvent.click(control)
}
async function mount() {
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand powers details' })
  tab('Setup')
  await waitFor(() => expect((screen.getByRole('button', { name: 'Add Tool Instance' }) as HTMLButtonElement).disabled).toBe(false))
  await waitFor(() => expect(calls().some(([command]) => command === 'get_scopes_capabilities')).toBe(true))
}

test('Error Queue uses the selected mode and saved address, and shows partial errors', async () => {
  state.newDraft = { ...original, tool_instances: [...original.tool_instances, backgroundMeter] }
  state.resources['powers-1'] = 'USB::SAVED'
  state.resources['scopes-1'] = 'USB::SCOPE'
  state.resources['meters-1'] = 'USB::METER'
  state.identities['scopes-1'] = { model_id: 'unsupported-scope', model: null, manufacturer: null, serial: null, identity: null }
  state.identities['meters-1'] = { model_id: 'unsupported-meter', model: null, manufacturer: null, serial: null, identity: null }
  let meterCliSupportsErrorQueue = false
  const existing = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'get_scopes_capabilities') {
      return { analog_channels: 4, check_error_supported: (args as { modelId?: string }).modelId !== 'unsupported-scope' }
    }
    if (command === 'check_meters_error_queue_support') {
      if ((args as { executionMode: string }).executionMode === 'live') throw 'Unsupported instrument model: unsupported-meter'
      if (!meterCliSupportsErrorQueue) throw 'Use a Meters CLI that supports read-errors'
      return undefined
    }
    if (command === 'read_and_drain_errors') {
      return (args as { executionMode: string }).executionMode === 'simulate'
        ? { status: 'queue_empty', entries: [], error: null }
        : { status: 'failed', entries: [{ code: '-113', message: 'Undefined header, channel 1' }], error: 'Connection lost' }
    }
    return existing(command, args)
  })
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand powers details' }, { timeout: 5000 })
  tab('Setup')
  const read = () => instance('powers-1').getByRole<HTMLButtonElement>('button', { name: 'Read & Drain Errors' })
  const meterRead = () => instance('meters-1').getByRole<HTMLButtonElement>('button', { name: 'Read & Drain Errors' })
  await instance('meters-1').findByText(/CLI that supports read-errors/)
  expect(meterRead().disabled).toBe(true)
  meterCliSupportsErrorQueue = true // The executable is replaced without changing its path or version.
  tab('Tools')
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Refresh' }).disabled).toBe(false))
  click('Refresh')
  tab('Setup')
  await waitFor(() => expect(meterRead().disabled).toBe(false))
  expect(invoke).not.toHaveBeenCalledWith('read_and_drain_errors', expect.anything())
  fireEvent.click(read())
  await instance('powers-1').findByText(/Queue Empty.*NO HARDWARE I\/O/)
  expect(confirm).not.toHaveBeenCalled()
  expect(invoke).toHaveBeenCalledWith('read_and_drain_errors', { toolId: 'powers', instanceId: 'powers-1', executionMode: 'simulate' })
  click('Live')
  await instance('meters-1').findByText(/Unsupported instrument model: unsupported-meter/)
  expect(meterRead().disabled).toBe(true)
  await instance('scopes-1').findByText(/does not support reading the Error Queue/)
  expect(instance('scopes-1').getByRole<HTMLButtonElement>('button', { name: 'Read & Drain Errors' }).disabled).toBe(true)
  fireEvent.change(instance('powers-1').getByRole('textbox', { name: 'Live Resource' }), { target: { value: 'USB::DRAFT' } })
  fireEvent.change(instance('powers-1').getByRole('combobox', { name: 'VISA Backend' }), { target: { value: '@py' } })
  expect(read().disabled).toBe(false)
  vi.mocked(confirm).mockResolvedValueOnce(false)
  fireEvent.click(read())
  await waitFor(() => expect(read().disabled).toBe(false))
  expect(vi.mocked(confirm).mock.calls.at(-1)![0]).toMatch(/USB::SAVED.*removes the returned entries/)
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'read_and_drain_errors')).toHaveLength(1)
  fireEvent.click(read())
  await instance('powers-1').findByText('Connection lost')
  expect(invoke).toHaveBeenCalledWith('read_and_drain_errors', { toolId: 'powers', instanceId: 'powers-1', executionMode: 'live' })
  expect(instance('powers-1').getByRole('cell', { name: '-113' })).toBeTruthy()
  expect(instance('powers-1').getByRole('cell', { name: 'Undefined header, channel 1' })).toBeTruthy()
  expect(instance('powers-1').getByRole('status').textContent).toBe('Queue Status Failed')
}, 15000)

test('Interaction panel and Step category follow Background binding and opt-in', async () => {
  state.newDraft = { ...original, tool_instances: [{ ...backgroundMeter, setup: { ...backgroundMeter.setup, trigger_mode: 'software' } }], backgrounds: [],
    workflow: { interaction: { enabled: false, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } }, steps: [] } }
  render(<App />)
  await screen.findByRole('button', { name: 'Expand meters details' })
  tab('Workflow')
  const categories = () => within(screen.getByRole('region', { name: 'Step categories' }))
  const interactionCategory = () => categories().getByRole('button', { name: 'FG/BG Interaction' }) as HTMLButtonElement
  const bgCategory = () => categories().getByRole('button', { name: 'Background Workflow' }) as HTMLButtonElement
  const unavailable = () => categories().getByRole('button', { name: /Unavailable categories \(\d+\)/ })
  expect(unavailable().getAttribute('aria-expanded')).toBe('false')
  expect(categories().queryByRole('button', { name: 'FG/BG Interaction' })).toBeNull()
  fireEvent.click(unavailable())
  expect(interactionCategory().disabled).toBe(true)
  expect(bgCategory().disabled).toBe(true)
  const panelButton = screen.getByRole('button', { name: 'Expand FG/BG Interaction' }) as HTMLButtonElement
  expect(panelButton.disabled).toBe(true)
  expect(bgCategory().compareDocumentPosition(interactionCategory()) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  expect(screen.getByRole('button', { name: 'Chart Options' }).compareDocumentPosition(panelButton)
    & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()

  tab('Setup')
  fireEvent.click(instance('meters-1').getByRole('button', { name: 'Expand Background Streaming' }))
  fireEvent.click(instance('meters-1').getByLabelText('Enable Background Streaming'))
  tab('Workflow')
  expect(bgCategory().disabled).toBe(false)
  expect(interactionCategory().disabled).toBe(true)
  click('Expand FG/BG Interaction')
  fireEvent.click(screen.getByLabelText('Enable FG/BG Interaction'))
  expect(interactionCategory().disabled).toBe(false)
  fireEvent.click(categories().getByRole('button', { name: 'BG Command' }))
  expect((screen.getByRole('button', { name: 'Add Step' }) as HTMLButtonElement).disabled).toBe(false)

  fireEvent.click(screen.getByLabelText('Enable FG/BG Interaction'))
  expect(interactionCategory().disabled).toBe(true)
  expect((screen.getByRole('button', { name: 'Add Step' }) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.click(screen.getByLabelText('Enable FG/BG Interaction'))
  fireEvent.change(screen.getByLabelText('Max Active Command Status'), { target: { value: '12' } })
  tab('Setup')
  fireEvent.click(instance('meters-1').getByLabelText('Enable Background Streaming'))
  tab('Workflow')
  expect(bgCategory().disabled).toBe(true)
  expect(interactionCategory().disabled).toBe(true)
  expect((screen.getByRole('button', { name: 'Expand FG/BG Interaction' }) as HTMLButtonElement).disabled).toBe(true)
  const saved = await savedDraft()
  expect(saved.workflow.interaction).toEqual({ enabled: false, max_active_command_status: 12, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } })
})

test('Workflow saves interaction settings and command/result references through the editor', async () => {
  state.newDraft = { ...original, tool_instances: [{ ...backgroundMeter, setup: { ...backgroundMeter.setup, trigger_mode: 'software' } }],
    backgrounds: [{ id: 'background-1', tool_instance_id: 'meters-1', live_monitor: false, limit_count: 1, command_trigger: true }],
    workflow: { interaction: { enabled: false, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } }, steps: [] } }
  render(<App />)
  await screen.findByRole('button', { name: 'Expand meters details' })
  tab('Workflow')
  click('Expand FG/BG Interaction')
  fireEvent.click(screen.getByLabelText('Enable FG/BG Interaction'))
  fireEvent.change(screen.getByLabelText('Max Active Command Status'), { target: { value: '12' } })
  click('BG Command')
  click('Add Step')
  fireEvent.click(screen.getByLabelText('Wait for Completion'))
  click('Get Command Result')
  click('Add Step')
  const source = screen.getByLabelText('Source BG Command Step') as HTMLSelectElement
  expect(source.options.length).toBe(2)
  fireEvent.change(source, { target: { value: source.options[1].value } })
  const saved = await savedDraft()
  expect(saved.workflow.interaction).toEqual({ enabled: true, max_active_command_status: 12, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } })
  const [command, get] = saved.workflow.steps
  expect(command.operation).toEqual({ kind: 'command', command: 'software-trigger', wait_for_completion: true })
  expect(get.operation).toEqual({ kind: 'get-command-result', source_step: command.id })
})

test('Serial command drafts survive Step selection and stay out of saved/replaced Templates', async () => {
  state.tools.push(toolStatus('serial'))
  state.newDraft = structuredClone(serialBackgroundDraft)
  render(<App />)
  await screen.findByRole('button', { name: 'Expand serial details' })
  tab('Workflow')
  click('Step 1: BG Command, send')
  fireEvent.change(screen.getByLabelText('TX Data'), { target: { value: 'STOP' } })
  fireEvent.change(screen.getByLabelText('Command'), { target: { value: 'serial-send-file' } })
  fireEvent.change(screen.getByLabelText('Absolute File Path (Worker-local)'), { target: { value: '/tmp/payload.bin' } })
  click('Step 2: Wait, other')
  click('Step 1: BG Command, send')
  expect((screen.getByLabelText('Absolute File Path (Worker-local)') as HTMLInputElement).value).toBe('/tmp/payload.bin')
  fireEvent.change(screen.getByLabelText('Command'), { target: { value: 'serial-send' } })
  expect((screen.getByLabelText('TX Data') as HTMLInputElement).value).toBe('STOP')
  fireEvent.change(screen.getByLabelText('Command'), { target: { value: 'serial-send-file' } })
  const expected = structuredClone(serialBackgroundDraft)
  expected.workflow.steps[0] = { type: 'bg-interaction', id: 'send', background_id: 'serial-bg', timeout_ms: null, operation: { kind: 'command',
    command: 'serial-send-file', wait_for_completion: true, arguments: { path: '/tmp/payload.bin' } } }
  expect(await savedDraft()).toEqual(expected)

  state.newDraft = expected
  state.loadedDraft = expected
  for (const action of ['New Template', 'Open Template']) {
    const previous = screen.getByLabelText('Absolute File Path (Worker-local)')
    click(action)
    await waitFor(() => expect(previous.isConnected).toBe(false))
    click('Step 1: BG Command, send')
    fireEvent.change(screen.getByLabelText('Command'), { target: { value: 'serial-send' } })
    expect((screen.getByLabelText('TX Data') as HTMLInputElement).value).toBe('')
    fireEvent.change(screen.getByLabelText('TX Data'), { target: { value: 'session-only' } })
    fireEvent.change(screen.getByLabelText('Command'), { target: { value: 'serial-send-file' } })
  }
})

test('Serial timeout controls and Assert String literals persist through Workflow save/open', async () => {
  state.tools.push(toolStatus('serial'))
  const serial: ToolInstance = { id: 'serial-1', tool: 'serial', setup: {
    transport: 'serial', baud: 115200, data_bits: 8, parity: 'none', stop_bits: 1,
    flow_control: 'none', timeout_ms: 1000,
  } }
  state.newDraft = { name: 'Serial timeout editor', tool_instances: [serial],
    workflow: { interaction: { enabled: false, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } }, steps: [
      { type: 'tool-action', id: 'query-1', target: 'serial-1', action: 'query',
        arguments: { tx_format: 'text', tx_value: 'REA', delimiter_format: 'hex',
          delimiter_value: '0D0A', max_bytes: 32 } },
      { type: 'tool-action', id: 'receive-1', target: 'serial-1', action: 'receive',
        arguments: { max_bytes: 32 } },
      { type: 'assert', id: 'assert-1',
        left: { source: 'literal', value: 0 }, operator: 'equal',
        right: { source: 'literal', value: 0 }, message: 'RX mismatch' },
    ] } }
  render(<App />)
  await screen.findByRole('button', { name: 'Expand serial details' })
  tab('Workflow')
  click('Step 1: Serial Query, query-1')
  expect((screen.getByRole('combobox', { name: 'Receive Mode' }) as HTMLSelectElement).value).toBe('delimiter')
  expect(screen.getByText('Reads until the delimiter appears; the returned data includes the delimiter.')).toBeTruthy()
  const queryFlag = screen.getByRole('checkbox', { name: 'Fail on Read Timeout' }) as HTMLInputElement
  expect(queryFlag.checked).toBe(false)
  const properties = within(screen.getByRole('region', { name: 'Properties' }))
  const results = () => within(properties.getByRole('group', { name: 'Common result fields' }))
  expect(results().queryByText('/rx_hex')).toBeNull()
  expect(results().getByText('RX Data (Hex String)')).toBeTruthy()
  expect(results().getByText('RX Length (Bytes)')).toBeTruthy()
  expect(results().getByText('RX Read Timed Out')).toBeTruthy()
  expect(results().getByText('Serial Read Status')).toBeTruthy()
  expect(results().getByText('Partial RX Hex')).toBeTruthy()
  expect(results().getByText('Partial RX Bytes')).toBeTruthy()
  expect(results().queryByText('RX Text (UTF-8)')).toBeNull()
  expect(results().queryByText('Partial RX Text (UTF-8)')).toBeNull()
  fireEvent.click(queryFlag)
  expect(queryFlag.checked).toBe(true)
  expect(results().getByText('RX Data (Hex String)')).toBeTruthy()
  expect(results().queryByText('Partial RX Hex')).toBeNull()
  expect(results().queryByText('Partial RX Bytes')).toBeNull()
  click('Step 2: Serial Receive, receive-1')
  const receiveMode = screen.getByRole('combobox', { name: 'Receive Mode' }) as HTMLSelectElement
  expect(receiveMode.value).toBe('single')
  expect(screen.getByText('Performs one underlying read; a successful return completes the Step without filling Max RX Bytes.')).toBeTruthy()
  expect((screen.getByRole('checkbox', { name: 'Fail on Read Timeout' }) as HTMLInputElement).checked).toBe(false)
  fireEvent.change(receiveMode, { target: { value: 'fixed' } })
  const expectedBytes = screen.getByRole('spinbutton', { name: 'Expected RX Bytes' }) as HTMLInputElement
  expect(expectedBytes.value).toBe('')
  fireEvent.change(expectedBytes, { target: { value: '8' } })
  expect(results().queryByText('RX Text (UTF-8)')).toBeNull()
  expect(results().queryByText('Partial RX Text (UTF-8)')).toBeNull()
  fireEvent.click(screen.getByRole('checkbox', { name: 'Enable RX Text (UTF-8)' }))
  expect(results().getByText('RX Text (UTF-8)')).toBeTruthy()
  expect(results().getByText('Partial RX Text (UTF-8)')).toBeTruthy()
  fireEvent.change(receiveMode, { target: { value: 'idle' } })
  const gap = screen.getByRole('spinbutton', { name: 'Idle Gap (ms)' }) as HTMLInputElement
  expect(gap.value).toBe('')
  fireEvent.change(gap, { target: { value: '20' } })
  fireEvent.change(receiveMode, { target: { value: 'fixed' } })
  expect((screen.getByRole('spinbutton', { name: 'Expected RX Bytes' }) as HTMLInputElement).value).toBe('8')

  click('Step 3: Assert, assert-1')
  const left = within(screen.getByRole('group', { name: /Left/ }))
  const right = within(screen.getByRole('group', { name: /Right/ }))
  fireEvent.change(right.getByRole('combobox', { name: 'Value Type' }), { target: { value: 'string' } })
  fireEvent.change(right.getByRole('textbox', { name: 'Value' }), { target: { value: '524541' } })
  fireEvent.change(left.getByRole('combobox', { name: 'Value Type' }), { target: { value: 'string' } })
  fireEvent.change(left.getByRole('textbox', { name: 'Value' }), { target: { value: 'temporary' } })
  fireEvent.change(left.getByRole('combobox', { name: 'Left Source' }), { target: { value: 'step-output' } })
  fireEvent.change(left.getByRole('combobox', { name: 'Result' }), { target: { value: '/partial_rx_hex' } })
  expect((right.getByRole('textbox', { name: 'Value' }) as HTMLInputElement).value).toBe('524541')

  const saved = await savedDraft()
  const [query, receive, assertion] = saved.workflow.steps
  expect(query.arguments.fail_on_read_timeout).toBe(true)
  expect(receive.arguments.fail_on_read_timeout).toBeUndefined()
  expect(receive.arguments.receive_mode).toBe('fixed')
  expect(receive.arguments.expected_bytes).toBe(8)
  expect(receive.arguments.idle_gap_ms).toBe(20)
  expect(receive.arguments.enable_rx_text).toBe(true)
  expect(assertion.left).toEqual({ source: 'step-output', step_id: 'query-1', pointer: '/partial_rx_hex' })
  expect(assertion.right).toEqual({ source: 'literal', value: '524541' })

  state.loadedDraft = saved
  click('Open Template')
  await screen.findByText('Template loaded.')
  click('Step 1: Serial Query, query-1')
  expect((screen.getByRole('checkbox', { name: 'Fail on Read Timeout' }) as HTMLInputElement).checked).toBe(true)
  click('Step 2: Serial Receive, receive-1')
  expect((screen.getByRole('combobox', { name: 'Receive Mode' }) as HTMLSelectElement).value).toBe('fixed')
  expect((screen.getByRole('spinbutton', { name: 'Expected RX Bytes' }) as HTMLInputElement).value).toBe('8')
  expect((screen.getByRole('checkbox', { name: 'Enable RX Text (UTF-8)' }) as HTMLInputElement).checked).toBe(true)
  const reloadedProperties = within(screen.getByRole('region', { name: 'Properties' }))
  expect(within(reloadedProperties.getByRole('group', { name: 'Common result fields' })).getByText('RX Text (UTF-8)')).toBeTruthy()
  expect(within(reloadedProperties.getByRole('group', { name: 'Common result fields' })).getByText('Partial RX Text (UTF-8)')).toBeTruthy()
  click('Step 3: Assert, assert-1')
  const reloadedLeft = within(screen.getByRole('group', { name: /Left/ }))
  const reloadedRight = within(screen.getByRole('group', { name: /Right/ }))
  expect((reloadedLeft.getByRole('combobox', { name: 'Result' }) as HTMLSelectElement).value).toBe('/partial_rx_hex')
  expect((reloadedRight.getByRole('textbox', { name: 'Value' }) as HTMLInputElement).value).toBe('524541')
})

test('opening a nested BG Send File Template displays the shared nonblocking file warning', async () => {
  const file = { type: 'bg-interaction', id: 'file', background_id: 'serial-bg', timeout_ms: null,
    operation: { kind: 'command', command: 'serial-send-file', wait_for_completion: true,
      arguments: { path: '/tmp/missing-bg-payload.bin' } } } as const
  state.loadedDraft = { ...structuredClone(serialBackgroundDraft), workflow: {
    ...serialBackgroundDraft.workflow, steps: [
      { type: 'for', id: 'loop', variable: 'i', range: { start: '0', stop: '1', step: '1' }, steps: [file] },
    ],
  } }
  const fileError = 'Step file: /tmp/missing-bg-payload.bin: No such file or directory'
  const nativeInvoke = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) => command === 'check_serial_send_files'
    ? [fileError] : nativeInvoke(command, args))
  render(<App />)
  await screen.findByRole('button', { name: 'Expand meters details' })
  tab('Workflow')
  click('Open Template')
  await screen.findByText(text => text.includes(fileError))
  expect(invoke).toHaveBeenCalledWith('check_serial_send_files', { templateJson: JSON.stringify(state.loadedDraft) })
  expect(await savedDraft()).toEqual(state.loadedDraft)
})

test.each(['simulate', 'live'] as const)('Meters overflow warning follows Allow Risk and known capacity in %s', async executionMode => {
  const capabilities = { model: 'Test Meter', trigger_modes: ['software', 'immediate-custom'], limits: {
    sample_count: { max: 1_000_000 }, buffer_drain_size: { max: 10_000 }, trigger_count: { max: 1_000_000 },
  }, reading_memory_limit: 10_000, measurements: [] }
  let resolveCapabilities!: (value: typeof capabilities) => void
  vi.mocked(invoke).mockReturnValueOnce(new Promise(resolve => { resolveCapabilities = resolve }))
  let value: ToolInstance[] = [{ ...backgroundMeter,
    setup: { ...backgroundMeter.setup, sample_count: 5_000, buffer_drain_size: 100, allow_buffer_overflow_risk: false } }]
  const steps: WorkflowStep[] = []
  let limit: number | null = 1
  const onChange = vi.fn((next: ToolInstance[]) => { value = next })
  const view = () => <ToolSetupEditor value={value} steps={steps} onChange={onChange} disabled={false}
    backgrounds={[{ id: 'background-1', tool_instance_id: 'meters-1', live_monitor: false, limit_count: limit }]}
    configuredToolTypes={['meters']}
    resourceIdentities={executionMode === 'live' ? { 'meters-1': { model: 'Test Meter' } } : {}}
    executionMode={executionMode}
    metersExecutableKey="meters.exe" powersExecutableKey="" scopesExecutableKey=""
    renderResource={() => null} renderPowersDeviceStatus={() => null} />
  const { rerender } = render(view())
  const warning = () => {
    const status = screen.getByRole('status')
    expect(within(status).getByText('High Buffer Overflow Risk Accepted')).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()
    return within(status)
  }
  const toggleRisk = (enabled: boolean) => {
    const before = structuredClone(value)
    const edits = onChange.mock.calls.length
    fireEvent.click(screen.getByRole('checkbox', { name: 'Allow Buffer Overflow Risk' }))
    expect(onChange).toHaveBeenCalledTimes(edits + 1)
    expect(value).toEqual([{ ...before[0], setup: { ...before[0].setup, allow_buffer_overflow_risk: enabled } }])
    rerender(view())
  }

  expect(screen.queryByRole('status')).toBeNull()
  expect(onChange).not.toHaveBeenCalled()
  toggleRisk(true)
  expect(warning().queryByText(/planned \/ .* capacity/)).toBeNull() // Capabilities are still pending.
  await act(async () => { resolveCapabilities(capabilities) })
  await screen.findByText(/Test Meter · Memory 10,000/)
  expect(warning().queryByText(/planned \/ .* capacity/)).toBeNull() // 5,000 is below capacity.
  toggleRisk(false)
  expect(screen.queryByRole('status')).toBeNull()
  expect(screen.queryByRole('alert')).toBeNull()
  toggleRisk(true)
  warning()

  limit = 4
  rerender(view())
  expect(warning().getByText(/20,000 planned \/ 10,000 capacity/)).toBeTruthy()
  toggleRisk(false)
  expect(screen.queryByRole('status')).toBeNull()
  const blocking = within(screen.getByRole('alert'))
  expect(blocking.getByText('Reading memory exceeded')).toBeTruthy()
  expect(blocking.getByText('20,000 planned / 10,000 capacity.')).toBeTruthy()
  expect(blocking.getByText(/Enable “Allow Buffer Overflow Risk” to proceed/)).toBeTruthy()
  toggleRisk(true)
  expect(warning().getByText(/20,000 planned \/ 10,000 capacity/)).toBeTruthy()

  limit = null
  rerender(view())
  expect(warning().queryByText(/planned \/ .* capacity/)).toBeNull()
  expect(onChange).toHaveBeenCalledTimes(5) // Only explicit checkbox changes edit Setup.
  for (const allowRisk of [false, true]) {
    value = [{ ...backgroundMeter, setup: { ...backgroundMeter.setup, trigger_mode: 'software', allow_buffer_overflow_risk: allowRisk } }]
    rerender(view())
    expect(screen.queryByRole('status')).toBeNull() // Single hides even a stored Custom acknowledgement.
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.queryByRole('checkbox', { name: 'Allow Buffer Overflow Risk' })).toBeNull()
  }
  expect(onChange).toHaveBeenCalledTimes(5)
  expect(calls().filter(([command]) => command === 'get_meters_capabilities')).toEqual([['get_meters_capabilities',
    executionMode === 'live' ? { model: 'Test Meter', executionMode } : { executionMode }]])
})

test('Meters role controls six Background modes without deleting existing steps', async () => {
  vi.mocked(invoke).mockResolvedValue({ model: '34461A', trigger_modes: ['software', 'immediate', 'external', 'software-custom', 'immediate-custom', 'external-custom'],
    limits: { sample_count: { max: 1000000 }, buffer_drain_size: { max: 10000 }, trigger_count: { max: 1000000 } },
    reading_memory_limit: 10000, measurements: [] })
  let instances: ToolInstance[] = [{ ...backgroundMeter, setup: { ...backgroundMeter.setup, trigger_mode: 'software' } }]
  let backgrounds: BackgroundConfig[] = []
  const steps: WorkflowStep[] = [{ type: 'tool-action', id: 'measure', target: 'meters-1', action: 'measure', arguments: {} }]
  const originalSteps = structuredClone(steps)
  const view = () => <ToolSetupEditor value={instances} steps={steps} backgrounds={backgrounds}
    onChange={value => { instances = value }} onBackgroundsChange={value => { backgrounds = value }} disabled={false}
    configuredToolTypes={['meters']} resourceIdentities={{}} executionMode="simulate" metersExecutableKey="meters"
    powersExecutableKey="" scopesExecutableKey="" renderResource={() => null} renderPowersDeviceStatus={() => null} />
  const { rerender } = render(view())
  const modes = () => screen.getByLabelText('Trigger Mode') as HTMLSelectElement
  await waitFor(() => expect(modes().options[0].disabled).toBe(false))
  expect([...modes().options].map(option => option.textContent)).toEqual(['Single'])
  fireEvent.click(screen.getByRole('button', { name: 'Expand Background Streaming' }))
  fireEvent.click(screen.getByLabelText('Enable Background Streaming'))
  rerender(view())
  expect(modes().options.length).toBe(6)
  expect(backgrounds[0]).toMatchObject({ limit_count: 1000, timer_interval_ms: 1000 })
  expect(screen.getByLabelText('Max Samples')).toBeTruthy()
  expect(screen.getByText(/still has Foreground actions/)).toBeTruthy()
  fireEvent.change(screen.getByLabelText('Timer Interval (ms)'), { target: { value: '250' } })
  rerender(view())
  fireEvent.change(modes(), { target: { value: 'software-custom' } })
  rerender(view())
  expect(backgrounds[0].timer_interval_ms).toBe(250)
  expect(screen.getByLabelText('Trigger Count')).toBeTruthy()
  expect(screen.getByLabelText('Sample Count')).toBeTruthy()
  fireEvent.change(modes(), { target: { value: 'external' } })
  rerender(view())
  expect(backgrounds[0].timer_interval_ms).toBeUndefined()
  expect(screen.queryByLabelText('Timer Interval (ms)')).toBeNull()
  fireEvent.change(screen.getByLabelText('Hardware Trigger Slope'), { target: { value: 'neg' } })
  rerender(view())
  fireEvent.change(screen.getByLabelText('Hardware Trigger Delay (s)'), { target: { value: '0.25' } })
  rerender(view())
  expect(instances[0].setup).toMatchObject({ hw_trigger_slope: 'neg', hw_trigger_delay_s: 0.25 })
  fireEvent.click(screen.getByLabelText('Enable Background Streaming'))
  rerender(view())
  expect(screen.getByText(/Foreground Meters requires Single/)).toBeTruthy()
  fireEvent.change(modes(), { target: { value: 'software' } })
  rerender(view())
  expect(modes().value).toBe('software')
  expect(backgrounds).toEqual([])
  expect(steps).toEqual(originalSteps)
})

test('loading a Template with Background Charts and accepted overflow risk preserves setup and X axis on save', async () => {
  const panel = addBackgroundChartPanel([], 'background-1')[0]
  panel.source!.x_axis = 'timestamp'
  state.loadedDraft = { ...empty, tool_instances: [{ ...backgroundMeter,
    setup: { ...backgroundMeter.setup, allow_buffer_overflow_risk: true } }], backgrounds: [{ id: 'background-1', tool_instance_id: 'meters-1',
    live_monitor: true, limit_count: 10 }], output_views: { charts: [chartPanelToSavedChart(panel)] } }
  await mount()
  click('Open Template')
  await screen.findByText('Template loaded.')
  expect(instance('meters-1').getByText('High Buffer Overflow Risk Accepted')).toBeTruthy()
  const saved = await savedDraft()
  expect(saved).toEqual(state.loadedDraft)
})
const summaryCounts = () => Array.from(screen.getByRole('region', { name: 'Tool Instance Summary' })
  .querySelectorAll('dl > div')).map(node => [node.querySelector('dt')!.textContent, node.querySelector('dd')!.textContent])

test('Setup preserves independent groups, local drafts and protection data through edits and tab/instance toggles', async () => {
  await mount()
  const power = instance('powers-1')
  const scope = instance('scopes-1')
  expect(power.getByRole('button', { name: 'Expand Protection Setup' }).textContent).toBe('+')
  expect(power.queryByRole('heading', { name: 'Device' })).toBeNull()
  expect(power.queryByRole('heading', { name: 'Device Status' })).toBeNull()
  expect(power.queryByRole('button', { name: 'Refresh Status' })).toBeNull()
  expect(power.queryByRole('region', { name: 'Protection Summary' })).toBeNull()
  expect(power.queryByRole('button', { name: 'Clear Protection...' })).toBeNull()
  expect(power.queryByRole('table')).toBeNull()
  expect((power.getByRole('button', { name: 'Remove Tool Instance' }) as HTMLButtonElement).disabled).toBe(false)
  expect(scope.queryByRole('spinbutton', { name: 'Average Count' })).toBeNull()
  expect(scope.queryByRole('combobox', { name: 'Channel 4 Waveform Invert' })).toBeNull()
  expect(scope.getByRole('textbox', { name: 'Live Resource' })).toBeTruthy()
  const beforeToggle = calls().length
  fireEvent.click(power.getByRole('button', { name: 'Expand Protection Setup' }))
  expect((power.getByRole('checkbox', { name: 'Use Protection Setup' }) as HTMLInputElement).checked).toBe(true)
  expect(power.getByRole('region', { name: 'Protection Summary' })).toBeTruthy()
  expect(power.getByRole('textbox', { name: 'Live Resource' })).toBeTruthy()
  expect(power.getByRole('button', { name: 'Clear Protection...' })).toBeTruthy()
  const ocp = power.getByRole('combobox', { name: 'Channel 1 OCP' }) as HTMLSelectElement
  expect(ocp.value).toBe('on')
  fireEvent.click(power.getByRole('button', { name: 'Collapse Protection Setup' }))
  expect(power.queryByRole('button', { name: 'Refresh Status' })).toBeNull()
  expect(power.queryByRole('combobox', { name: 'Channel 1 OCP' })).toBeNull()
  expect(power.getByRole('textbox', { name: 'Live Resource' })).toBeTruthy()
  fireEvent.click(power.getByRole('button', { name: 'Expand Protection Setup' }))
  expect(power.getByRole('combobox', { name: 'Channel 1 OCP' })).toBe(ocp)
  expect(ocp.value).toBe('on')
  fireEvent.click(scope.getByRole('button', { name: 'Expand Acquisition Setup' }))
  expect(scope.getByRole('button', { name: 'Expand Channel Configuration' }).getAttribute('aria-expanded')).toBe('false')
  const count = scope.getByRole('spinbutton', { name: 'Average Count' }) as HTMLInputElement
  fireEvent.change(count, { target: { value: '1' } }) // An incomplete count remains a local draft.
  fireEvent.click(scope.getByRole('button', { name: 'Collapse Acquisition Setup' }))
  fireEvent.click(scope.getByRole('button', { name: 'Expand Channel Configuration' }))
  expect((scope.getByRole('combobox', { name: 'Channel 4 Waveform Invert' }) as HTMLSelectElement).disabled).toBe(true)
  fireEvent.click(scope.getByRole('button', { name: 'Collapse scopes-1' }))
  fireEvent.click(power.getByRole('button', { name: 'Collapse powers-1' }))
  tab('Tools')
  tab('Setup')
  fireEvent.click(instance('powers-1').getByRole('button', { name: 'Expand powers-1' }))
  fireEvent.click(instance('scopes-1').getByRole('button', { name: 'Expand scopes-1' }))
  expect(instance('powers-1').getByRole('button', { name: 'Collapse Protection Setup' })).toBeTruthy()
  expect(instance('scopes-1').getByRole('button', { name: 'Collapse Channel Configuration' })).toBeTruthy()
  fireEvent.click(instance('scopes-1').getByRole('button', { name: 'Expand Acquisition Setup' }))
  expect(instance('scopes-1').getByRole('spinbutton', { name: 'Average Count' })).toBe(count)
  expect(count.value).toBe('1')
  expect(calls().slice(beforeToggle)).toEqual([])
  fireEvent.change(instance('powers-1').getByRole('textbox', { name: /Display Name \(optional\)/ }), { target: { value: 'Bench power' } })
  expect(instance('powers-1').getByRole('button', { name: 'Collapse Protection Setup' })).toBeTruthy()
  expect(await savedDraft()).toEqual({ ...original, tool_instances: original.tool_instances.map(item =>
    item.id === 'powers-1' ? { ...item, display_name: 'Bench power' } : item) })
})

test.each(['Acquisition Setup', 'Tools tab'])('Average Count preserves an incomplete draft across %s and accepts a completed value', async target => {
  await mount()
  click('Expand Acquisition Setup')
  const count = screen.getByRole('spinbutton', { name: 'Average Count' }) as HTMLInputElement
  act(() => count.focus())
  fireEvent.change(count, { target: { value: '1' } })
  const control = target === 'Tools tab'
    ? screen.getByRole('tab', { name: 'Tools' })
    : screen.getByRole('button', { name: 'Collapse Acquisition Setup' })
  const events: string[] = []
  count.addEventListener('blur', () => events.push('blur'), { once: true })
  control.addEventListener('click', () => events.push('click'), { once: true })
  focusClick(control)
  expect(events).toEqual(['blur', 'click'])
  expect(screen.queryByRole('spinbutton', { name: 'Average Count' })).toBeNull()
  if (target === 'Tools tab') tab('Setup')
  else click('Expand Acquisition Setup')
  expect(count.value).toBe('1')
  expect(await savedDraft()).toEqual(original)
  act(() => count.focus())
  fireEvent.change(count, { target: { value: '64' } })
  act(() => count.blur())
  expect(count.value).toBe('64')
  const saved = await savedDraft()
  expect(saved.tool_instances[1].setup.acquisition).toEqual({ acquisition_type: 'average', average_count: 64 })
})

test('Average Count ordinary blur still restores the accepted value and Acquisition Type changes clear the draft', async () => {
  await mount()
  click('Expand Acquisition Setup')
  const count = screen.getByRole('spinbutton', { name: 'Average Count' }) as HTMLInputElement
  const type = screen.getByRole('combobox', { name: 'Acquisition Type' })
  for (const next of [type, null]) {
    act(() => count.focus())
    fireEvent.change(count, { target: { value: '1' } })
    act(() => { if (next) next.focus(); else count.blur() })
    expect(count.value).toBe('16')
  }
  act(() => count.focus())
  fireEvent.change(count, { target: { value: '1' } })
  act(() => type.focus())
  fireEvent.change(type, { target: { value: 'normal' } })
  expect(count.disabled).toBe(true)
  expect(count.value).toBe('')
  fireEvent.change(type, { target: { value: 'average' } })
  expect(count.disabled).toBe(false)
  expect(count.value).toBe('')
  expect((await savedDraft()).tool_instances[1].setup.acquisition).toEqual({ acquisition_type: 'average' })
})

test.each(['New Template', 'Open Template'])('%s resets a preserved Average Count draft even with the same instance ID', async action => {
  await mount()
  click('Expand Acquisition Setup')
  const count = screen.getByRole('spinbutton', { name: 'Average Count' }) as HTMLInputElement
  act(() => count.focus())
  fireEvent.change(count, { target: { value: '1' } })
  focusClick(screen.getByRole('button', { name: 'Collapse Acquisition Setup' }))
  expect(count.value).toBe('1')
  click(action)
  await waitFor(() => expect(count.isConnected).toBe(false))
  click('Expand Acquisition Setup')
  expect((screen.getByRole('spinbutton', { name: 'Average Count' }) as HTMLInputElement).value).toBe('16')
  expect(await savedDraft()).toEqual(original)
})

test('summary follows Template instances and add/remove; replacement resets even matching IDs without clearing Template data', async () => {
  state.tools = state.tools.filter(tool => tool.tool_id !== 'wavegen')
  await mount()
  expect(summaryCounts()).toEqual([['Powers', '1'], ['Scopes', '1'], ['Wavegen', '1']])
  fireEvent.change(screen.getByRole('combobox', { name: 'Tool type' }), { target: { value: 'powers' } })
  click('Add Tool Instance')
  expect(summaryCounts()).toEqual([['Powers', '2'], ['Scopes', '1'], ['Wavegen', '1']])
  fireEvent.click(instance('powers-2').getByRole('button', { name: 'Expand Protection Setup' }))
  fireEvent.click(instance('powers-2').getByRole('button', { name: 'Remove Tool Instance' }))
  click('Add Tool Instance')
  expect(instance('powers-2').getByRole('button', { name: 'Expand Protection Setup' })).toBeTruthy()
  fireEvent.click(instance('powers-2').getByRole('button', { name: 'Remove Tool Instance' }))
  fireEvent.click(instance('powers-1').getByRole('button', { name: 'Expand Protection Setup' }))
  fireEvent.click(instance('scopes-1').getByRole('button', { name: 'Expand Acquisition Setup' }))
  fireEvent.click(instance('scopes-1').getByRole('button', { name: 'Expand Channel Configuration' }))
  fireEvent.click(instance('wavegen-1').getByRole('button', { name: 'Collapse wavegen-1' }))
  // Canceled and failed loads leave the UI session intact.
  vi.mocked(open).mockResolvedValueOnce(null)
  click('Open Template')
  await waitFor(() => expect((screen.getByRole('button', { name: 'Open Template' }) as HTMLButtonElement).disabled).toBe(false))
  state.loadError = true
  click('Open Template')
  await screen.findByText(/Cannot load Template/)
  expect(instance('powers-1').getByRole('button', { name: 'Collapse Protection Setup' })).toBeTruthy()
  state.loadError = false
  click('Open Template')
  await screen.findByText('Template loaded.')
  expect(instance('powers-1').getByRole('button', { name: 'Expand Protection Setup' })).toBeTruthy()
  expect(instance('scopes-1').getByRole('button', { name: 'Expand Acquisition Setup' })).toBeTruthy()
  expect(instance('scopes-1').getByRole('button', { name: 'Expand Channel Configuration' })).toBeTruthy()
  expect(instance('wavegen-1').getByRole('button', { name: 'Collapse wavegen-1' })).toBeTruthy()
  expect(await savedDraft()).toEqual(original)
  state.loadedDraft = structuredClone(empty)
  click('Open Template')
  await waitFor(() => expect(screen.queryByRole('region', { name: 'Tool Instance Summary' })).toBeNull())
  click('New Template')
  await screen.findByRole('button', { name: 'Expand Protection Setup' })
  expect(summaryCounts()).toEqual([['Powers', '1'], ['Scopes', '1'], ['Wavegen', '1']])
})

test('External Tools keep status visible and independent state across refresh/tabs/path changes, and reset on New/Open', async () => {
  await mount()
  tab('Tools')
  expect(screen.getAllByText('Available').filter(node => !isInaccessible(node))).toHaveLength(4)
  expect(screen.queryByRole('button', { name: 'Change Path...' })).toBeNull()
  click('Expand powers details')
  expect(screen.getAllByRole('button', { name: 'Change Path...' })).toHaveLength(1)
  expect(screen.getByRole('button', { name: 'Expand scopes details' })).toBeTruthy()
  click('Refresh')
  await waitFor(() => expect((screen.getByRole('button', { name: 'Refresh' }) as HTMLButtonElement).disabled).toBe(false))
  tab('Setup')
  tab('Tools')
  expect(screen.getByRole('button', { name: 'Collapse powers details' })).toBeTruthy()
  vi.mocked(open).mockResolvedValueOnce('new-powers.exe')
  click('Change Path...')
  await screen.findByText('new-powers.exe')
  expect(screen.getByRole('button', { name: 'Collapse powers details' })).toBeTruthy()
  click('Remove Tool')
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Collapse powers details' })).toBeNull())
  state.tools.push(toolStatus('powers'))
  click('Refresh')
  await screen.findByRole('button', { name: 'Expand powers details' })
  for (const action of ['Open Template', 'New Template']) {
    click('Expand powers details')
    click(action)
    await screen.findByRole('button', { name: 'Expand powers details' })
  }
})

test('Protection Setup hides Device status and results while preserving resource controls and mode badges in Simulation and Live', async () => {
  const defaultInvoke = vi.mocked(invoke).getMockImplementation()!
  let clearGate: Promise<void> | undefined
  let failClear = false
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    const params = args as { executionMode?: string } | undefined
    if (params?.executionMode === 'simulate') {
      if (command === 'refresh_powers_status') return {
        protection_tripped: true, over_voltage_tripped: true, over_current_tripped: false,
        channels: [{ channel: 1, output_enabled: false, over_voltage_tripped: true, over_current_tripped: false }],
      }
      if (command === 'clear_powers_protection') {
        await clearGate
        if (failClear) throw new Error('SIM protection readback unavailable')
      }
    }
    return defaultInvoke(command, args)
  })
  state.newDraft.workflow.steps = [{ type: 'tool-action', id: 'power-off', target: 'powers-1',
    action: 'output-off', arguments: { channel: 1 } }]
  await mount()
  const power = instance('powers-1')
  const checkResourceControls = () => {
    expect(isInaccessible(power.getByText('Live Device'))).toBe(false)
    expect(power.getByRole('combobox', { name: 'VISA Backend' })).toBeTruthy()
    expect(power.getByRole('textbox', { name: 'Live Resource' })).toBeTruthy()
    for (const name of ['List Resources', 'Save Resource', 'Clear Resource']) {
      expect(power.getByRole('button', { name })).toBeTruthy()
    }
    expect((power.getByRole('button', { name: 'Remove Tool Instance' }) as HTMLButtonElement).disabled).toBe(true)
    expect(isInaccessible(power.getByText(/Referenced by workflow steps/))).toBe(false)
    expect(isInaccessible(power.getByText('Last-known identity; not a connection check.'))).toBe(false)
  }
  const checkCollapse = (resultText: string, modeBadge: string, clearAction: string) => {
    const heading = power.getByRole('heading', { name: 'Device Status' })
    const summary = power.getByRole('region', { name: 'Protection Summary' })
    const status = summary.textContent
    const result = power.getByText(resultText)
    const beforeToggle = calls().length
    checkResourceControls()
    expect(power.getAllByText(modeBadge)).toHaveLength(1)
    fireEvent.click(power.getByRole('button', { name: 'Collapse Protection Setup' }))
    expect(power.queryByRole('heading', { name: 'Device' })).toBeNull()
    expect(power.queryByRole('heading', { name: 'Device Status' })).toBeNull()
    expect(power.queryByRole('region', { name: 'Protection Summary' })).toBeNull()
    expect(power.queryByRole('button', { name: 'Refresh Status' })).toBeNull()
    expect(power.queryByRole('button', { name: clearAction })).toBeNull()
    expect(power.queryByRole('table')).toBeNull()
    expect(isInaccessible(result)).toBe(true)
    expect(heading.isConnected).toBe(true)
    checkResourceControls()
    expect(power.getAllByText(modeBadge)).toHaveLength(1)
    fireEvent.click(power.getByRole('button', { name: 'Expand Protection Setup' }))
    expect(power.getByRole('heading', { name: 'Device Status' })).toBe(heading)
    expect(power.getByRole('region', { name: 'Protection Summary' })).toBe(summary)
    expect(summary.textContent).toBe(status)
    expect(isInaccessible(result)).toBe(false)
    expect(power.getByRole('button', { name: clearAction })).toBeTruthy()
    checkResourceControls()
    expect(calls().slice(beforeToggle)).toEqual([])
  }
  checkResourceControls()
  fireEvent.click(power.getByRole('button', { name: 'List Resources' }))
  const discovered = await power.findByRole('combobox', { name: 'Discovered Resources' })
  fireEvent.click(power.getByRole('button', { name: 'Expand Protection Setup' }))
  fireEvent.click(power.getByRole('button', { name: 'Refresh Status' }))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('refresh_powers_status', { instanceId: 'powers-1', executionMode: 'simulate' }))
  await waitFor(() => expect((power.getByRole('button', { name: 'Clear Protection...' }) as HTMLButtonElement).disabled).toBe(false))
  await waitFor(() => expect(power.getByRole('region', { name: 'Protection Summary' }).textContent).toContain('TRIPPED'))
  let releaseClear!: () => void
  clearGate = new Promise<void>(resolve => { releaseClear = resolve })
  fireEvent.click(power.getByRole('button', { name: 'Clear Protection...' }))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('clear_powers_protection', { instanceId: 'powers-1', channel: 1, executionMode: 'simulate' }))
  expect((screen.getByRole('button', { name: 'Live' }) as HTMLButtonElement).disabled).toBe(true)
  expect((power.getByRole('button', { name: 'Clear Protection...' }) as HTMLButtonElement).disabled).toBe(true)
  expect((power.getByRole('button', { name: 'Refresh Status' }) as HTMLButtonElement).disabled).toBe(true)
  expect(power.queryByText('Protection clear completed in Simulation. No hardware I/O.')).toBeNull()
  await act(async () => { releaseClear() })
  clearGate = undefined
  await power.findByText('Protection clear completed in Simulation. No hardware I/O.')
  expect(invoke).toHaveBeenCalledWith('clear_powers_protection', { instanceId: 'powers-1', channel: 1, executionMode: 'simulate' })
  expect(power.getByRole('region', { name: 'Protection Summary' }).textContent).toContain('CLEAR')
  checkCollapse('Protection clear completed in Simulation. No hardware I/O.', 'SIMULATION · NO HARDWARE I/O', 'Clear Protection...')
  failClear = true
  fireEvent.click(power.getByRole('button', { name: 'Clear Protection...' }))
  await power.findByText(/SIM protection readback unavailable/)
  expect(power.queryByText('Protection clear completed in Simulation. No hardware I/O.')).toBeNull()
  await waitFor(() => expect((screen.getByRole('button', { name: 'Live' }) as HTMLButtonElement).disabled).toBe(false))
  expect(power.getByRole('combobox', { name: 'Discovered Resources' })).toBe(discovered)
  fireEvent.click(power.getByRole('button', { name: 'Collapse Protection Setup' }))
  expect(power.getByRole('combobox', { name: 'Discovered Resources' })).toBe(discovered)
  fireEvent.change(power.getByRole('textbox', { name: 'Live Resource' }), { target: { value: 'USB::power' } })
  fireEvent.click(power.getByRole('button', { name: 'Save Resource' }))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('set_live_resource', {
    instanceId: 'powers-1', resource: 'USB::power', identity: null, backend: 'system',
  }))
  await waitFor(() => expect((power.getByRole('button', { name: 'Save Resource' }) as HTMLButtonElement).disabled).toBe(false))
  click('Live')
  checkResourceControls()
  expect(power.queryByRole('button', { name: 'Refresh Status' })).toBeNull()
  fireEvent.click(power.getByRole('button', { name: 'Expand Protection Setup' }))
  fireEvent.click(power.getByRole('button', { name: 'Refresh Status' }))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('refresh_powers_status', { instanceId: 'powers-1', executionMode: 'live' }))
  await waitFor(() => expect((power.getByRole('button', { name: 'Clear Protection...' }) as HTMLButtonElement).disabled).toBe(false))
  fireEvent.click(power.getByRole('button', { name: 'Clear Protection...' }))
  await power.findByText('Protection clear completed in LIVE mode. Real hardware was addressed and outputs remain OFF.')
  expect(invoke).toHaveBeenCalledWith('clear_powers_protection', { instanceId: 'powers-1', channel: 1, executionMode: 'live' })
  checkCollapse('Protection clear completed in LIVE mode. Real hardware was addressed and outputs remain OFF.',
    'LIVE · REAL HARDWARE', 'Clear Protection...')
  // Saved unsupported settings survive the mode change and collapsing; no Template UI data is serialized.
  fireEvent.click(power.getByRole('button', { name: 'Collapse Protection Setup' }))
  fireEvent.click(power.getByRole('button', { name: 'Expand Protection Setup' }))
  expect((power.getByRole('checkbox', { name: 'Use Protection Setup' }) as HTMLInputElement).checked).toBe(true)
  expect(await savedDraft()).toEqual(state.newDraft)
})

test('VISA backend drafts clear only their instance, save with Resource, and appear in Live confirmation', async () => {
  state.newDraft.tool_instances.push({ id: 'powers-2', tool: 'powers', setup: {} })
  state.newDraft.tool_instances.push({ id: 'meters-1', tool: 'meters', setup: {
    measurement: 'voltage-dc', range_mode: 'manual', manual_range: 30, nplc: 1,
    auto_zero: 'on', dcv_input_impedance: null, current_terminal: null,
  } })
  state.newDraft.workflow.steps = ['powers-1', 'powers-2'].map((target, index) => ({
    type: 'tool-action', id: `off-${index}`, target, action: 'output-off', arguments: { channel: 1 },
  }))
  state.newDraft.workflow.steps.push({ type: 'tool-action', id: 'scope-scale', target: 'scopes-1',
    action: 'channel-scale', arguments: { channel: 4, volts_per_division: 2 } })
  state.resources = { 'powers-1': 'USB::saved-py', 'powers-2': 'USB::saved-system' }
  state.backends = { 'powers-1': '@py' }
  state.identities = { 'powers-1': { manufacturer: 'Saved Vendor', model: 'Saved Model', model_id: 'saved-model', serial: 'old-serial', identity: null } }
  state.identities['scopes-1'] = { ...state.identities['powers-1'], model: 'Saved Scope', model_id: 'saved-scope' }
  state.identities['meters-1'] = { ...state.identities['powers-1'], model: 'Saved Meter', model_id: 'saved-meter' }
  await mount()
  const first = instance('powers-1')
  const second = instance('powers-2')
  expect((first.getByRole('combobox', { name: 'VISA Backend' }) as HTMLSelectElement).value).toBe('@py')
  expect((first.getByRole('textbox', { name: 'Live Resource' }) as HTMLInputElement).value).toBe('USB::saved-py')
  expect(first.getByText('Saved Vendor Saved Model')).toBeTruthy()
  // Live Device and backend controls remain available with Protection Setup collapsed.
  expect(first.getByRole('button', { name: 'Expand Protection Setup' })).toBeTruthy()
  click('Live')
  fireEvent.click(first.getByRole('button', { name: 'Expand Protection Setup' }))
  await first.findByRole('combobox', { name: 'Channel 3 OCP' })
  fireEvent.click(first.getByRole('button', { name: 'Collapse Protection Setup' }))
  tab('Workflow')
  const workflow = () => within(screen.getByRole('tabpanel', { name: 'Workflow' }))
  fireEvent.click(workflow().getByRole('button', { name: 'Step 1: Power Output OFF, off-0' }))
  expect(workflow().getByRole('option', { name: 'CH3' })).toBeTruthy()
  expect(workflow().getByRole('option', { name: /Saved Model/ })).toBeTruthy()
  tab('Setup')
  fireEvent.click(first.getByRole('button', { name: 'Expand Protection Setup' }))
  fireEvent.click(first.getByRole('button', { name: 'Refresh Status' }))
  await waitFor(() => expect((first.getAllByRole('button', { name: 'Clear Protection...' })[0] as HTMLButtonElement).disabled).toBe(false))
  fireEvent.click(first.getByRole('button', { name: 'List Resources' }))
  await first.findByRole('combobox', { name: 'Discovered Resources' })
  fireEvent.change(first.getByRole('combobox', { name: 'VISA Backend' }), { target: { value: 'system' } })
  expect((first.getByRole('textbox', { name: 'Live Resource' }) as HTMLInputElement).value).toBe('')
  expect(first.queryByText('Saved Vendor Saved Model')).toBeNull()
  expect(first.queryByRole('combobox', { name: 'Discovered Resources' })).toBeNull()
  expect((first.getByRole('button', { name: 'Clear Protection...' }) as HTMLButtonElement).disabled).toBe(true)
  expect(state.resources['powers-1']).toBe('USB::saved-py')
  expect(state.backends['powers-1']).toBe('@py')
  expect(calls().some(([command]) => command === 'set_live_resource')).toBe(false)
  expect(state.identities['powers-1'].model_id).toBe('saved-model')
  expect(first.queryByRole('rowheader', { name: '3' })).toBeNull()
  tab('Workflow')
  expect((workflow().getByRole('combobox', { name: 'Channel' }) as HTMLSelectElement).disabled).toBe(true)
  expect(workflow().queryByRole('option', { name: /Saved Model/ })).toBeNull()
  await waitFor(() => expect((screen.getByRole('button', { name: 'Run Live' }) as HTMLButtonElement).disabled).toBe(true))
  expect(screen.getByText(/unsaved Live Resource, backend or identity changes/)).toBeTruthy()
  tab('Setup')
  fireEvent.click(first.getByRole('button', { name: 'List Resources' }))
  const discovered = await first.findByRole('combobox', { name: 'Discovered Resources' })
  fireEvent.change(discovered, { target: { value: 'USB::powers::system' } })
  await waitFor(() => expect(calls()).toContainEqual(['get_powers_capabilities', { modelId: 'canonical-model', executionMode: 'live' }]))
  tab('Workflow')
  await waitFor(() => expect((workflow().getByRole('combobox', { name: 'Channel' }) as HTMLSelectElement).disabled).toBe(false))
  expect(workflow().queryByRole('option', { name: 'CH3' })).toBeNull()
  expect(workflow().getByRole('option', { name: /Model \[123\]/ })).toBeTruthy()
  fireEvent.click(workflow().getByRole('button', { name: 'Step 3: Scope Channel Scale, scope-scale' }))
  await workflow().findByRole('option', { name: 'CH4' })
  tab('Setup')
  const scope = instance('scopes-1')
  fireEvent.click(scope.getByRole('button', { name: 'Expand Channel Configuration' }))
  expect((scope.getByRole('combobox', { name: 'Channel 4 Waveform Invert' }) as HTMLSelectElement).disabled).toBe(false)
  fireEvent.change(scope.getByRole('combobox', { name: 'VISA Backend' }), { target: { value: '@py' } })
  expect((scope.getByRole('combobox', { name: 'Channel 4 Waveform Invert' }) as HTMLSelectElement).disabled).toBe(true)
  tab('Workflow')
  expect((workflow().getByRole('combobox', { name: 'Channel' }) as HTMLSelectElement).disabled).toBe(true)
  expect((workflow().getByRole('combobox', { name: 'Channel' }) as HTMLSelectElement).value).toBe('4')
  tab('Setup')
  const meter = instance('meters-1')
  expect((meter.getByRole('combobox', { name: 'Manual Range (V)' }) as HTMLSelectElement).value).toBe('30')
  fireEvent.change(meter.getByRole('combobox', { name: 'VISA Backend' }), { target: { value: '@py' } })
  await waitFor(() => expect(meter.getByRole('combobox', { name: 'Manual Range (V)' })
    .querySelector('option[value="10"]')).not.toBeNull())
  expect((meter.getByRole('combobox', { name: 'Manual Range (V)' }) as HTMLSelectElement).value).toBe('30')
  expect(await savedDraft()).toEqual(state.newDraft)
  // Restore the other instances through Discovery/Save before checking Live confirmation.
  for (const controls of [scope, meter]) {
    fireEvent.click(controls.getByRole('button', { name: 'List Resources' }))
    const select = await controls.findByRole('combobox', { name: 'Discovered Resources' })
    fireEvent.change(select, { target: { value: controls === scope ? 'USB::scopes::@py' : 'USB::meters::@py' } })
    fireEvent.click(controls.getByRole('button', { name: 'Save Resource' }))
    await waitFor(() => expect((controls.getByRole('button', { name: 'Save Resource' }) as HTMLButtonElement).disabled).toBe(false))
  }
  fireEvent.change(second.getByRole('combobox', { name: 'VISA Backend' }), { target: { value: '@py' } })
  expect(first.getByRole('combobox', { name: 'Discovered Resources' })).toBeTruthy()
  fireEvent.click(second.getByRole('button', { name: 'List Resources' }))
  await second.findByRole('combobox', { name: 'Discovered Resources' })
  expect(second.queryByRole('option', { name: /USB::powers::system/ })).toBeNull()
  expect(first.queryByRole('option', { name: /USB::powers::@py/ })).toBeNull()
  fireEvent.change(second.getByRole('textbox', { name: 'Live Resource' }), { target: { value: 'manual::second' } })
  fireEvent.click(first.getByRole('button', { name: 'Save Resource' }))
  await waitFor(() => expect(state.resources['powers-1']).toBe('USB::powers::system'))
  await waitFor(() => expect((first.getByRole('button', { name: 'Save Resource' }) as HTMLButtonElement).disabled).toBe(false))
  expect(state.backends['powers-1']).toBe('system')
  expect(state.identities['powers-1'].model_id).toBe('canonical-model')
  expect((second.getByRole('textbox', { name: 'Live Resource' }) as HTMLInputElement).value).toBe('manual::second')
  expect(state.backends['powers-2']).toBeUndefined()
  fireEvent.click(second.getByRole('button', { name: 'Save Resource' }))
  await waitFor(() => expect(state.backends['powers-2']).toBe('@py'))
  tab('Workflow')
  await waitFor(() => expect((screen.getByRole('button', { name: 'Run Live' }) as HTMLButtonElement).disabled).toBe(false))
  vi.mocked(confirm).mockResolvedValueOnce(false)
  click('Run Live')
  await waitFor(() => expect(confirm).toHaveBeenCalled())
  const confirmation = String(vi.mocked(confirm).mock.calls.at(-1)![0])
  expect(confirmation).toContain('powers-1 (powers)\nModel ID: canonical-model\nVendor Model\nS/N: 123\nBackend: System VISA\nUSB::powers::system')
  expect(confirmation).toContain('powers-2 (powers)\nBackend: PyVISA-py (@py)\nmanual::second')
  expect(calls().some(([command]) => command === 'run_workflow_live')).toBe(false)
  tab('Tools')
  click('Refresh')
  await waitFor(() => expect((screen.getByRole('button', { name: 'Refresh' }) as HTMLButtonElement).disabled).toBe(false))
  tab('Setup')
  expect((second.getByRole('combobox', { name: 'VISA Backend' }) as HTMLSelectElement).value).toBe('@py')
  expect((second.getByRole('textbox', { name: 'Live Resource' }) as HTMLInputElement).value).toBe('manual::second')
}, 15000)

test('Serial Transport preserves UART and TCP setup values across switching', () => {
  const serial: ToolInstance = { id: 'serial-1', tool: 'serial', setup: {
    transport: 'serial', baud: 9600, data_bits: 7, parity: 'even', stop_bits: 2,
    flow_control: 'none', timeout_ms: 1000,
  } }
  let instances: ToolInstance[] = [serial]
  const onChange = vi.fn((updated: ToolInstance[]) => { instances = updated })
  const view = () => <ToolSetupEditor value={instances} steps={[]} onChange={onChange} disabled={false}
    configuredToolTypes={['serial']} resourceIdentities={{}} executionMode="simulate"
    metersExecutableKey="" powersExecutableKey="" scopesExecutableKey=""
    renderResource={() => null} renderPowersDeviceStatus={() => null} />
  const { rerender } = render(view())
  fireEvent.change(screen.getByRole('combobox', { name: 'Transport' }), { target: { value: 'tcp' } })
  rerender(view())
  fireEvent.change(screen.getByRole('spinbutton', { name: 'TCP I/O Timeout (ms)' }), { target: { value: '2500' } })
  rerender(view())
  const changes = onChange.mock.calls.length
  fireEvent.click(screen.getByRole('button', { name: 'Collapse Communication Setup' }))
  expect(screen.queryByRole('combobox', { name: 'Transport' })).toBeNull()
  expect(screen.queryByRole('spinbutton', { name: 'TCP I/O Timeout (ms)' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Expand Communication Setup' }))
  expect(onChange).toHaveBeenCalledTimes(changes)
  expect((screen.getByRole('spinbutton', { name: 'TCP I/O Timeout (ms)' }) as HTMLInputElement).value).toBe('2500')
  fireEvent.change(screen.getByRole('combobox', { name: 'Transport' }), { target: { value: 'serial' } })
  rerender(view())
  expect((screen.getByRole('spinbutton', { name: 'Baud Rate' }) as HTMLInputElement).value).toBe('9600')
  expect((screen.getByRole('combobox', { name: 'Parity' }) as HTMLSelectElement).value).toBe('even')
  const saved = JSON.parse(JSON.stringify(instances))
  expect(saved[0].setup.io_timeout_ms).toBe(2500)
  expect(saved[0].setup.transport).toBe('serial')
  fireEvent.change(screen.getByRole('combobox', { name: 'Transport' }), { target: { value: 'tcp' } })
  rerender(view())
  expect((screen.getByRole('spinbutton', { name: 'TCP I/O Timeout (ms)' }) as HTMLInputElement).value).toBe('2500')
})

test('Serial TCP Live Device saves Host and Port without COM discovery', async () => {
  state.tools.push(toolStatus('serial'))
  state.newDraft = { ...original, tool_instances: [...original.tool_instances, {
    id: 'serial-1', tool: 'serial', setup: {
      transport: 'tcp', baud: 115200, data_bits: 8, parity: 'none', stop_bits: 1,
      flow_control: 'none', timeout_ms: 1000,
    },
  }] }
  await mount()
  const serial = instance('serial-1')
  expect(serial.queryByRole('button', { name: 'List Ports' })).toBeNull()
  fireEvent.change(serial.getByRole('textbox', { name: 'TCP Host' }), { target: { value: 'device.local' } })
  fireEvent.change(serial.getByRole('spinbutton', { name: 'TCP Port' }), { target: { value: '5025' } })
  fireEvent.click(serial.getByRole('button', { name: 'Save Resource' }))
  await waitFor(() => expect(state.resources['serial-1']).toBe('device.local:5025'))
  expect(calls().some(([command, args]) => command === 'set_live_resource'
    && (args as { instanceId: string }).instanceId === 'serial-1')).toBe(true)
})

test('Scopes Screenshot preserves unsupported saved formats until explicit replacement', async () => {
  const step: ToolActionStep = { type: 'tool-action', id: 'image', target: 'scopes-1',
    action: 'screenshot', arguments: { format: 'legacy-format', extra: 'preserved' } }
  const onChange = vi.fn()
  vi.mocked(invoke).mockResolvedValue({ analog_channels: 2, screenshot_formats: ['bmp'] })
  render(<ScopesActionEditor step={step} instances={original.tool_instances} earlierSteps={[]}
    earlierVariables={[]} disabled={false} onChange={onChange} stepLabel={item => item.id}
    executionMode="live" modelId="saved-scope" scopesExecutableKey="scopes.exe" />)
  const format = screen.getByRole('combobox', { name: 'Image Format' }) as HTMLSelectElement
  await waitFor(() => expect(format.disabled).toBe(false))
  expect(format.value).toBe('legacy-format')
  expect((format.querySelector('option[value="legacy-format"]') as HTMLOptionElement).disabled).toBe(true)
  expect((format.querySelector('option[value="png"]') as HTMLOptionElement).disabled).toBe(true)
  expect(onChange).not.toHaveBeenCalled()
  fireEvent.change(format, { target: { value: 'bmp' } })
  expect(onChange).toHaveBeenCalledWith(expect.objectContaining({
    arguments: { format: 'bmp', extra: 'preserved' },
  }))
  expect(step.arguments).toEqual({ format: 'legacy-format', extra: 'preserved' })
})

test('Scopes capabilities discard late replies when the selected Live model changes', async () => {
  let completeOld!: (value: unknown) => void
  vi.mocked(invoke).mockImplementation((command, args) => {
    expect(command).toBe('get_scopes_capabilities')
    const modelId = (args as { modelId: string }).modelId
    if (modelId === 'old-model') return new Promise(resolve => { completeOld = resolve })
    return Promise.resolve({ analog_channels: 2, screenshot_formats: ['bmp'] })
  })
  const step: ToolActionStep = { type: 'tool-action', id: 'image', target: 'scopes-1',
    action: 'screenshot', arguments: { format: 'bmp' } }
  const onChange = vi.fn()
  const view = (modelId: string) => <ScopesActionEditor step={step}
    instances={original.tool_instances} earlierSteps={[]} earlierVariables={[]} disabled={false}
    onChange={onChange} stepLabel={item => item.id} executionMode="live"
    modelId={modelId} scopesExecutableKey="scopes.exe" />
  const { rerender } = render(view('old-model'))
  await waitFor(() => expect(completeOld).toBeTypeOf('function'))
  rerender(view('new-model'))
  const format = screen.getByRole('combobox', { name: 'Image Format' }) as HTMLSelectElement
  await waitFor(() => expect(format.disabled).toBe(false))
  expect((format.querySelector('option[value="png"]') as HTMLOptionElement).disabled).toBe(true)
  await act(async () => completeOld({ analog_channels: 2, screenshot_formats: ['png'] }))
  expect((format.querySelector('option[value="png"]') as HTMLOptionElement).disabled).toBe(true)
  expect(onChange).not.toHaveBeenCalled()
})

test('Scopes Capture maintains nonempty supported channel arrays and unrelated settings', async () => {
  vi.mocked(invoke).mockResolvedValue({ analog_channels: 2, capture_point_options: [1000] })
  let step: ToolActionStep = { type: 'tool-action', id: 'capture', target: 'scopes-1',
    action: 'capture', arguments: { channel: [1], points: 1000, extra: 'keep' } }
  const onChange = vi.fn((next: ToolActionStep) => { step = next })
  const view = () => <ScopesActionEditor step={step} instances={original.tool_instances}
    earlierSteps={[]} earlierVariables={[]} disabled={false} onChange={onChange}
    stepLabel={item => item.id} executionMode="simulate" modelId={undefined}
    scopesExecutableKey="scopes.exe" />
  const { rerender } = render(view())
  const channel2 = await screen.findByRole('checkbox', { name: 'Capture CH2' })
  await waitFor(() => expect(channel2.hasAttribute('disabled')).toBe(false))
  expect((screen.getByRole('checkbox', { name: 'Capture CH1' }) as HTMLInputElement).disabled).toBe(true)
  expect(onChange).not.toHaveBeenCalled()
  fireEvent.click(channel2)
  rerender(view())
  expect(step.arguments).toEqual({ channel: [1, 2], points: 1000, extra: 'keep' })
  expect((screen.getByRole('checkbox', { name: 'Capture CH1' }) as HTMLInputElement).disabled).toBe(false)
  fireEvent.click(screen.getByRole('checkbox', { name: 'Capture CH1' }))
  expect(step.arguments.channel).toEqual([2])
})

test('Scopes Channel rejects unconfirmed saved choices without overwriting numeric bindings', async () => {
  vi.mocked(invoke).mockResolvedValue({ analog_channels: 2 })
  const step: ToolActionStep = { type: 'tool-action', id: 'scale', target: 'scopes-1',
    action: 'channel-scale', arguments: { channel: 99, volts_per_division: 2, extra: 'keep' },
    bindings: { volts_per_division: { source: 'variable', variable: 'level' } } }
  const onChange = vi.fn()
  render(<ScopesActionEditor step={step} instances={original.tool_instances}
    earlierSteps={[]} earlierVariables={[]} disabled={false} onChange={onChange}
    stepLabel={item => item.id} executionMode="simulate" modelId={undefined}
    scopesExecutableKey="scopes.exe" />)
  const channel = screen.getByRole('combobox', { name: 'Channel' }) as HTMLSelectElement
  await waitFor(() => expect(channel.disabled).toBe(false))
  expect(channel.value).toBe('99')
  expect((channel.querySelector('option[value="99"]') as HTMLOptionElement).disabled).toBe(true)
  expect(onChange).not.toHaveBeenCalled()
  fireEvent.change(channel, { target: { value: '2' } })
  expect(onChange).toHaveBeenCalledWith(expect.objectContaining({
    arguments: { channel: 2, volts_per_division: 2, extra: 'keep' },
    bindings: { volts_per_division: { source: 'variable', variable: 'level' } },
  }))
})

test('Powers Step editor selects confirmed channels without rewriting saved bindings', async () => {
  state.newDraft.workflow.steps = [{ type: 'tool-action', id: 'set-power', target: 'powers-1',
    action: 'set-output', arguments: { channel: 99, voltage: 0, current: 0.25 },
    bindings: { current: { source: 'variable', variable: 'limit' } } },
    { type: 'tool-action', id: 'bound-only', target: 'powers-1', action: 'set-output',
      arguments: { channel: 1 }, bindings: { current: { source: 'variable', variable: 'limit' } } }]
  await mount()
  tab('Workflow')
  const workflow = within(screen.getByRole('tabpanel', { name: 'Workflow' }))
  fireEvent.click(workflow.getByRole('button', { name: /Step 1: Power Set Output, set-power/ }))
  const channel = workflow.getByRole('combobox', { name: 'Channel' }) as HTMLSelectElement
  await waitFor(() => expect(channel.disabled).toBe(false))
  expect(channel.value).toBe('99')
  expect((channel.querySelector('option[value="99"]') as HTMLOptionElement).disabled).toBe(true)
  expect((await savedDraft()).workflow.steps).toEqual(state.newDraft.workflow.steps)
  fireEvent.change(channel, { target: { value: '1' } })
  const saved = await savedDraft()
  expect(saved.workflow.steps[0].arguments).toEqual({ channel: 1, voltage: 0, current: 0.25 })
  expect(saved.workflow.steps[0].bindings).toEqual({ current: { source: 'variable', variable: 'limit' } })
  const properties = within(screen.getByRole('region', { name: 'Properties' }))
  const results = () => within(properties.getByRole('group', { name: 'Common result fields' }))
  expect(results().queryByText('/request/arguments/voltage')).toBeNull()
  expect(results().getByText('Channel')).toBeTruthy()
  expect(results().getByText('Voltage')).toBeTruthy()
  expect(results().getByText('Current Limit')).toBeTruthy()
  fireEvent.click(properties.getByRole('checkbox', { name: 'Set Voltage' }))
  expect(results().queryByText('Voltage')).toBeNull()
  expect(results().getByText('Current Limit')).toBeTruthy()
  fireEvent.click(properties.getByRole('checkbox', { name: 'Set Voltage' }))
  fireEvent.click(properties.getByRole('checkbox', { name: 'Set Current Limit' }))
  expect(results().getByText('Voltage')).toBeTruthy()
  expect(results().queryByText('Current Limit')).toBeNull()
  const voltageOnly = (await savedDraft()).workflow.steps[0]
  expect(voltageOnly.arguments).toEqual({ channel: 1, voltage: 5 })
  expect(voltageOnly.bindings).toBeUndefined()
  fireEvent.click(workflow.getByRole('button', { name: /Step 2: Power Set Output, bound-only/ }))
  expect(results().queryByText('Voltage')).toBeNull()
  expect(results().getByText('Current Limit')).toBeTruthy()
  expect((await savedDraft()).workflow.steps[1]).toEqual(state.newDraft.workflow.steps[1])
})

test('Buffer settings and Steps save the current contract with Array input references', async () => {
  state.newDraft = { ...original, tool_instances: [{ ...backgroundMeter, setup: { ...backgroundMeter.setup, trigger_mode: 'software' } }],
    backgrounds: [{ id: 'background-1', tool_instance_id: 'meters-1', live_monitor: false, limit_count: 1 }],
    workflow: { interaction: { enabled: false, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } }, steps: [] } }
  render(<App />)
  await screen.findByRole('button', { name: 'Expand meters details' })
  tab('Workflow')
  click('Expand FG/BG Interaction')
  fireEvent.click(screen.getByLabelText('Enable FG/BG Interaction'))
  expect((screen.getByRole('button', { name: 'Get Buffer Data' }) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.click(screen.getByLabelText('Enable Buffer'))
  fireEvent.change(screen.getByLabelText('Buffer Mode'), { target: { value: 'ring' } })
  fireEvent.change(screen.getByLabelText('Overflow Policy'), { target: { value: 'continue' } })
  click('Get Buffer Status')
  click('Add Step')
  click('Get Buffer Data')
  click('Add Step')
  fireEvent.change(screen.getByLabelText('Get Mode'), { target: { value: 'count' } })
  fireEvent.change(screen.getByLabelText('Count Source'), { target: { value: 'step-output' } })
  fireEvent.change(screen.getByLabelText('Result'), { target: { value: '/count' } })
  click('Array Process')
  click('Add Step')
  expect(screen.queryByRole('option', { name: 'Fixed value' })).toBeNull()
  const pendingResult = screen.getByLabelText('Result') as HTMLSelectElement
  expect(pendingResult.disabled).toBe(true)
  expect(pendingResult.selectedOptions[0].textContent).toBe('Select a step first')
  expect(screen.queryByLabelText('JSON Pointer')).toBeNull()
  expect(screen.queryByText(/Reference preserved:/)).toBeNull()
  const inputStep = screen.getByLabelText('Step') as HTMLSelectElement
  fireEvent.change(inputStep, { target: { value: inputStep.options[inputStep.options.length - 1].value } })
  const result = screen.getByLabelText('Result') as HTMLSelectElement
  expect(result.disabled).toBe(false)
  expect(result.value).toBe('/data')
  expect(result.selectedOptions[0].textContent).toBe('Data (Array)')
  expect(screen.queryByLabelText('JSON Pointer')).toBeNull()
  fireEvent.change(screen.getByLabelText('Operation'), { target: { value: 'get-item' } })
  const saved = await savedDraft()
  expect(saved.workflow.interaction.buffer).toEqual({ enabled: true, mode: 'ring', overflow_policy: 'continue' })
  const [status, batch, item] = saved.workflow.steps
  expect(status.operation).toEqual({ kind: 'get-buffer-status' })
  expect(batch.operation).toEqual({ kind: 'get-buffer-data', read_mode: 'pop', selection: { kind: 'count',
    count: { source: 'step-output', step_id: status.id, pointer: '/count' } } })
  expect(item).toMatchObject({ type: 'array-process', operation: 'get-item',
    arguments: { input: { source: 'step-output', step_id: batch.id, pointer: '/data' },
      index: { source: 'literal', value: 0 } } })
}, 15000)

// This is an operator-facing requirement: every available Step must explain
// its purpose in Properties, using the same description as the Palette.

const wavegenCaps = { capabilities: { channel_count: 2 }, settings_metadata: {
  waveforms, advanced_modes_by_waveform: {}, parameter_units: { frequency_hz: 'Hz' }, parameter_choices: {},
  trigger_sources: {}, limits: { frequency_hz: [0.000001, 20000000], ramp_triangle_max_frequency_hz: 200000 },
} }

test('Wavegen accepts parameterless steps and keeps the current selection on invalid capability data', async () => {
  vi.mocked(invoke).mockResolvedValue({ ...wavegenCaps,
    settings_metadata: { ...wavegenCaps.settings_metadata, parameter_choices: { waveform_load: [null] } } })
  const props = { instances: [], earlierSteps: [], earlierVariables: [], backgrounds: [], stepLabel: (s: WorkflowStep) => s.id,
    disabled: false, executableKey: 'fixture', executionMode: 'simulate' as const, onChange: vi.fn() }
  const step: ToolActionStep = JSON.parse('{"type":"tool-action","id":"a","target":"fg","action":"trigger","arguments":null}')
  const view = render(<WavegenActionEditor {...props} step={step} />)
  await screen.findByRole('alert')
  view.rerender(<WavegenActionEditor {...props} step={{ ...step, action: 'set-waveform', arguments: waveformDefaults('square', 'cw') }} />)
  expect(screen.getByRole<HTMLSelectElement>('combobox', { name: 'Waveform' }).value).toBe('square')
  expect(props.onChange).not.toHaveBeenCalled()
})

test('Wavegen changes carrier, trigger and array sources without stale arguments or bindings', async () => {
  vi.mocked(invoke).mockResolvedValue(wavegenCaps)
  let step: ToolActionStep = { type: 'tool-action', id: 'program', target: 'fg', action: 'set-waveform',
    arguments: waveformDefaults('sine', 'cw', 2) }
  const instances: ToolInstance[] = [{ id: 'fg', tool: 'wavegen', setup: {} }]
  const editor = (live = false) => <WavegenActionEditor step={step} instances={instances} earlierSteps={[]}
    earlierVariables={['points']} backgrounds={[]} stepLabel={s => s.id} disabled={false} executableKey="tool"
    executionMode={live ? 'live' : 'simulate'} modelId="keysight-33521b"
    onChange={next => { step = next; rerender(editor()) }} />
  const { rerender } = render(editor())
  await screen.findByText(/20000000 Hz/)
  const choose = (label: string, value: string) => fireEvent.change(screen.getByRole('combobox', { name: label }), { target: { value } })
  for (const [wave, field] of Object.entries({ sine: 'frequency_hz', square: 'duty_cycle_percent', ramp: 'symmetry_percent',
    triangle: 'phase_deg', noise: 'bandwidth_hz', dc: 'voltage_v', prbs: 'pattern', pulse: 'pulse_width_s' })) {
    choose('Waveform', wave)
    expect(step.arguments).toHaveProperty(field)
    expect(step.arguments.channel).toBe(2)
    expect(step.arguments.load).toBe('50')
  }
  fireEvent.click(screen.getByLabelText('Set edges separately'))
  fireEvent.click(screen.getByLabelText('Use high and low levels'))
  expect(step.arguments).not.toHaveProperty('edge_time_s')
  expect(step.arguments).not.toHaveProperty('amplitude_vpp')
  choose('Advanced mode', 'pwm')
  expect(step.arguments).toHaveProperty('deviation_s')
  choose('Waveform', 'sine')
  expect(step.arguments).not.toHaveProperty('deviation_s')
  choose('Advanced mode', 'counted')
  choose('Trigger source', 'timer')
  expect(step.arguments).not.toHaveProperty('period_s')
  fireEvent.click(screen.getByRole('checkbox', { name: 'Trigger delay' }))
  choose('Trigger source', 'external')
  expect(step.arguments).toMatchObject({ trigger_delay_s: 0, trigger_slope: 'positive' })
  expect(step.arguments).not.toHaveProperty('trigger_timer_s')
  choose('Advanced mode', 'list-sweep')
  expect(step.arguments).not.toHaveProperty('trigger_delay_s')
  choose('Trigger source', 'bus')
  expect(step.arguments).not.toHaveProperty('dwell_s')
  fireEvent.change(screen.getByLabelText('Frequency list (Hz) 3'), { target: { value: '100' } })
  expect(step.arguments.frequencies_hz).toEqual([100, 500, 100])
  const source = within(screen.getByRole('group', { name: 'Frequency list (Hz)' })).getByRole('combobox')
  fireEvent.change(source, { target: { value: 'variable' } })
  expect(step.bindings?.frequencies_hz).toEqual({ source: 'variable', variable: 'points' })
  expect(step.arguments).not.toHaveProperty('frequencies_hz')
  expect(curatedResultFields(step, instances).map(f => f.pointer)).toContain('/frequencies_hz')
  const joint = { ...step, action: 'output-on', arguments: { channel: 'all' } }
  expect(curatedResultFields(joint, instances).map(f => f.pointer)).toEqual(['/output_states/1', '/output_states/2'])
  choose('Advanced mode', 'cw')
  expect(step.bindings).toBeUndefined()
  vi.mocked(invoke).mockResolvedValue({ ...wavegenCaps, capabilities: { channel_count: 1 } })
  rerender(editor(true))
  expect(await screen.findByText(/does not support this setting/)).toBeTruthy()
  expect(step.arguments.channel).toBe(2)
  expect(invoke).toHaveBeenCalledWith('get_wavegen_capabilities', { executionMode: 'live', modelId: 'keysight-33521b' })
})

test('Wavegen Setup, identify, save and drain respect the confirmed backend and retain failed edits', async () => {
  const existing = vi.mocked(invoke).getMockImplementation()!
  const id = 'wavegen-1'
  let reject = false
  let failReload = false
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (failReload && command === 'get_live_resource_identities') throw new Error('Reload failed')
    if (command === 'get_wavegen_capabilities') return { capabilities: { channel_count: 2 } }
    if (command === 'identify_and_save_wavegen_resource') {
      if (reject) throw new Error('Identity mismatch')
      const { resource, backend } = args as { resource: string; backend: '@py' }
      state.resources[id] = resource
      state.backends[id] = backend
      state.identities[id] = { model: '33510B', model_id: 'keysight-33510b', manufacturer: 'Keysight', serial: failReload ? 'replacement' : 'fixture', identity: null }
      return
    }
    if (command === 'remove_live_resource') {
      delete state.resources[id]
      delete state.identities[id]
      delete state.backends[id]
      return
    }
    if (command === 'read_and_drain_errors') return {
      status: 'not_fully_drained', entries: [{ code: '-200', message: 'Device error' }], error: null,
      read_evidence: { read_count: 20, max_reads: 20, empty_confirmed: false, limit_reached: true },
    }
    return existing(command, args)
  })
  await mount()
  const card = instance(id)
  const toggle = await card.findByRole<HTMLButtonElement>('button', { name: 'Expand Output Setup' })
  expect(toggle.getAttribute('aria-expanded')).toBe('false')
  expect(card.queryByRole('checkbox', { name: 'Apply CH1 Load' })).toBeNull()
  fireEvent.click(toggle)
  expect(card.getByRole('button', { name: 'Collapse Output Setup' }).getAttribute('aria-expanded')).toBe('true')
  const load = await card.findByRole<HTMLInputElement>('checkbox', { name: 'Apply CH1 Load' })
  expect(load.checked).toBe(false)
  expect(card.getByRole<HTMLInputElement>('spinbutton', { name: 'CH1 Resistance (Ω)' }).disabled).toBe(true)
  fireEvent.click(load)
  expect((await savedDraft()).tool_instances.find((item: ToolInstance) => item.id === id)?.setup).toEqual({ output: { channels: [{ channel: 1, load: 50 }] } })
  fireEvent.click(card.getByRole('button', { name: 'Collapse Output Setup' }))
  expect((await savedDraft()).tool_instances.find((item: ToolInstance) => item.id === id)?.setup).toEqual({ output: { channels: [{ channel: 1, load: 50 }] } })
  fireEvent.click(card.getByRole('button', { name: 'Expand Output Setup' }))
  expect(card.getByRole<HTMLInputElement>('checkbox', { name: 'Apply CH1 Load' }).checked).toBe(true)
  fireEvent.click(card.getByRole('checkbox', { name: 'Apply CH1 Load' }))
  expect((await savedDraft()).tool_instances.find((item: ToolInstance) => item.id === id)?.setup).toEqual({})
  click('Live')
  const button = (name: string) => card.getByRole<HTMLButtonElement>('button', { name })
  const read = () => button('Read & Drain Errors')
  const input = card.getByRole<HTMLInputElement>('textbox', { name: 'Live Resource' })
  expect(read().disabled).toBe(true)
  fireEvent.change(card.getByRole('combobox', { name: 'VISA Backend' }), { target: { value: '@py' } })
  fireEvent.click(button('List Resources'))
  await card.findByRole('combobox', { name: 'Discovered Resources' })
  expect(invoke).toHaveBeenCalledWith('list_live_resources', { toolId: 'wavegen', backend: '@py' })
  expect(input.value).toBe('')
  const address = 'TCPIP0::test::INSTR'
  fireEvent.change(input, { target: { value: address } })
  fireEvent.click(button('Save Resource'))
  await waitFor(() => expect(read().disabled).toBe(false))
  fireEvent.click(read())
  await card.findByText(/Read limit reached Yes/)
  expect(invoke).toHaveBeenCalledWith('read_and_drain_errors', { toolId: 'wavegen', instanceId: id,
    executionMode: 'live', confirmedBackend: '@py', confirmedSerial: 'fixture', confirmedResource: address, confirmedModelId: 'keysight-33510b' })
  failReload = true
  fireEvent.click(button('Save Resource'))
  await screen.findByText(/Reload failed/)
  expect(input.value).toBe(address)
  expect(read().disabled).toBe(true)
  expect(card.queryByText(/fixture/)).toBeNull()
  failReload = false
  reject = true
  fireEvent.change(input, { target: { value: 'TCPIP0::other::INSTR' } })
  fireEvent.click(button('Save Resource'))
  await screen.findByText(/Identity mismatch/)
  expect(state.resources[id]).toBe(address)
  expect(input.value).toContain('other')
  expect(read().disabled).toBe(true)
  fireEvent.click(button('Clear Resource'))
  await waitFor(() => expect(input.value).toBe(''))
}, 15000)

test('Wavegen invalidates an earlier queue report when a peer drains the same device', async () => {
  const existing = vi.mocked(invoke).getMockImplementation()!
  state.newDraft.tool_instances.push({ id: 'fg-peer', tool: 'wavegen', setup: {} })
  for (const id of ['wavegen-1', 'fg-peer']) {
    state.resources[id] = 'TCPIP0::fixture::INSTR'
    state.identities[id] = { manufacturer: 'Keysight', model: '33512B', model_id: 'keysight-33512b', serial: '123', identity: null }
  }
  vi.mocked(invoke).mockImplementation(async (cmd, args) => cmd === 'read_and_drain_errors' ? {
    status: 'drained', entries: [{ code: '-100', message: 'Shared queue' }], error: null,
  } : existing(cmd, args))
  await mount()
  click('Live')
  const first = instance('wavegen-1')
  for (const card of [first, instance('fg-peer')]) {
    const button = card.getByRole<HTMLButtonElement>('button', { name: 'Read & Drain Errors' })
    await waitFor(() => expect(button.disabled).toBe(false))
    fireEvent.click(button)
    await card.findByText(/Shared queue/)
  }
  expect(first.queryByText(/Shared queue/)).toBeNull()
})

function renderWavegenSetup(initial: WavegenSetup, language: 'en' | 'zh-TW' = 'en') {
  const changes = vi.fn()
  function Harness() {
    const [value, setValue] = useState(initial)
    return <WavegenSetupFields value={value} disabled={false} executionMode="simulate"
      executableKey="wavegen.exe" onChange={next => { changes(next); setValue(next) }} />
  }
  const view = render(<I18nProvider initialLanguage={language}><Harness /></I18nProvider>)
  return { ...view, changes, setup: () => changes.mock.calls.at(-1)?.[0] as WavegenSetup | undefined }
}

test('Wavegen Output Setup expands to channel forms with greyed unchecked fields', async () => {
  vi.mocked(invoke).mockResolvedValue({ capabilities: { channel_count: 2 } })
  const { changes, setup } = renderWavegenSetup({})
  const toggle = screen.getByRole<HTMLButtonElement>('button', { name: 'Expand Output Setup' })
  expect(toggle.getAttribute('aria-expanded')).toBe('false')
  expect(screen.queryByRole('checkbox', { name: 'Apply CH1 Load' })).toBeNull()
  fireEvent.click(toggle)
  expect(screen.getByRole('button', { name: 'Collapse Output Setup' }).getAttribute('aria-expanded')).toBe('true')
  await screen.findByRole('checkbox', { name: 'Apply CH1 Load' })
  expect(screen.getByRole('region', { name: 'CH1' })).toBeTruthy()
  expect(screen.getByRole('region', { name: 'CH2' })).toBeTruthy()
  expect(screen.queryAllByRole('columnheader')).toHaveLength(0)
  const apply = (name: string) => screen.getByRole<HTMLInputElement>('checkbox', { name })
  const spin = (name: string) => screen.getByRole<HTMLInputElement>('spinbutton', { name })
  const combo = (name: string) => screen.getByRole<HTMLSelectElement>('combobox', { name })
  for (const channel of [1, 2]) {
    for (const field of ['Load', 'Output polarity', 'Voltage range', 'Voltage limits', 'Autorange']) {
      const box = apply(`Apply CH${channel} ${field}`)
      expect(box.checked).toBe(false)
      expect(box.disabled).toBe(false)
    }
    expect(spin(`CH${channel} Resistance (Ω)`).value).toBe('50')
    expect(spin(`CH${channel} Resistance (Ω)`).disabled).toBe(true)
    expect(combo(`CH${channel} Load type`).disabled).toBe(true)
    expect(combo(`CH${channel} Output polarity`).value).toBe('normal')
    expect(combo(`CH${channel} Output polarity`).disabled).toBe(true)
    expect(spin(`CH${channel} Lower voltage limit (V)`).value).toBe('-5')
    expect(spin(`CH${channel} Lower voltage limit (V)`).disabled).toBe(true)
    expect(spin(`CH${channel} Upper voltage limit (V)`).value).toBe('5')
    expect(spin(`CH${channel} Upper voltage limit (V)`).disabled).toBe(true)
    expect(combo(`CH${channel} Voltage limits`).value).toBe('false')
    expect(combo(`CH${channel} Voltage limits`).disabled).toBe(true)
    expect(combo(`CH${channel} Autorange`).value).toBe('true')
    expect(combo(`CH${channel} Autorange`).disabled).toBe(true)
  }
  expect(changes).not.toHaveBeenCalled()

  fireEvent.click(apply('Apply CH2 Load'))
  fireEvent.change(combo('CH2 Load type'), { target: { value: 'high-z' } })
  expect(setup()).toEqual({ output: { channels: [{ channel: 2, load: 'high-z' }] } })
  expect(spin('CH2 Resistance (Ω)').disabled).toBe(true)
  expect(spin('CH2 Resistance (Ω)').value).toBe('')
  expect(spin('CH2 Resistance (Ω)').placeholder).toBe('—')

  fireEvent.click(apply('Apply CH1 Load'))
  expect(spin('CH1 Resistance (Ω)').disabled).toBe(false)
  expect(combo('CH1 Load type').disabled).toBe(false)
  fireEvent.change(combo('CH1 Load type'), { target: { value: 'high-z' } })
  expect(spin('CH1 Resistance (Ω)').disabled).toBe(true)
  expect(spin('CH1 Resistance (Ω)').value).toBe('')
  fireEvent.change(combo('CH1 Load type'), { target: { value: 'resistance' } })
  expect(spin('CH1 Resistance (Ω)').disabled).toBe(false)
  for (const value of ['50.0', '50.05', '10.0', '10.01', '1.0', '1.01']) {
    fireEvent.change(spin('CH1 Resistance (Ω)'), { target: { value } })
    expect(spin('CH1 Resistance (Ω)').value).toBe(value)
    expect(setup()?.output?.channels[0].load).toBe(Number(value))
  }
  fireEvent.change(spin('CH1 Resistance (Ω)'), { target: { value: '75' } })

  fireEvent.click(apply('Apply CH1 Output polarity'))
  expect(combo('CH1 Output polarity').disabled).toBe(false)
  fireEvent.change(combo('CH1 Output polarity'), { target: { value: 'inverted' } })

  fireEvent.click(apply('Apply CH1 Voltage range'))
  expect(setup()?.output?.channels[0]).toMatchObject({ voltage_limit_low: -5, voltage_limit_high: 5 })
  fireEvent.change(spin('CH1 Lower voltage limit (V)'), { target: { value: '0' } })
  expect(screen.getByRole('alert').textContent).toContain('CH1: When changing load and both limits')

  fireEvent.click(apply('Apply CH1 Voltage limits'))
  expect(combo('CH1 Voltage limits').value).toBe('false')
  expect(screen.queryByRole('alert')).toBeNull()
  fireEvent.click(apply('Apply CH1 Autorange'))
  fireEvent.change(combo('CH1 Autorange'), { target: { value: 'false' } })
  expect(setup()).toEqual({ output: { channels: [
    { channel: 1, load: 75, polarity: 'inverted', voltage_limit_low: 0, voltage_limit_high: 5,
      voltage_limits_enabled: false, autorange_enabled: false },
    { channel: 2, load: 'high-z' },
  ] } })

  const callsBeforeToggle = changes.mock.calls.length
  fireEvent.click(screen.getByRole('button', { name: 'Collapse Output Setup' }))
  fireEvent.click(screen.getByRole('button', { name: 'Expand Output Setup' }))
  expect(changes).toHaveBeenCalledTimes(callsBeforeToggle)
  expect(apply('Apply CH1 Load').checked).toBe(true)
  expect(spin('CH1 Resistance (Ω)').value).toBe('75')
  expect(combo('CH2 Load type').value).toBe('high-z')

  fireEvent.click(apply('Apply CH1 Output polarity'))
  expect(combo('CH1 Output polarity').disabled).toBe(true)
  expect(combo('CH1 Output polarity').value).toBe('normal')
  expect(setup()?.output?.channels[0]).not.toHaveProperty('polarity')
  for (const field of ['Load', 'Voltage range', 'Voltage limits', 'Autorange']) fireEvent.click(apply(`Apply CH1 ${field}`))
  expect(setup()).toEqual({ output: { channels: [{ channel: 2, load: 'high-z' }] } })
  fireEvent.click(apply('Apply CH2 Load'))
  expect(setup()).toEqual({})
  expect(spin('CH1 Resistance (Ω)').disabled).toBe(true)
  expect(spin('CH1 Resistance (Ω)').value).toBe('50')
})

test('Wavegen Output Setup keeps unsupported channel data and shows capability errors while collapsed', async () => {
  vi.mocked(invoke).mockResolvedValue({ capabilities: { channel_count: 1 } })
  const single = renderWavegenSetup({})
  fireEvent.click(screen.getByRole('button', { name: 'Expand Output Setup' }))
  await screen.findByRole('checkbox', { name: 'Apply CH1 Load' })
  expect(screen.queryByRole('checkbox', { name: 'Apply CH2 Load' })).toBeNull()
  single.unmount()

  const existing = renderWavegenSetup({ output: { channels: [
    { channel: 2, polarity: 'inverted' }, { channel: 1, load: 50 },
  ] } })
  expect(screen.getByRole('button', { name: 'Expand Output Setup' }).getAttribute('aria-expanded')).toBe('false')
  expect((await screen.findByRole('alert')).textContent).toContain('CH2: The selected model does not support')
  fireEvent.click(screen.getByRole('button', { name: 'Expand Output Setup' }))
  expect(screen.getAllByRole('alert')).toHaveLength(1)
  expect(screen.getByRole<HTMLInputElement>('checkbox', { name: 'Apply CH2 Output polarity' }).checked).toBe(true)
  expect(screen.getByRole<HTMLSelectElement>('combobox', { name: 'CH2 Output polarity' }).value).toBe('inverted')
  expect(existing.changes).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('checkbox', { name: 'Apply CH2 Output polarity' }))
  expect(existing.setup()).toEqual({ output: { channels: [{ channel: 1, load: 50 }] } })
  existing.unmount()

  vi.mocked(invoke).mockRejectedValue(new Error('capability boom'))
  const failed = renderWavegenSetup({ output: { channels: [{ channel: 1, load: 50 }] } })
  expect((await screen.findByRole('alert')).textContent).toContain('capability boom')
  expect(screen.getByRole('button', { name: 'Expand Output Setup' }).getAttribute('aria-expanded')).toBe('false')
  fireEvent.click(screen.getByRole('button', { name: 'Expand Output Setup' }))
  const load = screen.getByRole<HTMLInputElement>('checkbox', { name: 'Apply CH1 Load' })
  expect(load.checked).toBe(true)
  expect(load.disabled).toBe(true)
  expect(failed.changes).not.toHaveBeenCalled()
})

test('Wavegen Output Setup warnings stay visible while collapsed without duplicating on expand', async () => {
  vi.mocked(invoke).mockResolvedValue({ capabilities: { channel_count: 2 } })
  const warned = renderWavegenSetup({ output: { channels: [
    { channel: 1, voltage_limit_low: -5 },
    { channel: 2, load: 50, voltage_limit_low: -5, voltage_limit_high: 5 },
  ] } })
  const alerts = () => screen.getAllByRole('alert').map(alert => alert.textContent)
  expect(alerts()).toEqual([
    'CH1: Enter both voltage limits together. Both are required to enable limits.',
    'CH2: When changing load and both limits, specify whether to enable limits.',
  ])
  fireEvent.click(screen.getByRole('button', { name: 'Expand Output Setup' }))
  await screen.findByRole('checkbox', { name: 'Apply CH1 Voltage range' })
  expect(alerts()).toHaveLength(2)
  expect(screen.getByRole<HTMLInputElement>('checkbox', { name: 'Apply CH1 Voltage range' }).checked).toBe(true)
  expect(screen.getByRole<HTMLInputElement>('spinbutton', { name: 'CH1 Upper voltage limit (V)' }).value).toBe('')
  expect(warned.changes).not.toHaveBeenCalled()
  fireEvent.change(screen.getByRole('spinbutton', { name: 'CH1 Upper voltage limit (V)' }), { target: { value: '5' } })
  expect(alerts()).toEqual([
    'CH2: When changing load and both limits, specify whether to enable limits.',
  ])
  const low = screen.getByRole<HTMLInputElement>('spinbutton', { name: 'CH1 Lower voltage limit (V)' })
  const high = screen.getByRole<HTMLInputElement>('spinbutton', { name: 'CH1 Upper voltage limit (V)' })
  for (const input of [low, high]) {
    const other = input === low ? high : low
    const previous = other.value
    fireEvent.change(input, { target: { value: '' } })
    expect(warned.setup()?.output?.channels[0][input === low ? 'voltage_limit_low' : 'voltage_limit_high']).toBeNull()
    expect(screen.getByRole<HTMLInputElement>('checkbox', { name: 'Apply CH1 Voltage range' }).checked).toBe(true)
    expect(alerts()[0]).toContain('CH1: Enter both voltage limits together')
    for (const value of ['-0', '-0.0', '-0.05', '0', '0.05']) {
      fireEvent.change(input, { target: { value } })
      expect(input.value).toBe(value)
      expect(other.value).toBe(previous)
      expect(alerts()).toEqual(['CH2: When changing load and both limits, specify whether to enable limits.'])
    }
    fireEvent.change(input, { target: { value: input === low ? '-5' : '5' } })
  }
  fireEvent.click(screen.getByRole('button', { name: 'Collapse Output Setup' }))
  expect(alerts()).toHaveLength(1)
  expect(warned.setup()).toEqual({ output: { channels: [
    { channel: 1, voltage_limit_low: -5, voltage_limit_high: 5 },
    { channel: 2, load: 50, voltage_limit_low: -5, voltage_limit_high: 5 },
  ] } })
  warned.unmount()

  const blank = renderWavegenSetup({ output: { channels: [
    { channel: 1, voltage_limit_low: null, voltage_limit_high: 0, voltage_limits_enabled: false },
    { channel: 2, voltage_limit_low: null, voltage_limit_high: null, voltage_limits_enabled: true },
  ] } })
  expect(alerts()).toEqual([
    'CH1: Enter both voltage limits together. Both are required to enable limits.',
    'CH2: Enter both voltage limits together. Both are required to enable limits.',
  ])
  expect(blank.changes).not.toHaveBeenCalled()
  blank.unmount()

  const quiet = renderWavegenSetup({ output: { channels: [{ channel: 1, load: 50 }] } })
  expect(screen.queryByRole('alert')).toBeNull()
  quiet.unmount()

  renderWavegenSetup({ output: { channels: [{ channel: 1, voltage_limit_high: 5 }] } }, 'zh-TW')
  expect(screen.getByRole('alert').textContent).toContain('CH1: 電壓上下限須成對設定')
})

test('Wavegen Output Setup model change rejects delayed and incomplete capability data without losing settings', async () => {
  const pending = new Map<string, (v: unknown) => void>()
  vi.mocked(invoke).mockImplementation(async (cmd, params) => {
    if (cmd !== 'get_wavegen_capabilities') throw Error(cmd)
    return new Promise(resolve => pending.set(String((params as { modelId: string }).modelId), resolve))
  })
  let value: WavegenSetup = { output: { channels: [{ channel: 2, load: 600 }] } }
  let model = 'keysight-33512b'
  let disabled = false
  const changed = vi.fn()
  const view = () => <I18nProvider initialLanguage="en"><WavegenSetupFields value={value}
    executionMode="simulate" modelId={model} executableKey="wavegen.exe" disabled={disabled}
    onChange={next => { value = next; changed(next); rendered.rerender(view()) }} /></I18nProvider>
  const rendered = render(view())
  fireEvent.click(screen.getByRole('button', { name: 'Expand Output Setup' }))
  await waitFor(() => expect(pending.get(model)).toBeTruthy())
  model = 'keysight-33521b'
  rendered.rerender(view())
  await waitFor(() => expect(pending.get(model)).toBeTruthy())
  await act(async () => pending.get(model)?.({ capabilities: { channel_count: 1 } }))
  expect(screen.getByRole('alert').textContent).toContain('CH2:')
  await act(async () => pending.get('keysight-33512b')?.({ capabilities: { channel_count: 2 } }))
  expect(screen.getByRole('alert').textContent).toContain('CH2:')
  expect(screen.getByRole<HTMLInputElement>('spinbutton', { name: 'CH2 Resistance (Ω)' }).value).toBe('600')
  expect(changed).not.toHaveBeenCalled()

  model = 'keysight-33510b'
  rendered.rerender(view())
  await waitFor(() => expect(pending.get(model)).toBeTruthy())
  await act(async () => pending.get(model)?.({ capabilities: {} }))
  expect(screen.getByRole('alert').textContent).toContain('Invalid Wavegen options')
  expect(screen.queryByRole('checkbox', { name: 'Apply CH1 Load' })).toBeNull()
  expect(screen.getByRole<HTMLInputElement>('spinbutton', { name: 'CH2 Resistance (Ω)' }).disabled).toBe(true)
  fireEvent.change(screen.getByRole('spinbutton', { name: 'CH2 Resistance (Ω)' }), { target: { value: '75' } })
  expect(changed).not.toHaveBeenCalled()

  model = 'keysight-33512b'
  rendered.rerender(view())
  await act(async () => pending.get(model)?.({ capabilities: { channel_count: 2 } }))
  expect(screen.queryByRole('alert')).toBeNull()
  expect(screen.getByRole<HTMLInputElement>('spinbutton', { name: 'CH2 Resistance (Ω)' }).value).toBe('600')
  disabled = true
  rendered.rerender(view())
  expect(screen.getByRole<HTMLInputElement>('spinbutton', { name: 'CH2 Resistance (Ω)' }).disabled).toBe(true)
  fireEvent.change(screen.getByRole('spinbutton', { name: 'CH2 Resistance (Ω)' }), { target: { value: '75' } })
  expect(changed).not.toHaveBeenCalled()
})

test('Wavegen Output Setup form labels render in Traditional Chinese', async () => {
  vi.mocked(invoke).mockResolvedValue({ capabilities: { channel_count: 2 } })
  renderWavegenSetup({}, 'zh-TW')
  fireEvent.click(screen.getByRole('button', { name: '展開輸出設定' }))
  await screen.findByRole('checkbox', { name: '套用 CH1 負載' })
  expect(screen.getByRole('combobox', { name: 'CH1 負載類型' })).toBeTruthy()
  expect(screen.getByRole('checkbox', { name: '套用 CH1 電壓範圍' })).toBeTruthy()
  const load = screen.getByRole<HTMLInputElement>('spinbutton', { name: 'CH1 電阻 (Ω)' })
  expect(load.value).toBe('50')
  expect(load.disabled).toBe(true)
  expect(screen.getByRole<HTMLSelectElement>('combobox', { name: 'CH1 輸出極性' }).value).toBe('normal')
})

// --- Setup collapse warnings: inner summaries and the outer card marker ---

type SetupHarnessOptions = {
  backgrounds?: BackgroundConfig[]
  executionMode?: 'simulate' | 'live'
  identities?: Record<string, { model: string | null; model_id?: string | null } | null>
  configured?: ToolInstance['tool'][]
  language?: 'en' | 'zh-TW'
  loadExecutableReady?: boolean
  onLoadSettingOperation?: (instanceId: string, command: string, onDispatched: () => void) => Promise<unknown>
  caps?: Record<string, unknown>
  failures?: string[]
  keySuffix?: string
}

function mockSetupCapabilities(options: SetupHarnessOptions = {}) {
  const defaults: Record<string, unknown> = {
    get_meters_capabilities: { model: 'Meter', model_id: 'meter', reading_memory_limit: 1000,
      trigger_modes: ['software', 'immediate', 'external', 'software-custom', 'immediate-custom', 'external-custom'],
      limits: { buffer_drain_size: { min: 1, max: 1000 }, sample_count: { min: 1, max: 1000 },
        trigger_count: { min: 1, max: 1000 } },
      measurements: [{ measurement_name: 'voltage-dc', range_values: [10, 30] },
        { measurement_name: 'current-dc', range_values: [1] }] },
    get_powers_capabilities: { model_id: 'powers', model_name: 'Powers', channels: [1],
      protection_features: { ovp_voltage: true, ocp: true, ocp_delay: false, ocp_delay_triggers: [] } },
    get_scopes_capabilities: { model_id: 'scopes', model_name: 'Scopes', analog_channels: 2,
      acquisition_modes: ['normal', 'average'], average_counts: [4, 16, 64] },
    get_wavegen_capabilities: { capabilities: { channel_count: 2 } },
    get_electronicload_capabilities: loadCapabilities,
  }
  vi.mocked(invoke).mockImplementation(async command => {
    if (options.failures?.includes(command)) throw new Error(`${command} failed`)
    if (command === "simulation_models") return options.caps?.[command] ?? []
    if (command in defaults) return options.caps?.[command] ?? defaults[command]
    throw new Error(`Unexpected command: ${command}`)
  })
}

function renderSetup(initial: ToolInstance[], options: SetupHarnessOptions = {}) {
  mockSetupCapabilities(options)
  let instances = initial
  let opts = options
  const changes = vi.fn((next: ToolInstance[]) => { instances = next })
  const view = () => <I18nProvider initialLanguage={opts.language ?? 'en'}>
    <ToolSetupEditor value={instances} steps={[]} disabled={false}
      onChange={next => { changes(next); result.rerender(view()) }}
      configuredToolTypes={opts.configured ?? [...new Set(instances.map(item => item.tool))]}
      resourceIdentities={opts.identities ?? {}} executionMode={opts.executionMode ?? 'simulate'}
      metersExecutableKey={`meters${opts.keySuffix ?? ''}.exe`} powersExecutableKey={`powers${opts.keySuffix ?? ''}.exe`}
      scopesExecutableKey={`scopes${opts.keySuffix ?? ''}.exe`}
      wavegenExecutableKey={`wavegen${opts.keySuffix ?? ''}.exe`} loadExecutableKey={`electronicload${opts.keySuffix ?? ''}.exe`}
      loadExecutableReady={opts.loadExecutableReady}
      onLoadSettingOperation={opts.onLoadSettingOperation as never}
      backgrounds={opts.backgrounds} onBackgroundsChange={vi.fn()}
      renderResource={() => null}
      renderPowersDeviceStatus={() => <p>Device status result</p>} />
  </I18nProvider>
  const result = render(view())
  return { ...result, changes, instances: () => instances,
    update: (next: ToolInstance[], nextOptions: SetupHarnessOptions = {}) => {
      instances = next; opts = { ...opts, ...nextOptions }; mockSetupCapabilities(opts); result.rerender(view())
    },
    refresh: () => result.rerender(view()) }
}

const metersInstance = (setup: Partial<Extract<ToolInstance, { tool: 'meters' }>['setup']> = {}): ToolInstance => ({
  id: 'meters-1', tool: 'meters',
  setup: { measurement: 'voltage-dc', range_mode: 'auto', manual_range: null, nplc: 1,
    auto_zero: 'on', dcv_input_impedance: null, current_terminal: null, trigger_mode: 'software', ...setup },
})
const badge = (card: ReturnType<typeof instance>) => card.queryByText(/Setup warning|設定警告/)
const visibleText = (card: ReturnType<typeof instance>, text: RegExp) => {
  const found = card.queryAllByText(text)
  return found.some(element => !isInaccessible(element))
}

test('Setup warning Meters summaries stay visible while collapsed and mark the outer card', async () => {
  // Foreground trigger conflict: inner summary, outer marker, then fixing it.
  const fg = renderSetup([metersInstance({ trigger_mode: 'immediate' })])
  let card = instance('meters-1')
  expect(card.getByRole('button', { name: 'Collapse Measurement Setup' }).getAttribute('aria-expanded')).toBe('true')
  expect(badge(card)).toBeNull()
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  expect(visibleText(card, /Foreground Meters requires Single/)).toBe(true)
  expect(badge(card)).toBeNull()
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeTruthy()
  expect(card.getByText(/Meters · Immediate · DC Voltage/)).toBeTruthy()
  fireEvent.click(card.getByRole('button', { name: 'Expand meters-1' }))
  expect(badge(card)).toBeNull()
  expect(visibleText(card, /Foreground Meters requires Single/)).toBe(true)
  fireEvent.click(card.getByRole('button', { name: 'Expand Measurement Setup' }))
  expect(card.getAllByText(/Foreground Meters requires Single/)).toHaveLength(1)
  fireEvent.change(card.getByRole('combobox', { name: 'Trigger Mode' }), { target: { value: 'software' } })
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeNull()
  fg.unmount()

  // Unsupported trigger mode, trigger-count and memory overflow, accepted risk.
  const background: BackgroundConfig[] = [{ id: 'bg-1', tool_instance_id: 'meters-1',
    live_monitor: false, limit_count: 2000 }]
  const bg = renderSetup([metersInstance({ trigger_mode: 'immediate-custom', sample_count: 2 })],
    { backgrounds: background,
      caps: { get_meters_capabilities: { model: 'Meter', model_id: 'meter', reading_memory_limit: 1000,
        trigger_modes: ['software'],
        limits: { buffer_drain_size: { min: 1, max: 1000 }, sample_count: { min: 1, max: 1000 },
          trigger_count: { min: 1, max: 1000 } },
        measurements: [{ measurement_name: 'voltage-dc', range_values: [10, 30] }] } } })
  card = instance('meters-1')
  await waitFor(() => expect(visibleText(card, /Trigger count exceeds limit/)).toBe(true))
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  for (const text of [/does not support this trigger mode/, /Trigger count exceeds limit/,
    /Reading memory exceeded/]) expect(visibleText(card, text)).toBe(true)
  expect(visibleText(card, /Memory 1,000/)).toBe(false)
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeTruthy()
  bg.update([metersInstance({ trigger_mode: 'immediate-custom', sample_count: 2,
    allow_buffer_overflow_risk: true })], { backgrounds: background })
  fireEvent.click(instance('meters-1').getByRole('button', { name: 'Expand meters-1' }))
  card = instance('meters-1')
  expect(visibleText(card, /Buffer overflow risk accepted; data may be permanently lost/)).toBe(true)
  expect(visibleText(card, /Reading memory exceeded/)).toBe(false)
  fireEvent.click(card.getByRole('button', { name: 'Expand Measurement Setup' }))
  expect(visibleText(card, /High Buffer Overflow Risk Accepted/)).toBe(true)
  expect(card.queryByText(/Buffer overflow risk accepted; data may be permanently lost/)).toBeNull()
  bg.unmount()

  // Unbounded Custom without accepted risk warns collapsed and on the card;
  // accepting keeps a warning, and a finite normal count clears the last one.
  const unboundedBackground: BackgroundConfig[] = [{ id: 'bg-1', tool_instance_id: 'meters-1',
    live_monitor: false, limit_count: null }]
  const unbounded = renderSetup([metersInstance({ trigger_mode: 'immediate-custom', sample_count: 2 })],
    { backgrounds: unboundedBackground })
  card = instance('meters-1')
  await waitFor(() => expect(visibleText(card,
    /Infinite acquisition requires Allow Buffer Overflow Risk/)).toBe(true))
  expect(card.getAllByText('Infinite acquisition requires Allow Buffer Overflow Risk.')
    .filter(element => !isInaccessible(element))).toHaveLength(1)
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  expect(visibleText(card, /Infinite acquisition requires Allow Buffer Overflow Risk/)).toBe(true)
  expect(card.getAllByText('Infinite acquisition requires Allow Buffer Overflow Risk.')
    .filter(element => !isInaccessible(element))).toHaveLength(1)
  expect(badge(card)).toBeNull()
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeTruthy()
  unbounded.update([metersInstance({ trigger_mode: 'immediate-custom', sample_count: 2,
    allow_buffer_overflow_risk: true })], { backgrounds: unboundedBackground })
  expect(badge(instance('meters-1'))).toBeTruthy()
  fireEvent.click(instance('meters-1').getByRole('button', { name: 'Expand meters-1' }))
  card = instance('meters-1')
  expect(visibleText(card, /Buffer overflow risk accepted; data may be permanently lost/)).toBe(true)
  expect(visibleText(card, /Infinite acquisition requires Allow Buffer Overflow Risk/)).toBe(false)
  fireEvent.click(card.getByRole('button', { name: 'Expand Measurement Setup' }))
  expect(visibleText(card, /High Buffer Overflow Risk Accepted/)).toBe(true)
  expect(card.queryByText(/Buffer overflow risk accepted; data may be permanently lost/)).toBeNull()
  unbounded.update([metersInstance({ trigger_mode: 'immediate-custom', sample_count: 2 })],
    { backgrounds: [{ id: 'bg-1', tool_instance_id: 'meters-1', live_monitor: false, limit_count: 10 }] })
  card = instance('meters-1')
  await waitFor(() => expect(visibleText(card, /High Buffer Overflow Risk Accepted/)).toBe(false))
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeNull()
  expect(card.queryByText('Infinite acquisition requires Allow Buffer Overflow Risk.')).toBeNull()
  unbounded.unmount()

  const unboundedZh = renderSetup([metersInstance({ trigger_mode: 'immediate-custom', sample_count: 2 })],
    { backgrounds: unboundedBackground, language: 'zh-TW' })
  card = within(screen.getByRole('button', { name: '收合 meters-1' }).closest('fieldset')!)
  fireEvent.click(card.getByRole('button', { name: '收合量測設定' }))
  await waitFor(() => expect(visibleText(card, /無限擷取需要允許緩衝區溢位風險/)).toBe(true))
  fireEvent.click(card.getByRole('button', { name: '收合 meters-1' }))
  expect(badge(card)?.textContent).toContain('設定警告')
  unboundedZh.unmount()

  // Manual range unsupported, range options failed, and the normal state.
  const range = renderSetup([metersInstance({ range_mode: 'manual', manual_range: 3 })])
  card = instance('meters-1')
  await waitFor(() => expect(card.getByRole('combobox', { name: /Manual Range/ })).toBeTruthy())
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  await waitFor(() => expect(visibleText(card, /manual range in use is not supported/)).toBe(true))
  range.unmount()

  const failed = renderSetup([metersInstance()], { failures: ['get_meters_capabilities'] })
  card = instance('meters-1')
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  await waitFor(() => expect(visibleText(card, /Supported range options could not be loaded/)).toBe(true))
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeTruthy()
  failed.unmount()

  const normal = renderSetup([metersInstance({ allow_buffer_overflow_risk: true })])
  card = instance('meters-1')
  await waitFor(() => expect(vi.mocked(invoke)).toHaveBeenCalledWith('get_meters_capabilities', expect.anything()))
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeNull()
  expect(normal.changes).not.toHaveBeenCalled()
})

test('Setup warning Meters Live without an identified model does not warn from the default profile', async () => {
  // The default profile would reject this trigger mode, trigger count,
  // reading memory and manual range, but Live has no identified model yet.
  const background: BackgroundConfig[] = [{ id: 'bg-1', tool_instance_id: 'meters-1',
    live_monitor: false, limit_count: 2000 }]
  const setup = { trigger_mode: 'immediate-custom' as const, sample_count: 2,
    range_mode: 'manual' as const, manual_range: 3 }
  const caps = { get_meters_capabilities: { model: 'Meter', model_id: 'meter',
    reading_memory_limit: 1000, trigger_modes: ['software'],
    limits: { buffer_drain_size: { min: 1, max: 1000 }, sample_count: { min: 1, max: 1000 },
      trigger_count: { min: 1, max: 1000 } },
    measurements: [{ measurement_name: 'voltage-dc', range_values: [10, 30] }] } }
  const modelWarnings = [/does not support this trigger mode/, /Trigger count exceeds limit/,
    /Reading memory exceeded/, /manual range in use is not supported/]
  const live = renderSetup([metersInstance(setup)],
    { backgrounds: background, caps, executionMode: 'live', identities: {} })
  let card = instance('meters-1')
  await waitFor(() => expect(visibleText(card, /Memory 1,000/)).toBe(true))
  for (const text of modelWarnings) expect(visibleText(card, text)).toBe(false)
  expect(card.queryByText(/unsupported; preserved/)).toBeNull()
  // Trigger options keep their disabled state but must not claim the
  // default profile makes them unsupported before identification.
  const triggerSelect = card.getByRole('combobox', { name: 'Trigger Mode' }) as HTMLSelectElement
  expect([...triggerSelect.options].map(option => option.textContent)
    .some(text => text?.includes('unsupported by'))).toBe(false)
  expect(triggerSelect.selectedOptions[0].textContent).toBe('Immediate Custom')
  expect([...triggerSelect.options].find(option => option.value === 'immediate')?.disabled).toBe(true)
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  for (const text of modelWarnings) expect(visibleText(card, text)).toBe(false)
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeNull()

  // Once the model is identified the same settings warn again.
  live.update([metersInstance(setup)], { backgrounds: background, caps, executionMode: 'live',
    identities: { 'meters-1': { model: 'Meter', model_id: 'meter' } } })
  fireEvent.click(instance('meters-1').getByRole('button', { name: 'Expand meters-1' }))
  card = instance('meters-1')
  await waitFor(() => expect(visibleText(card, /Trigger count exceeds limit/)).toBe(true))
  for (const text of modelWarnings) expect(visibleText(card, text)).toBe(true)
  const identifiedTrigger = card.getByRole('combobox', { name: 'Trigger Mode', hidden: true }) as HTMLSelectElement
  expect(identifiedTrigger.selectedOptions[0].textContent).toBe('Immediate Custom (unsupported by Meter)')
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeTruthy()
  live.unmount()

  // Simulation keeps the unsupported suffix, and the Traditional Chinese
  // suffix is gated the same way in Live without an identified model.
  const sim = renderSetup([metersInstance(setup)], { backgrounds: background, caps })
  card = instance('meters-1')
  await waitFor(() => expect(visibleText(card, /Trigger count exceeds limit/)).toBe(true))
  const simTrigger = card.getByRole('combobox', { name: 'Trigger Mode' }) as HTMLSelectElement
  expect(simTrigger.selectedOptions[0].textContent).toBe('Immediate Custom (unsupported by Meter)')
  sim.unmount()

  const zh = renderSetup([metersInstance(setup)],
    { backgrounds: background, caps, executionMode: 'live', identities: {}, language: 'zh-TW' })
  card = within(screen.getByRole('button', { name: '收合 meters-1' }).closest('fieldset')!)
  await waitFor(() => expect(visibleText(card, /記憶體 1,000/)).toBe(true))
  const zhTrigger = card.getByRole('combobox', { name: '觸發模式' }) as HTMLSelectElement
  expect([...zhTrigger.options].map(option => option.textContent)
    .some(text => text?.includes('不支援'))).toBe(false)
  expect(zhTrigger.selectedOptions[0].textContent).toBe('立即自訂')
  zh.unmount()

  // A failed default-profile query does not warn either, while the
  // independent unbounded Custom warning still does.
  const unboundedBackground: BackgroundConfig[] = [{ id: 'bg-1', tool_instance_id: 'meters-1',
    live_monitor: false, limit_count: null }]
  const failed = renderSetup([metersInstance(setup)],
    { backgrounds: unboundedBackground, executionMode: 'live', identities: {},
      failures: ['get_meters_capabilities'] })
  card = instance('meters-1')
  await waitFor(() => expect(visibleText(card,
    /Infinite acquisition requires Allow Buffer Overflow Risk/)).toBe(true))
  expect(visibleText(card, /Supported range options could not be loaded/)).toBe(false)
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  expect(visibleText(card, /Supported range options could not be loaded/)).toBe(false)
  expect(visibleText(card, /Infinite acquisition requires Allow Buffer Overflow Risk/)).toBe(true)
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeTruthy()
  failed.unmount()

  // Accepted overflow risk and the foreground conflict are independent of
  // the model and keep warning in Live without an identified model.
  const accepted = renderSetup([metersInstance({ ...setup, allow_buffer_overflow_risk: true })],
    { backgrounds: unboundedBackground, executionMode: 'live', identities: {} })
  card = instance('meters-1')
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  await waitFor(() => expect(visibleText(card,
    /Buffer overflow risk accepted; data may be permanently lost/)).toBe(true))
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeTruthy()
  accepted.unmount()

  const fg = renderSetup([metersInstance({ trigger_mode: 'immediate' })],
    { executionMode: 'live', identities: {} })
  card = instance('meters-1')
  fireEvent.click(card.getByRole('button', { name: 'Collapse Measurement Setup' }))
  expect(visibleText(card, /Foreground Meters requires Single/)).toBe(true)
  fireEvent.click(card.getByRole('button', { name: 'Collapse meters-1' }))
  expect(badge(card)).toBeTruthy()
  fg.unmount()
})

test('Setup warning Powers protection summaries integrate channels and mark the outer card', async () => {
  const setup = { protection: { channels: [
    { channel: 1, ovp_voltage: 0, ocp: 'off' as const, ocp_delay: 0, ocp_delay_trigger: 'setting-change' as const },
    { channel: 2, ocp: 'on' as const },
    { channel: 3, ovp_voltage: 5 },
  ] } }
  const view = renderSetup([{ id: 'powers-1', tool: 'powers', setup }])
  const card = instance('powers-1')
  expect(card.getByRole('button', { name: 'Expand Protection Setup' }).getAttribute('aria-expanded')).toBe('false')
  await waitFor(() => expect(visibleText(card, /Unsupported channels: CH2, CH3/)).toBe(true))
  expect(visibleText(card, /CH1: unsupported settings \(OCP Delay \(s\), OCP Delay Trigger\)/)).toBe(true)
  expect(card.queryByText(/CH2: unsupported settings/)).toBeNull()
  expect(isInaccessible(card.getByText('Device status result'))).toBe(true)
  fireEvent.click(card.getByRole('button', { name: 'Collapse powers-1' }))
  expect(badge(card)).toBeTruthy()
  fireEvent.click(card.getByRole('button', { name: 'Expand powers-1' }))
  expect(badge(card)).toBeNull()
  fireEvent.click(card.getByRole('button', { name: 'Expand Protection Setup' }))
  expect(card.queryByText(/Unsupported channels:/)).toBeNull()
  expect(card.queryByText(/CH1: unsupported settings/)).toBeNull()
  expect(visibleText(card, /Device status result/)).toBe(true)
  expect(card.getAllByText(/Unsupported by the current model; existing value preserved/).length).toBeGreaterThan(0)
  // Editing the settings down to supported ones clears the marker.
  view.update([{ id: 'powers-1', tool: 'powers',
    setup: { protection: { channels: [{ channel: 1, ocp: 'on' }] } } }])
  fireEvent.click(card.getByRole('button', { name: 'Collapse Protection Setup' }))
  await waitFor(() => expect(card.queryByText(/Unsupported channels:/)).toBeNull())
  fireEvent.click(card.getByRole('button', { name: 'Collapse powers-1' }))
  expect(badge(card)).toBeNull()
  view.unmount()

  // Capability failure reports only the failure, without derived warnings.
  const failed = renderSetup([{ id: 'powers-1', tool: 'powers', setup }],
    { failures: ['get_powers_capabilities'] })
  const failedCard = instance('powers-1')
  await waitFor(() => expect(visibleText(failedCard, /Capability unavailable\. Check the configured powers-tool/)).toBe(true))
  expect(failedCard.queryByText(/Unsupported channels:/)).toBeNull()
  expect(failedCard.queryByText(/unsupported settings/)).toBeNull()
  fireEvent.click(failedCard.getByRole('button', { name: 'Collapse powers-1' }))
  expect(badge(failedCard)).toBeTruthy()
  failed.unmount()

  // No protection configuration on the model: warns only with existing settings.
  const noProtection = { get_powers_capabilities: { model_id: 'plain', model_name: 'Plain', channels: [1],
    protection_features: { ovp_voltage: false, ocp: false, ocp_delay: false, ocp_delay_triggers: [] } } }
  const unavailable = renderSetup([{ id: 'powers-1', tool: 'powers',
    setup: { protection: { channels: [{ channel: 1, ocp: 'on' }] } } }], { caps: noProtection })
  const unavailableCard = instance('powers-1')
  await waitFor(() => expect(visibleText(unavailableCard,
    /Protection configuration is unavailable for the current model/)).toBe(true))
  expect(unavailableCard.queryByText(/unsupported settings/)).toBeNull()
  unavailable.unmount()
  const unconfigured = renderSetup([{ id: 'powers-1', tool: 'powers', setup: {} }],
    { caps: noProtection })
  const unconfiguredCard = instance('powers-1')
  await waitFor(() => expect(vi.mocked(invoke)).toHaveBeenCalledWith('get_powers_capabilities', expect.anything()))
  fireEvent.click(unconfiguredCard.getByRole('button', { name: 'Collapse powers-1' }))
  expect(badge(unconfiguredCard)).toBeNull()
  unconfigured.unmount()

  // Live without a selected resource and while loading: no incompatibility guess.
  // Switching the capability source to a supporting model clears the warning.
  const switched = renderSetup([{ id: 'powers-1', tool: 'powers', setup }])
  await waitFor(() => expect(visibleText(instance('powers-1'), /Unsupported channels: CH2, CH3/)).toBe(true))
  switched.update([{ id: 'powers-1', tool: 'powers', setup }],
    { keySuffix: '-2', caps: { get_powers_capabilities: { model_id: 'big', model_name: 'Big',
      channels: [1, 2, 3], protection_features: { ovp_voltage: true, ocp: true, ocp_delay: true,
        ocp_delay_triggers: ['setting-change'] } } } })
  await waitFor(() => expect(instance('powers-1').queryByText(/Unsupported channels:/)).toBeNull())
  fireEvent.click(instance('powers-1').getByRole('button', { name: 'Collapse powers-1' }))
  expect(badge(instance('powers-1'))).toBeNull()
  switched.unmount()

  const live = renderSetup([{ id: 'powers-1', tool: 'powers', setup }], { executionMode: 'live' })
  const liveCard = instance('powers-1')
  expect(liveCard.queryByText(/Unsupported channels:/)).toBeNull()
  fireEvent.click(liveCard.getByRole('button', { name: 'Collapse powers-1' }))
  expect(badge(liveCard)).toBeNull()
  live.unmount()
})

test('Setup warning Scopes two sections summarize independently and share one outer marker', async () => {
  const setup = { acquisition: { acquisition_type: 'average' as const, average_count: 16 },
    channels: [{ channel: 3, coupling: 'dc' as const }, { channel: 4, probe_ratio: 10, invert: false }] }
  const caps = { get_scopes_capabilities: { model_id: 'scope', model_name: 'Scope', analog_channels: 2,
    acquisition_modes: ['normal'], average_counts: [4] } }
  const view = renderSetup([{ id: 'scopes-1', tool: 'scopes', setup }], { caps })
  const card = instance('scopes-1')
  expect(card.getByRole('button', { name: 'Expand Acquisition Setup' }).getAttribute('aria-expanded')).toBe('false')
  expect(card.getByRole('button', { name: 'Expand Channel Configuration' }).getAttribute('aria-expanded')).toBe('false')
  await waitFor(() => expect(visibleText(card, /Unsupported channels: CH3, CH4/)).toBe(true))
  expect(visibleText(card, /existing Acquisition Type preserved/)).toBe(true)
  expect(visibleText(card, /existing Average Count preserved/)).toBe(true)
  fireEvent.click(card.getByRole('button', { name: 'Collapse scopes-1' }))
  expect(card.getAllByText(/Setup warning/)).toHaveLength(1)
  fireEvent.click(card.getByRole('button', { name: 'Expand scopes-1' }))
  expect(badge(card)).toBeNull()
  fireEvent.click(card.getByRole('button', { name: 'Expand Acquisition Setup' }))
  fireEvent.click(card.getByRole('button', { name: 'Expand Channel Configuration' }))
  expect(card.queryByText(/Unsupported channels:/)).toBeNull()
  expect(card.getAllByText(/existing Acquisition Type preserved/)).toHaveLength(1)
  expect((card.getByRole('spinbutton', { name: 'Channel 4 Probe Ratio' }) as HTMLInputElement).value).toBe('10')
  // Clearing one section keeps the marker until the last warning is gone.
  view.update([{ id: 'scopes-1', tool: 'scopes',
    setup: { channels: setup.channels } }], { caps })
  fireEvent.click(card.getByRole('button', { name: 'Collapse Acquisition Setup' }))
  fireEvent.click(card.getByRole('button', { name: 'Collapse Channel Configuration' }))
  fireEvent.click(card.getByRole('button', { name: 'Collapse scopes-1' }))
  expect(badge(card)).toBeTruthy()
  view.update([{ id: 'scopes-1', tool: 'scopes', setup: {} }], { caps })
  expect(badge(instance('scopes-1'))).toBeNull()
  view.unmount()

  // Capability failure is reported once, without derived incompatibilities.
  const failed = renderSetup([{ id: 'scopes-1', tool: 'scopes', setup }],
    { failures: ['get_scopes_capabilities'] })
  const failedCard = instance('scopes-1')
  await waitFor(() => expect(visibleText(failedCard, /Capability unavailable:/)).toBe(true))
  expect(failedCard.getAllByText(/Capability unavailable:/).filter(el => !isInaccessible(el))).toHaveLength(1)
  expect(failedCard.queryByText(/Unsupported channels:/)).toBeNull()
  expect(failedCard.queryByText(/existing Acquisition Type preserved/)).toBeNull()
  fireEvent.click(failedCard.getByRole('button', { name: 'Collapse scopes-1' }))
  expect(badge(failedCard)).toBeTruthy()
  failed.unmount()

  // Unavailable acquisition information is not an unsupported setting.
  const unknown = renderSetup([{ id: 'scopes-1', tool: 'scopes', setup }],
    { caps: { get_scopes_capabilities: { model_id: 'scope', model_name: 'Scope', analog_channels: 4,
      acquisition_modes: null, average_counts: null } } })
  const unknownCard = instance('scopes-1')
  await waitFor(() => expect(visibleText(unknownCard,
    /Acquisition capability information is unavailable/)).toBe(true))
  expect(unknownCard.queryByText(/existing Acquisition Type preserved/)).toBeNull()
  expect(unknownCard.queryByText(/Unsupported channels:/)).toBeNull()
  unknown.unmount()
})

test('Setup warning Wavegen and Electronic Load report existing warnings to the outer card', async () => {
  const wave = renderSetup([{ id: 'wavegen-1', tool: 'wavegen',
    setup: { output: { channels: [{ channel: 1, voltage_limit_low: -5 }] } } }])
  let card = instance('wavegen-1')
  expect(visibleText(card, /CH1: Enter both voltage limits together/)).toBe(true)
  fireEvent.click(card.getByRole('button', { name: 'Collapse wavegen-1' }))
  expect(badge(card)).toBeTruthy()
  wave.update([{ id: 'wavegen-1', tool: 'wavegen',
    setup: { output: { channels: [{ channel: 1, voltage_limit_high: 5 }] } } }])
  expect(badge(instance('wavegen-1'))).toBeTruthy()
  wave.update([{ id: 'wavegen-1', tool: 'wavegen',
    setup: { output: { channels: [{ channel: 1, voltage_limits_enabled: true }] } } }])
  expect(badge(instance('wavegen-1'))).toBeTruthy()
  wave.update([{ id: 'wavegen-1', tool: 'wavegen',
    setup: { output: { channels: [{ channel: 1, load: 50, voltage_limit_low: -5, voltage_limit_high: 5 }] } } }])
  expect(badge(instance('wavegen-1'))).toBeTruthy()
  wave.update([{ id: 'wavegen-1', tool: 'wavegen',
    setup: { output: { channels: [{ channel: 1, load: 50 }] } } }])
  expect(badge(instance('wavegen-1'))).toBeNull()
  wave.unmount()

  // Unsupported CH2 and a capability failure coexisting with a bounds warning.
  const single = renderSetup([{ id: 'wavegen-1', tool: 'wavegen',
    setup: { output: { channels: [{ channel: 2, polarity: 'inverted' }] } } }],
    { caps: { get_wavegen_capabilities: { capabilities: { channel_count: 1 } } } })
  card = instance('wavegen-1')
  await waitFor(() => expect(visibleText(card, /CH2: The selected model does not support/)).toBe(true))
  fireEvent.click(card.getByRole('button', { name: 'Collapse wavegen-1' }))
  expect(badge(card)).toBeTruthy()
  single.unmount()

  const failed = renderSetup([{ id: 'wavegen-1', tool: 'wavegen',
    setup: { output: { channels: [{ channel: 1, voltage_limit_low: -5 }] } } }],
    { failures: ['get_wavegen_capabilities'] })
  card = instance('wavegen-1')
  await waitFor(() => expect(visibleText(card, /get_wavegen_capabilities failed/)).toBe(true))
  fireEvent.click(card.getByRole('button', { name: 'Collapse wavegen-1' }))
  expect(badge(card)).toBeTruthy()
  failed.update([{ id: 'wavegen-1', tool: 'wavegen',
    setup: { output: { channels: [{ channel: 1, voltage_limit_low: -5 }] } } }],
    { failures: [], keySuffix: '-2' })
  expect(badge(instance('wavegen-1'))).toBeTruthy()
  failed.unmount()

  // Electronic Load: only the capability failure marks the card.
  const loadFailed = renderSetup([{ id: 'load-1', tool: 'electronicload', setup: {} }],
    { failures: ['get_electronicload_capabilities'] })
  card = instance('load-1')
  await waitFor(() => expect(visibleText(card, /get_electronicload_capabilities failed/)).toBe(true))
  fireEvent.click(card.getByRole('button', { name: 'Collapse load-1' }))
  expect(badge(card)).toBeTruthy()
  loadFailed.update([{ id: 'load-1', tool: 'electronicload', setup: {} }], { failures: [], keySuffix: '-2' })
  await waitFor(() => expect(badge(instance('load-1'))).toBeNull())
  loadFailed.unmount()

  const operate = vi.fn(async () => { throw new Error('device refused') })
  const load = renderSetup([{ id: 'load-1', tool: 'electronicload', setup: {} }],
    { onLoadSettingOperation: operate })
  card = instance('load-1')
  await screen.findByText('IT8812C')
  expect(visibleText(card, /standalone|Simulation/i)).toBe(true)
  fireEvent.click(card.getByRole('button', { name: 'Expand Protection Setup' }))
  fireEvent.click(card.getByRole('button', { name: 'Protection Status' }))
  await waitFor(() => expect(visibleText(card, /device refused/)).toBe(true))
  fireEvent.click(card.getByRole('button', { name: 'Collapse load-1' }))
  expect(badge(card)).toBeNull()
  load.unmount()

  const identify = renderSetup([{ id: 'load-1', tool: 'electronicload', setup: {} }],
    { executionMode: 'live' })
  card = instance('load-1')
  fireEvent.click(card.getByRole('button', { name: 'Collapse load-1' }))
  expect(badge(card)).toBeNull()
  identify.unmount()

  const notReady = renderSetup([{ id: 'load-1', tool: 'electronicload', setup: {} }],
    { loadExecutableReady: false })
  card = instance('load-1')
  fireEvent.click(card.getByRole('button', { name: 'Collapse load-1' }))
  expect(badge(card)).toBeNull()
  notReady.unmount()
})

test('Setup warning cards stay independent across instances, deletion, ID reuse and Serial', async () => {
  const serial: ToolInstance = { id: 'serial-1', tool: 'serial', setup: {
    transport: 'tcp', baud: 9600, data_bits: 8, parity: 'none', stop_bits: 1,
    flow_control: 'none', timeout_ms: 1000, connect_timeout_ms: 3000, io_timeout_ms: 2500 } }
  const scopes: ToolInstance = { id: 'scopes-1', tool: 'scopes',
    setup: { channels: [{ channel: 4, invert: true }] } }
  const view = renderSetup([serial, scopes, { id: 'scopes-2', tool: 'scopes', setup: {} },
    metersInstance(), { id: 'powers-1', tool: 'powers', setup: {} }],
    { configured: ['serial', 'scopes', 'meters', 'powers'] })
  await waitFor(() => expect(visibleText(instance('scopes-1'), /Unsupported channels: CH4/)).toBe(true))
  for (const id of ['serial-1', 'scopes-1', 'scopes-2', 'meters-1', 'powers-1']) {
    fireEvent.click(instance(id).getByRole('button', { name: `Collapse ${id}` }))
  }
  expect(badge(instance('scopes-1'))).toBeTruthy()
  for (const id of ['serial-1', 'scopes-2', 'meters-1', 'powers-1']) expect(badge(instance(id))).toBeNull()
  const callsBefore = vi.mocked(invoke).mock.calls.length
  fireEvent.click(instance('scopes-1').getByRole('button', { name: 'Expand scopes-1' }))
  fireEvent.click(instance('scopes-1').getByRole('button', { name: 'Collapse scopes-1' }))
  view.refresh(); view.refresh()
  expect(instance('scopes-1').getAllByText(/Setup warning/)).toHaveLength(1)
  expect(vi.mocked(invoke).mock.calls.length).toBe(callsBefore)
  expect(view.changes).not.toHaveBeenCalled()
  // Delete the warned instance and reuse its ID: no inherited marker.
  fireEvent.click(instance('scopes-1').getByRole('button', { name: 'Expand scopes-1' }))
  fireEvent.click(instance('scopes-1').getByRole('button', { name: 'Remove Tool Instance' }))
  expect(screen.queryByRole('button', { name: /scopes-1/ })).toBeNull()
  fireEvent.change(screen.getByRole('combobox', { name: 'Tool type' }), { target: { value: 'scopes' } })
  fireEvent.click(screen.getByRole('button', { name: 'Add Tool Instance' }))
  const recreated = instance('scopes-1')
  fireEvent.click(recreated.getByRole('button', { name: 'Collapse scopes-1' }))
  expect(badge(instance('scopes-1'))).toBeNull()
  expect(view.instances().find(item => item.id === 'scopes-1')?.setup).toEqual({})
  // Reusing the same ID for a different tool must not inherit a marker.
  view.update(view.instances().map((item): ToolInstance => item.id === 'scopes-1'
    ? { id: 'scopes-1', tool: 'serial' as const, setup: serial.setup } : item))
  expect(badge(instance('scopes-1'))).toBeNull()
})

test('Setup warning marker renders in Traditional Chinese beside a long display name', async () => {
  const name = '非常長的示波器實例名稱用來確認窄版面不會遮擋按鈕與模式標記'
  renderSetup([{ id: 'scopes-1', tool: 'scopes', display_name: name,
    setup: { channels: [{ channel: 4, invert: true }] } }], { language: 'zh-TW' })
  const card = within(screen.getByRole('button', { name: '收合 scopes-1' }).closest('fieldset')!)
  await waitFor(() => expect(visibleText(card, /不支援的通道：CH4/)).toBe(true))
  fireEvent.click(card.getByRole('button', { name: '收合 scopes-1' }))
  expect(badge(card)?.textContent).toContain('設定警告')
  expect(card.getByText(name)).toBeTruthy()
  expect(card.getByRole('button', { name: '展開 scopes-1' }).getAttribute('aria-expanded')).toBe('false')
})

test('Setup warning resets on New Template and recomputes on Open Template with the same ID', async () => {
  await mount()
  const card = instance('scopes-1')
  await waitFor(() => expect(visibleText(card, /Unsupported channels: CH4/)).toBe(true))
  fireEvent.click(card.getByRole('button', { name: 'Collapse scopes-1' }))
  expect(badge(instance('scopes-1'))).toBeTruthy()
  const saved = await savedDraft()
  expect(saved.tool_instances).toEqual(original.tool_instances)
  click('New Template')
  tab('Setup')
  await waitFor(() => expect(screen.getByRole('button', { name: 'Collapse scopes-1' })).toBeTruthy())
  const fresh = instance('scopes-1')
  expect(badge(fresh)).toBeNull()
  await waitFor(() => expect(visibleText(fresh, /Unsupported channels: CH4/)).toBe(true))
  fireEvent.click(fresh.getByRole('button', { name: 'Collapse scopes-1' }))
  expect(badge(instance('scopes-1'))).toBeTruthy()
  state.loadedDraft = { ...structuredClone(original),
    tool_instances: original.tool_instances.map((item): ToolInstance =>
      item.id === 'scopes-1' ? { id: item.id, tool: 'scopes', setup: {} } : item) }
  click('Open Template')
  tab('Setup')
  await waitFor(() => expect(screen.getByRole('button', { name: 'Collapse scopes-1' })).toBeTruthy())
  const opened = instance('scopes-1')
  await waitFor(() => expect(opened.queryByText(/Unsupported channels:/)).toBeNull())
  fireEvent.click(opened.getByRole('button', { name: 'Collapse scopes-1' }))
  expect(badge(instance('scopes-1'))).toBeNull()
})

test('Setup warning stale capability replies do not overwrite the current model', async () => {
  const pending = new Map<string, (value: unknown) => void>()
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command !== 'get_scopes_capabilities') throw new Error(`Unexpected command: ${command}`)
    const modelId = (args as { modelId?: string }).modelId ?? 'simulate'
    return new Promise(resolve => pending.set(modelId, resolve))
  })
  let instances: ToolInstance[] = [{ id: 'scopes-1', tool: 'scopes',
    setup: { channels: [{ channel: 4, invert: true }] } }]
  let identities: Record<string, { model: string | null; model_id: string }> =
    { 'scopes-1': { model: null, model_id: 'old-model' } }
  const view = () => <ToolSetupEditor value={instances} steps={[]} disabled={false}
    onChange={next => { instances = next }} configuredToolTypes={['scopes']}
    resourceIdentities={identities} executionMode="live"
    metersExecutableKey="" powersExecutableKey="" scopesExecutableKey="scopes.exe"
    renderResource={() => null} renderPowersDeviceStatus={() => null} />
  const { rerender } = render(view())
  identities = { 'scopes-1': { model: null, model_id: 'new-model' } }
  rerender(view())
  await act(async () => {
    pending.get('new-model')?.({ analog_channels: 4, acquisition_modes: ['normal'], average_counts: [4] })
  })
  const card = instance('scopes-1')
  expect(card.queryByText(/Unsupported channels:/)).toBeNull()
  await act(async () => {
    pending.get('old-model')?.({ analog_channels: 2, acquisition_modes: ['normal'], average_counts: [4] })
  })
  expect(card.queryByText(/Unsupported channels:/)).toBeNull()
  fireEvent.click(card.getByRole('button', { name: 'Collapse scopes-1' }))
  expect(badge(card)).toBeNull()
})

test('Simulation model changes independently, persists across Live switch, and preserves a saved unsupported channel', async () => {
  const opts = {
    caps: {
      simulation_models: [
        { tool: 'powers', id: 'keysight-e36312a', name: 'Keysight E36312A' },
        { tool: 'powers', id: 'keysight-e3646a', name: 'Keysight E3646A' },
        { tool: 'electronicload', id: 'itech-it8812c', name: 'ITECH IT8812C' },
      ],
    },
  }
  const harness = renderSetup([
    { id: 'powers-1', tool: 'powers', setup: { protection: { channels: [{ channel: 3, ovp_voltage: 4 }] } } },
    { id: 'powers-2', tool: 'powers', setup: {} },
    { id: 'load-1', tool: 'electronicload', setup: {} },
  ], opts)
  const first = instance('powers-1')
  const second = instance('powers-2')
  const select = await first.findByRole<HTMLSelectElement>('combobox', { name: 'Simulation Model' })
  await waitFor(() => expect(select.value).toBe('keysight-e36312a'))
  fireEvent.change(select, { target: { value: 'keysight-e3646a' } })
  await waitFor(() => expect(select.value).toBe('keysight-e3646a'))
  expect(harness.instances()[0].setup).toEqual({ protection: { channels: [{ channel: 3, ovp_voltage: 4 }] } })
  expect(second.getByRole<HTMLSelectElement>('combobox', { name: 'Simulation Model' }).value).toBe('keysight-e36312a')
  expect(instance('load-1').getByRole<HTMLSelectElement>('combobox', { name: 'Simulation Model' }).disabled).toBe(true)
  fireEvent.click(first.getByRole('button', { name: 'Collapse powers-1' }))
  expect(first.getByText(/Powers · Keysight E3646A/)).toBeTruthy()
  harness.update(harness.instances(), { ...opts, executionMode: 'live' })
  expect(second.queryByRole('combobox', { name: 'Simulation Model' })).toBeNull()
  harness.update(harness.instances(), { ...opts, executionMode: 'simulate' })
  fireEvent.click(first.getByRole('button', { name: 'Expand powers-1' }))
  expect(first.getByRole<HTMLSelectElement>('combobox', { name: 'Simulation Model' }).value).toBe('keysight-e3646a')
})

test('out-of-order capability completion does not apply a previous simulation model or edit saved settings', async () => {
  const models = [
    { tool: 'powers', id: 'keysight-e36312a', name: 'Keysight E36312A' },
    { tool: 'powers', id: 'keysight-e3646a', name: 'Keysight E3646A' },
    { tool: 'powers', id: 'gw-instek-psm-2010', name: 'GW Instek PSM-2010' },
  ]
  const harness = renderSetup([{ id: 'powers-1', tool: 'powers', setup: { protection: { channels: [{ channel: 2, ovp_voltage: 4 }] } } }], { caps: { simulation_models: models } })
  const card = instance('powers-1')
  const select = await card.findByRole<HTMLSelectElement>('combobox', { name: 'Simulation Model' })
  await waitFor(() => expect(select.value).toBe(models[0].id))
  const resolves: Record<string, (response: unknown) => void> = {}
  vi.mocked(invoke).mockImplementation(async (cmd, args) => {
    if (cmd === 'get_powers_capabilities') return new Promise(resolve => { resolves[String((args as { modelId: string }).modelId)] = resolve })
    if (cmd === 'simulation_models') return models
    throw new Error('Unexpected command ' + cmd)
  })
  const caps = (model_id: string, channels: number[]) => ({
    model_id, model_name: model_id, channels,
    protection_features: { ovp_voltage: true, ocp: false, ocp_delay: false, ocp_delay_triggers: [] },
  })
  fireEvent.change(select, { target: { value: models[1].id } })
  await waitFor(() => expect(resolves[models[1].id]).toBeTruthy())
  fireEvent.change(select, { target: { value: models[2].id } })
  await waitFor(() => expect(resolves[models[2].id]).toBeTruthy())
  await act(async () => resolves[models[2].id](caps(models[2].id, [1])))
  await waitFor(() => expect(card.getByRole('alert').textContent).toContain('CH2'))
  await act(async () => resolves[models[1].id](caps(models[1].id, [1, 2])))
  await waitFor(() => expect(card.getByRole('alert').textContent).toContain('CH2'))
  fireEvent.click(card.getByRole('button', { name: 'Collapse powers-1' }))
  expect(card.getByText('⚠ Setup warning')).toBeTruthy()
  expect(harness.instances()[0].simulation_model_id).toBe(models[2].id)
  expect(harness.instances()[0].setup).toEqual({ protection: { channels: [{ channel: 2, ovp_voltage: 4 }] } })
  expect(harness.changes).toHaveBeenCalledTimes(2)
})

test('App saves model-only edit and sends selected model to manual operations without touching saved Live identity', async () => {
  const originalInvoke = vi.mocked(invoke).getMockImplementation()!
  const models = [
    { tool: 'powers', id: 'keysight-e36312a', name: 'Keysight E36312A' },
    { tool: 'powers', id: 'keysight-edu36311a', name: 'Keysight EDU36311A' },
  ]
  state.resources = { 'powers-1': 'USB::saved' }
  state.identities = { 'powers-1': { manufacturer: 'Keysight', model: 'E36312A', model_id: models[0].id, serial: 'S1', identity: 'saved' } }
  vi.mocked(invoke).mockImplementation(async (cmd, args) => {
    if (cmd === 'simulation_models') return models
    if (cmd === 'read_and_drain_errors') return { status: 'queue_empty', entries: [], error: null }
    return originalInvoke(cmd, args)
  })
  await mount()
  const power = instance('powers-1')
  const selector = await power.findByRole<HTMLSelectElement>('combobox', { name: 'Simulation Model' })
  await waitFor(() => expect(selector.value).toBe(models[0].id))
  const before = calls().length
  fireEvent.change(selector, { target: { value: models[1].id } })
  await waitFor(() => expect(calls()).toContainEqual(['get_powers_capabilities', { modelId: models[1].id, executionMode: 'simulate' }]))
  expect(calls().slice(before).some(([cmd]) => ['refresh_powers_status', 'clear_powers_protection', 'read_and_drain_errors', 'set_live_resource', 'list_live_resources'].includes(cmd))).toBe(false)
  fireEvent.click(power.getByRole('button', { name: 'Expand Protection Setup' }))
  const refresh = power.getByRole<HTMLButtonElement>('button', { name: 'Refresh Status' })
  await waitFor(() => expect(refresh.disabled).toBe(false))
  fireEvent.click(refresh)
  await waitFor(() => expect(calls()).toContainEqual(['refresh_powers_status', { instanceId: 'powers-1', executionMode: 'simulate', simulationModelId: models[1].id }]))
  await waitFor(() => expect(refresh.disabled).toBe(false))
  fireEvent.click(power.getByRole('button', { name: 'Read & Drain Errors' }))
  await waitFor(() => expect(calls()).toContainEqual(['read_and_drain_errors', { toolId: 'powers', instanceId: 'powers-1', executionMode: 'simulate', simulationModelId: models[1].id }]))
  await power.findByText(/Queue empty/i)
  click('Live')
  expect(power.queryByRole('combobox', { name: 'Simulation Model' })).toBeNull()
  expect(power.getByRole<HTMLInputElement>('textbox', { name: 'Live Resource' }).value).toBe('USB::saved')
  const saved = await savedDraft()
  expect(saved.tool_instances[0]).toEqual({ ...original.tool_instances[0], simulation_model_id: models[1].id })
  expect(saved.tool_instances[1]).toEqual(original.tool_instances[1])
  click('Simulation')
  expect(power.getByRole<HTMLSelectElement>('combobox', { name: 'Simulation Model' }).value).toBe(models[1].id)
  expect(power.queryByText(/Queue empty/i)).toBeNull()
})

test('saved Scopes Background measurement warns while collapsed and is retained', async () => {
  const options = { caps: {
    simulation_models: [
      { tool: 'scopes', id: 'keysight-dsox4024a', name: 'Keysight DSOX4024A' },
      { tool: 'scopes', id: 'tektronix-tbs1052b', name: 'Tektronix TBS1052B' },
    ],
    get_scopes_capabilities: { model_id: 'tektronix-tbs1052b', analog_channels: 2,
      acquisition_modes: ['normal'], average_counts: null, direct_measurement_items: ['vpp'] },
  }, backgrounds: [{ id: 'background-1', tool_instance_id: 'scopes-1', live_monitor: false,
    limit_count: 5, scopes_measurements: [{ id: 'vpp', channel: 4, item: 'vpp' }], scopes_interval_seconds: 1 }] }
  const setup: ToolInstance = { id: 'scopes-1', tool: 'scopes', simulation_model_id: 'tektronix-tbs1052b', setup: {} }
  const harness = renderSetup([setup], options)
  const card = instance('scopes-1')
  await card.findByText(/saved Background measurement is unsupported/)
  fireEvent.click(card.getByRole('button', { name: 'Collapse scopes-1' }))
  expect(card.getByText('⚠ Setup warning')).toBeTruthy()
  fireEvent.click(card.getByRole('button', { name: 'Expand scopes-1' }))
  fireEvent.click(card.getByRole('button', { name: 'Expand Background Streaming' }))
  const channel = card.getByRole<HTMLSelectElement>('combobox', { name: "Measurement 1 channel" })
  expect(channel.value).toBe('4')
  expect(channel.selectedOptions[0].disabled).toBe(true)
  expect(harness.changes).not.toHaveBeenCalled()
})

test('Scopes same-card setup and background share one capability query and refresh independently of path', async () => {
  vi.clearAllMocks()
  const tools:ToolInstance[]=[{id:'scopes-1',tool:'scopes',setup:{}}]
  const background:BackgroundConfig={id:'background-1',tool_instance_id:'scopes-1',live_monitor:true,limit_count:1,
    scopes_measurements:[{id:'a',channel:1,item:'vpp'}],scopes_interval_seconds:1}
  const view=renderSetup(tools,{backgrounds:[background]})
  const called=()=>vi.mocked(invoke).mock.calls.filter(([command])=>command==='get_scopes_capabilities')
  await waitFor(()=>expect(called()).toHaveLength(1))
  fireEvent.click(instance('scopes-1').getByRole('button',{name:'Expand Background Streaming'}))
  await waitFor(()=>expect(called()).toHaveLength(1))
  view.update(tools,{keySuffix:'-refresh'})
  await waitFor(()=>expect(called()).toHaveLength(2))
  view.unmount()
})

function capabilityRequestQueue() {
  const pending: Array<{ resolve: (x: unknown) => void; reject: (x: unknown) => void }> = []
  vi.mocked(invoke).mockImplementation(() => new Promise((resolve, reject) => pending.push({ resolve, reject })))
  return pending
}

test('a return to Scopes model A must not use old capabilities while a fresh query is pending', async () => {
  const q = capabilityRequestQueue()
  const caps = (n: number) => ({ analog_channels: n, acquisition_modes: ['normal'], average_counts: [4] })
  const view = (modelId: string) => {
    const input = { modelId, executionMode: 'live' as const, scopesExecutableKey: 'scope.exe' }
    return <ScopesCapabilityProvider input={input}><ScopesSetupFields {...input}
      value={{ channels: [{ channel: 4, invert: true }] }} onChange={vi.fn()} /></ScopesCapabilityProvider>
  }
  const { rerender } = render(view('A'))
  await act(async () => q[0].resolve(caps(4)))
  fireEvent.click(screen.getByRole('button', { name: 'Expand Channel Configuration' }))
  const control = () => screen.getByRole<HTMLSelectElement>('combobox', { name: 'Channel 4 Waveform Invert' })
  expect(control().disabled).toBe(false)
  rerender(view('B'))
  await waitFor(() => expect(q).toHaveLength(2))
  expect(control().disabled).toBe(true)
  rerender(view('A'))
  await waitFor(() => expect(q).toHaveLength(3))
  expect(control().disabled).toBe(true)
  await act(async () => q[1].resolve(caps(2)))
  expect(control().disabled).toBe(true)
  await act(async () => q[2].reject(new Error('A refreshed unavailable')))
  expect(control().disabled).toBe(true)
  expect(screen.getAllByText(/A refreshed unavailable/).length).toBeGreaterThan(0)
})

test('a return to Powers model A must not use old protection capabilities while a fresh query is pending', async () => {
  const q = capabilityRequestQueue()
  const caps = (channels: number[]) => ({ channels,
    protection_features: { ovp_voltage: true, ocp: true, ocp_delay: false, ocp_delay_triggers: [] } })
  const view = (modelId: string) => <PowersSetupFields modelId={modelId} executionMode="live" powersExecutableKey="power.exe"
    value={{ protection: { channels: [{ channel: 3, ocp: 'on' }] } }} onChange={vi.fn()} />
  const { rerender } = render(view('A'))
  await act(async () => q[0].resolve(caps([1, 2, 3])))
  fireEvent.click(screen.getByRole('button', { name: 'Expand Protection Setup' }))
  const control = () => screen.getByRole<HTMLSelectElement>('combobox', { name: 'Channel 3 OCP' })
  expect(control().disabled).toBe(false)
  rerender(view('B'))
  await waitFor(() => expect(q).toHaveLength(2))
  expect(control().disabled).toBe(true)
  rerender(view('A'))
  await waitFor(() => expect(q).toHaveLength(3))
  expect(control().disabled).toBe(true)
  await act(async () => q[1].resolve(caps([1, 2])))
  expect(control().disabled).toBe(true)
  await act(async () => q[2].reject(new Error('A refreshed unavailable')))
  expect(control().disabled).toBe(true)
})

test('Scopes Error Queue capability return A cannot enable a stale read while replacement is pending', async () => {
  const q = capabilityRequestQueue()
  const onRead = vi.fn()
  const view = (model: string, key = 'scope.exe', mode: 'live' | 'simulate' = 'live') => <ErrorQueueSetup tool="scopes"
    instanceId="scopes-1" executionMode={mode} savedResource="USB::probe" savedModelId={model}
    simulationModelId={model} executableKey={key} toolRefreshRevision={1} bindingKey={model}
    available disabled={false} onRead={onRead}><span>Resource editor</span></ErrorQueueSetup>
  const { rerender } = render(view('A'))
  const button = () => screen.getByRole<HTMLButtonElement>('button', { name: 'Read & Drain Errors' })
  await act(async () => q[0].resolve({ check_error_supported: true }))
  expect(button().disabled).toBe(false)
  rerender(view('B'))
  await waitFor(() => expect(q).toHaveLength(2))
  expect(button().disabled).toBe(true)
  rerender(view('A'))
  await waitFor(() => expect(q).toHaveLength(3))
  expect(button().disabled).toBe(true)
  await act(async () => q[1].resolve({ check_error_supported: true }))
  expect(button().disabled).toBe(true)
  await act(async () => q[2].resolve({ check_error_supported: true }))
  expect(button().disabled).toBe(false)
  rerender(view('A', 'other.exe'))
  await waitFor(() => expect(q).toHaveLength(4))
  rerender(view('A'))
  await waitFor(() => expect(q).toHaveLength(5))
  expect(button().disabled).toBe(true)
  await act(async () => q[3].resolve({ check_error_supported: true }))
  expect(button().disabled).toBe(true)
  await act(async () => q[4].reject(new Error('new query failed')))
  expect(button().disabled).toBe(true)
  expect(onRead).not.toHaveBeenCalled()
})
