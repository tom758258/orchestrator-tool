import { fireEvent, render, screen, within, waitFor } from '@testing-library/react'
import { expect, test, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import loadCapabilities from '../../../tests/fixtures/electronicload/capabilities.json'
import App from '../src/App'
import ProcessEditor from '../src/ProcessEditor'
import { useState } from 'react'
import InputValueEditor, { ExpressionOperandEditor } from '../src/InputValueEditor'
import { I18nProvider } from '../src/i18n/I18nProvider'
import WavegenActionEditor from '../src/WavegenActionEditor'
import type { InteractionStep, ProcessStep, ToolActionStep, WorkflowStep } from '../src/workflow'
import { InteractionEditor } from '../src/InteractionEditor'
import { createToolConfigurationFixture } from './support/toolConfigurationFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(), Channel: class {} }))
vi.mock('@tauri-apps/api/app', () => ({ getVersion: async () => '0.2.0' }))
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ setTheme: async () => {} }) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn(), open: vi.fn(), save: vi.fn() }))

const { state, original, backgroundMeter, toolStatus, click, tab, savedDraft, serialBackgroundDraft } = createToolConfigurationFixture()

test('Step ID editor rejects invalid names, supports cancel, and updates BG Command references on save', async () => {
  const command: WorkflowStep = { type: 'bg-interaction', id: 'send', background_id: 'background-1', timeout_ms: null,
    operation: { kind: 'command', command: 'software-trigger', wait_for_completion: false } }
  const result: WorkflowStep = { type: 'bg-interaction', id: 'get', background_id: 'background-1', timeout_ms: null,
    operation: { kind: 'get-command-result', source_step: 'send' } }
  state.newDraft = { ...original, tool_instances: [{ ...backgroundMeter, setup: { ...backgroundMeter.setup, trigger_mode: 'software' } }],
    backgrounds: [{ id: 'background-1', tool_instance_id: 'meters-1', live_monitor: false, limit_count: 1, command_trigger: true }],
    workflow: { interaction: { enabled: true, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } }, steps: [command, result] } }
  render(<App />)
  await screen.findByRole('button', { name: 'Expand meters details' })
  tab('Workflow')
  fireEvent.click(screen.getByRole('button', { name: /Step 1.*send/ }))
  click('Edit Step ID')
  const idField = screen.getByRole('textbox', { name: 'Step ID' }) as HTMLInputElement
  fireEvent.change(idField, { target: { value: 'Invalid ID' } })
  click('Save Step ID')
  expect(screen.getByText('Use lowercase letters, digits, and single hyphens between segments.')).toBeTruthy()
  fireEvent.change(idField, { target: { value: 'get' } })
  click('Save Step ID')
  expect(screen.getByText('Step ID must be unique across the entire Workflow.')).toBeTruthy()
  fireEvent.change(idField, { target: { value: 'temporary-id' } })
  fireEvent.keyDown(idField, { key: 'Escape' })
  expect(screen.queryByRole('textbox', { name: 'Step ID' })).toBeNull()
  expect(screen.getByRole('button', { name: /Step 1.*send/ }).getAttribute('aria-pressed')).toBe('true')
  click('Edit Step ID')
  const changed = screen.getByRole('textbox', { name: 'Step ID' })
  fireEvent.change(changed, { target: { value: 'send-renamed' } })
  fireEvent.keyDown(changed, { key: 'Enter' })
  expect(screen.getByRole('button', { name: /Step 1.*send-renamed/ }).getAttribute('aria-pressed')).toBe('true')
  fireEvent.click(screen.getByRole('button', { name: /Step 2.*get/ }))
  expect((screen.getByLabelText('Source BG Command Step') as HTMLSelectElement).value).toBe('send-renamed')
  const saved = await savedDraft()
  expect(saved.workflow.steps[0].id).toBe('send-renamed')
  expect(saved.workflow.steps[1].operation.source_step).toBe('send-renamed')
})

test('Step ID rename updates a saved Serial BG Send binding when switching commands back', async () => {
  state.tools.push(toolStatus('serial'))
  const source: WorkflowStep = { type: 'bg-interaction', id: 'latest', background_id: 'serial-bg',
    timeout_ms: null, operation: { kind: 'get-latest' } }
  const command: WorkflowStep = { type: 'bg-interaction', id: 'send', background_id: 'serial-bg', timeout_ms: null,
    operation: { kind: 'command', command: 'serial-send', wait_for_completion: true,
      arguments: { tx_format: 'text', tx_value: 'unchanged' },
      bindings: { tx_value: { source: 'step-output', step_id: 'latest', pointer: '/value' } } } }
  state.newDraft = { ...structuredClone(serialBackgroundDraft),
    workflow: { ...serialBackgroundDraft.workflow, steps: [source, command] } }
  render(<App />)
  await screen.findByRole('button', { name: 'Expand serial details' })
  tab('Workflow')
  fireEvent.click(screen.getByRole('button', { name: /Step 2.*send/ }))
  fireEvent.change(screen.getByLabelText('Command'), { target: { value: 'serial-send-file' } })
  fireEvent.click(screen.getByRole('button', { name: /Step 1.*latest/ }))
  click('Edit Step ID')
  fireEvent.change(screen.getByRole('textbox', { name: 'Step ID' }), { target: { value: 'latest-new' } })
  click('Save Step ID')
  fireEvent.click(screen.getByRole('button', { name: /Step 2.*send/ }))
  fireEvent.change(screen.getByLabelText('Command'), { target: { value: 'serial-send' } })
  const saved = await savedDraft()
  expect(saved.workflow.steps[0].id).toBe('latest-new')
  const operation = saved.workflow.steps[1].operation
  expect(operation.bindings.tx_value).toEqual({ source: 'step-output', step_id: 'latest-new', pointer: '/value' })
  expect(operation.arguments.tx_value).toBe('unchanged')
})

test('FG/BG Serial TX and buffer count show localized earlier Load action names while preserving step IDs', () => {
  const source: WorkflowStep = { type: 'tool-action', id: 'read-load', target: 'load-1', action: 'measure', arguments: {} }
  const reference = { source: 'step-output' as const, step_id: source.id, pointer: '/voltage_v' }
  const serial: InteractionStep = { type: 'bg-interaction', id: 'send', background_id: 'serial-bg', timeout_ms: null,
    operation: { kind: 'command', command: 'serial-send', wait_for_completion: true,
      arguments: { tx_format: 'text', tx_value: '' }, bindings: { tx_value: reference } } }
  const buffer: InteractionStep = { type: 'bg-interaction', id: 'buffer', background_id: 'serial-bg', timeout_ms: null,
    operation: { kind: 'get-buffer-data', read_mode: 'peek', selection: { kind: 'count', count: reference } } }
  const instances = [...serialBackgroundDraft.tool_instances, { id: 'load-1', tool: 'electronicload' as const, setup: {} }]
  const view = (step: InteractionStep, language: 'en' | 'zh-TW') =>
    <I18nProvider key={language} initialLanguage={language}><InteractionEditor step={step}
      steps={[source, step]} instances={instances} backgrounds={serialBackgroundDraft.backgrounds ?? []}
      disabled={false} savedCommands={{}} onSaveCommand={vi.fn()} onChange={vi.fn()} /></I18nProvider>
  const { rerender } = render(view(serial, 'en'))
  try {
    for (const [language, name] of [['en', 'Load Measure'], ['zh-TW', '電子負載量測']] as const) {
      for (const step of [serial, buffer]) {
        rerender(view(step, language))
        const option = screen.getByRole<HTMLOptionElement>('option', { name: `${name} (read-load)` })
        expect(option.value).toBe('read-load')
        expect(option.selected).toBe(true)
        expect(screen.queryByRole('option', { name: 'read-load (read-load)' })).toBeNull()
      }
    }
  } finally {
    localStorage.removeItem('orchestrator-tool.locale')
  }
})

test('numeric setpoint UI restricts sources and forwards a selected variable', () => {
  const onChange = vi.fn()
  render(<InputValueEditor value={{ source: 'literal', value: 2 }} onChange={onChange}
    numericSetpoint earlierSteps={[]} earlierVariables={['threshold']}
    instances={original.tool_instances} disabled={false} stepLabel={step => step.id} />)
  const source = screen.getByRole('combobox', { name: 'Value Source' })
  const values = Array.from(source.querySelectorAll('option')).map(option => option.value)
  expect(values).not.toContain('elapsed-time')
  expect(values).not.toContain('timestamp')
  fireEvent.change(source, { target: { value: 'variable' } })
  expect(onChange).toHaveBeenCalledWith({ source: 'variable', variable: 'threshold' })
})

test('operand UI accepts String literals only when explicitly allowed', () => {
  const onChange = vi.fn()
  render(<ExpressionOperandEditor side="Left" value={{ source: 'literal', value: 0 }}
    allowStringLiteral onChange={onChange} earlierSteps={[]} earlierVariables={[]}
    instances={original.tool_instances} disabled={false} stepLabel={step => step.id} />)
  fireEvent.change(screen.getByRole('combobox', { name: 'Value Type' }), { target: { value: 'string' } })
  expect(onChange).toHaveBeenCalledWith({ source: 'literal', value: '' })
})

// Keep each full-App test bounded: adding Steps grows the rendered Workflow and Properties.
test.each([0, 1, 2, 3])('Workflow presets show their Palette description in Properties (batch %i)', async batchIndex => {
  state.tools = [...state.tools, toolStatus('serial')]
  state.newDraft = {
    ...original,
    tool_instances: [...original.tool_instances,
      { ...backgroundMeter, id: 'meters-bg', setup: { ...backgroundMeter.setup, trigger_mode: 'software' } },
      { ...backgroundMeter, id: 'meters-fg', setup: { ...backgroundMeter.setup, trigger_mode: 'immediate' } },
      { id: 'serial-1', tool: 'serial', setup: { transport: 'serial', baud: 115200, data_bits: 8, parity: 'none', stop_bits: 1, flow_control: 'none', timeout_ms: 1000 } }],
    backgrounds: [{ id: 'background-1', tool_instance_id: 'meters-bg', live_monitor: false, limit_count: 1 }],
    workflow: { interaction: { enabled: true, max_active_command_status: 4096,
      buffer: { enabled: true, mode: 'fifo', overflow_policy: 'fail-run' } }, steps: [] },
  }
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand meters details' })
  tab('Workflow')
  const categories = within(screen.getByRole('region', { name: 'Step categories' }))
  const presets = categories.getAllByRole('button').filter(button => button.hasAttribute('aria-pressed'))
  expect(presets).toHaveLength(53)
  const properties = within(screen.getByRole('region', { name: 'Properties' }))
  const serialQuery = categories.getByRole('button', { name: 'Serial Query' })
  const batch = presets.slice(batchIndex * 14, (batchIndex + 1) * 14)
  expect(batch).toHaveLength(batchIndex === 3 ? 11 : 14)
  for (const preset of batch) {
    const description = preset.getAttribute('title')?.split('\n')[1] ?? ''
    expect(description).toBeTruthy()
    expect(description).not.toMatch(/^steps\.hint\./)
    const root = screen.queryByRole('button', { name: 'Set Target to Root' })
    if (root) fireEvent.click(root)
    fireEvent.click(preset)
    click('Add Step')
    expect(properties.getAllByText(description)).toHaveLength(1)
    if (preset.getAttribute('title')?.split('\n')[0] === 'Scope Single Wait') {
      expect(description).toMatch(/start a single acquisition.*wait for its trigger/i)
    }
    if (preset.getAttribute('title')?.split('\n')[0] === 'Show Message') {
      expect(description).toMatch(/does not create an Output Page, a Popup, or an Assert/i)
    }
    if (preset.getAttribute('title')?.split('\n')[0] === 'Power Protection Status') {
      const results = within(properties.getByRole('group', { name: 'Common result fields' }))
      expect(results.getByText('Protection Tripped')).toBeTruthy()
      expect(results.queryByText('/protection_tripped')).toBeNull()
      expect(results.getByText(/Boolean.*true.*false.*no trip reported/)).toBeTruthy()
    }
  }
  if (batch.includes(serialQuery)) {
    fireEvent.click(screen.getByRole('button', { name: /Step .*?, serial-query-1$/ }))
    expect(properties.getByRole('heading', { name: 'Serial Query' })).toBeTruthy()
    try {
      fireEvent.click(screen.getByRole('button', { name: 'Switch language to 繁體中文' }))
      const localized = within(screen.getByRole('region', { name: '屬性' }))
      const description = screen.getByRole('button', { name: 'Serial 查詢' }).getAttribute('title')?.split('\n')[1] ?? ''
      expect(localized.getByRole('heading', { name: 'Serial 查詢 (Serial Query)' })).toBeTruthy()
      expect(localized.getAllByText(description)).toHaveLength(1)
    } finally {
      localStorage.removeItem('orchestrator-tool.locale')
    }
  }
}, 30000)


test('Wavegen steps with null arguments can be selected after opening a template', async () => {
  const actions = ['trigger', 'phase-sync', 'sync-on', 'sync-off']
  state.loadedDraft.workflow.steps = actions.map(action => ({
    type: 'tool-action', id: action, target: 'wavegen-1', action, arguments: JSON.parse('null'),
  }))
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand wavegen details' })
  click('Open Template')
  await screen.findByText('Template loaded.')
  tab('Workflow')
  for (const action of actions) {
    const step = screen.getByRole('button', { name: new RegExp(`^Step .*, ${action}$`) })
    fireEvent.click(step)
    expect(step.getAttribute('aria-pressed')).toBe('true')
    expect(screen.getByText('No editable parameters.')).toBeTruthy()
  }
  expect((await savedDraft()).workflow.steps).toEqual(state.loadedDraft.workflow.steps)
})

test('Wavegen Status keeps its target and channel when copied inside a loop and saved', async () => {
  state.newDraft.workflow.steps = [{ type: 'for', id: 'loop', variable: 'i',
    range: { start: '1', stop: '2', step: '1' }, steps: [
      { type: 'tool-action', id: 'observe', target: 'wavegen-1', action: 'status', arguments: { channel: 1 } },
    ] }]
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand wavegen details' })
  tab('Workflow')
  const panel = screen.getByRole('tabpanel', { name: 'Workflow' })
  const category = screen.getByRole('button', { name: 'Wavegen' })
  expect(category.getAttribute('aria-expanded')).toBe('true')
  fireEvent.click(screen.getByRole('button', { name: /Step .*Wavegen Status, observe$/ }))
  const channel = screen.getByRole('combobox', { name: 'Channel' })
  await within(channel).findByRole('option', { name: 'CH2' })
  fireEvent.change(channel, { target: { value: '2' } })
  fireEvent.keyDown(panel, { key: 'c', ctrlKey: true })
  fireEvent.keyDown(panel, { key: 'v', ctrlKey: true })
  expect(screen.getAllByRole('button', { name: /Step .*Wavegen Status,/ })).toHaveLength(2)
  fireEvent.click(screen.getByRole('button', { name: /Step .*Wavegen Status, observe$/ }))
  fireEvent.keyDown(panel, { key: 'Delete' })
  const saved = await savedDraft()
  const nested = saved.workflow.steps[0].steps
  expect(nested).toHaveLength(1)
  expect(nested[0].id).not.toBe('observe')
  expect(nested[0]).toMatchObject({ target: 'wavegen-1', action: 'status', arguments: { channel: 2 } })
  try {
    click('Switch language to 繁體中文')
    expect(screen.getByRole('button', { name: '波形產生器狀態' })).toBeTruthy()
  } finally {
    localStorage.removeItem('orchestrator-tool.locale')
  }
}, 15000)

test('Electronic Load uses the common Workflow category, action names and Properties behavior', async () => {
  const actions = [
    ['set-load', 'Load Set', '設定負載'],
    ['input-on', 'Load Input ON', '開啟負載輸入（ON）'],
    ['input-off', 'Load Input OFF', '關閉負載輸入（OFF）'],
    ['measure', 'Load Measure', '電子負載量測'],
    ['input-state', 'Load Input State', '負載輸入狀態'],
    ['readback', 'Load Readback', '負載設定回讀'],
    ['protection-status', 'Load Protection Status', '負載保護狀態'],
  ] as const
  state.tools.push(toolStatus('electronicload'))
  state.newDraft = {
    ...original,
    tool_instances: [...original.tool_instances, { id: 'load-1', tool: 'electronicload', setup: {} }],
    workflow: {
      ...original.workflow,
      steps: actions.map<WorkflowStep>(([action]) => ({
        type: 'tool-action', id: `load-${action}`, target: 'load-1', action,
        arguments: action === 'set-load' ? { mode: 'CC', range: 'auto', current: 1 } : {},
      })),
    },
  }
  const existing = vi.mocked(invoke).getMockImplementation()!
  vi.mocked(invoke).mockImplementation(async (command, args) =>
    command === 'get_electronicload_capabilities' ? loadCapabilities : existing(command, args))
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand electronicload details' })
  tab('Workflow')
  const categories = within(screen.getByRole('region', { name: 'Step categories' }))
  const category = categories.getByRole('button', { name: 'Electronic Load' })
  expect(category.getAttribute('aria-expanded')).toBe('true')
  expect(categories.getByRole('button', { name: 'Powers' }).getAttribute('aria-expanded')).toBe('true')
  fireEvent.click(category)
  expect(categories.queryByRole('button', { name: 'Load Set' })).toBeNull()
  fireEvent.click(category)
  const properties = within(screen.getByRole('region', { name: 'Properties' }))
  for (const [index, [action, label]] of actions.entries()) {
    const preset = categories.getByRole('button', { name: label })
    const description = preset.getAttribute('title')?.split('\n')[1] ?? ''
    expect(description).toBeTruthy()
    expect(description).not.toMatch(/^steps\.hint\./)
    fireEvent.click(screen.getByRole('button', { name: new RegExp(`^Step ${index + 1}.*load-${action}$`) }))
    expect(properties.getByRole('heading', { name: label })).toBeTruthy()
    expect(properties.getAllByText(description)).toHaveLength(1)
    expect(properties.queryByText('No editable properties are available for this step.')).toBeNull()
    if (action === 'set-load') {
      expect(properties.getByRole('combobox', { name: 'Mode' })).toBeTruthy()
      expect(properties.queryByText('No editable parameters.')).toBeNull()
    } else {
      expect(properties.getAllByText('No editable parameters.')).toHaveLength(1)
    }
  }
  fireEvent.click(categories.getByRole('button', { name: 'Load Measure' }))
  click('Add Step')
  expect(screen.getByRole('button', { name: /Step 8: Load Measure, load-measure-1$/ }).getAttribute('aria-pressed')).toBe('true')
  const saved = await savedDraft()
  expect(saved.workflow.steps.at(-1)).toEqual({
    type: 'tool-action', id: 'load-measure-1', target: 'load-1', action: 'measure', arguments: {},
  })
  try {
    fireEvent.click(screen.getByRole('button', { name: 'Switch language to 繁體中文' }))
    for (const [, , label] of actions) {
      expect(screen.getByRole('button', { name: label })).toBeTruthy()
    }
    expect(screen.getByRole('heading', { name: '電子負載量測 (Load Measure)' })).toBeTruthy()
  } finally {
    localStorage.removeItem('orchestrator-tool.locale')
  }
}, 15000)

test('all 21 Process operations show contextual help and a result type', () => {
  const literal = { source: 'literal' as const, value: '' }
  const initial: ProcessStep[] = [
    { type: 'string-process', id: 'string', operation: 'length', arguments: { input: literal } },
    { type: 'byte-process', id: 'byte', operation: { kind: 'byte-length' }, arguments: { input: literal } },
    { type: 'array-process', id: 'array', operation: 'length', arguments: {
      input: { source: 'step-output', step_id: '', pointer: '' } } },
  ]
  function Editor({ initialStep }: { initialStep: ProcessStep }) {
    const [step, setStep] = useState(initialStep)
    return <ProcessEditor step={step} onChange={setStep} earlierSteps={[]} earlierVariables={[]}
      instances={[]} backgrounds={[]} stepLabel={step => step.id} disabled={false} />
  }
  const resultTypes: Record<ProcessStep['type'], Record<string, string>> = {
    'string-process': { length: 'Number', substring: 'String', concat: 'String', contains: 'Boolean',
      'index-of': 'Number', replace: 'String', trim: 'String', 'to-upper-case': 'String',
      'to-lower-case': 'String', 'to-number': 'Number' },
    'byte-process': { 'byte-length': 'Number', 'get-byte': 'Number', 'get-bytes': 'Hex String',
      concat: 'Hex String', contains: 'Boolean', 'hex-to-number': 'Number',
      'number-to-hex': 'Hex String', 'hex-to-text': 'String / Null', 'text-to-hex': 'Hex String' },
    'array-process': { length: 'Number', 'get-item': 'JSON' },
  }
  let count = 0
  for (const initialStep of initial) {
    const view = render(<Editor initialStep={initialStep} />)
    const operation = screen.getByRole('combobox', { name: 'Operation' }) as HTMLSelectElement
    if (initialStep.type === 'array-process') {
      expect((screen.getByLabelText('Result') as HTMLSelectElement).disabled).toBe(true)
      expect(screen.getByText('No earlier result-producing steps are available.')).toBeTruthy()
      expect(screen.queryByLabelText('JSON Pointer')).toBeNull()
      expect(screen.queryByText(/Reference preserved:/)).toBeNull()
    }
    const values = Array.from(operation.options, option => option.value)
    const descriptions = new Set<string>()
    for (const value of values) {
      fireEvent.change(operation, { target: { value } })
      const id = operation.getAttribute('aria-describedby')!
      const description = document.getElementById(id)?.textContent ?? ''
      expect(description).toBeTruthy()
      expect(description).not.toMatch(/^process\.help\./)
      descriptions.add(description)
      expect(resultTypes[initialStep.type][value]).toBeTruthy()
      expect(screen.getByText(`Value · ${resultTypes[initialStep.type][value]}`)).toBeTruthy()
      if (initialStep.type === 'byte-process' && value === 'hex-to-number') {
        const order = screen.getByRole('combobox', { name: 'Byte Order' })
        const format = screen.getByRole('combobox', { name: 'Number Format' })
        expect(screen.getByRole('combobox', { name: 'Byte Order', description: /Most significant byte first/ })).toBeTruthy()
        expect(screen.getByRole('combobox', { name: 'Number Format', description: /Unsigned integer/ })).toBeTruthy()
        fireEvent.change(order, { target: { value: 'lsb-first' } })
        fireEvent.change(format, { target: { value: 'signed' } })
        expect(screen.getByRole('combobox', { name: 'Byte Order', description: /Least significant byte first/ })).toBeTruthy()
        expect(screen.getByRole('combobox', { name: 'Number Format', description: /Signed integer/ })).toBeTruthy()
      }
      count += 1
    }
    expect(descriptions.size).toBe(values.length)
    view.unmount()
  }
  expect(count).toBe(21)
})

function renderWavegenStep(initial: ToolActionStep, options: {
  disabled?: boolean; language?: 'en' | 'zh-TW'
} = {}) {
  vi.mocked(invoke).mockResolvedValue({ capabilities: { channel_count: 2 }, settings_metadata: {
    waveforms: ['sine'], advanced_modes_by_waveform: {}, modulation_shapes: [],
    parameter_units: { voltage_limit_low: 'V', voltage_limit_high: 'V' }, parameter_choices: {},
    trigger_sources: {}, limits: { frequency_hz: [0.000001, 20000000], ramp_triangle_max_frequency_hz: 200000 },
  } })
  const changes = vi.fn()
  function Harness() {
    const [step, setStep] = useState(initial)
    return <WavegenActionEditor step={step} instances={[{ id: 'wavegen-1', tool: 'wavegen', setup: {} }]}
      earlierSteps={[]} earlierVariables={['threshold', 'other']} backgrounds={[]}
      stepLabel={item => item.id} disabled={options.disabled ?? false} executableKey="wavegen.exe"
      executionMode="simulate" onChange={next => { changes(next); setStep(next) }} />
  }
  const view = render(<I18nProvider initialLanguage={options.language ?? 'en'}><Harness /></I18nProvider>)
  return { ...view, changes, step: () => changes.mock.calls.at(-1)?.[0] as ToolActionStep | undefined }
}

const wavegenOutputStep = (arguments_: Record<string, unknown>, bindings?: ToolActionStep['bindings']): ToolActionStep => ({
  type: 'tool-action', id: 'output', target: 'wavegen-1', action: 'set-output', arguments: arguments_, bindings,
})

test('Wavegen Set Output new step starts with CH1 load 50 and keeps the last setting', async () => {
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand wavegen details' })
  tab('Workflow')
  fireEvent.click(screen.getByRole('button', { name: 'Wavegen Set Output' }))
  click('Add Step')
  const properties = within(screen.getByRole('region', { name: 'Properties' }))
  expect(properties.getByText(/New steps start with CH1 load at 50 Ω/)).toBeTruthy()
  expect(properties.queryByRole('button', { name: /Output Setup/ })).toBeNull()
  expect(properties.getByRole<HTMLSelectElement>('combobox', { name: 'Channel' }).value).toBe('1')
  const load = properties.getByRole<HTMLInputElement>('checkbox', { name: 'Load' })
  expect(load.checked).toBe(true)
  expect(load.disabled).toBe(true)
  expect(properties.getByRole<HTMLInputElement>('spinbutton', { name: 'Resistance (Ω)' }).value).toBe('50')
  expect(properties.getByRole<HTMLSelectElement>('combobox', { name: 'Load type' }).disabled).toBe(false)
  for (const field of ['Output polarity', 'Voltage range', 'Voltage limits', 'Autorange']) {
    const box = properties.getByRole<HTMLInputElement>('checkbox', { name: field })
    expect(box.checked).toBe(false)
    expect(box.disabled).toBe(false)
  }
  expect(properties.getByRole<HTMLSelectElement>('combobox', { name: 'Output polarity' }).disabled).toBe(true)
  expect(properties.getByRole<HTMLInputElement>('spinbutton', { name: 'Lower voltage limit (V)' }).disabled).toBe(true)
  let saved = await savedDraft()
  expect(saved.workflow.steps.at(-1)).toMatchObject({
    target: 'wavegen-1', action: 'set-output', arguments: { channel: 1, load: 50 },
  })
  expect(saved.workflow.steps.at(-1).bindings).toBeUndefined()

  fireEvent.change(properties.getByRole('spinbutton', { name: 'Resistance (Ω)' }), { target: { value: '75' } })
  saved = await savedDraft()
  expect(saved.workflow.steps.at(-1).arguments).toEqual({ channel: 1, load: 75 })
  fireEvent.click(properties.getByRole('checkbox', { name: 'Output polarity' }))
  expect(properties.getByRole<HTMLInputElement>('checkbox', { name: 'Load' }).disabled).toBe(false)
  fireEvent.click(properties.getByRole('checkbox', { name: 'Load' }))
  expect(properties.getByRole<HTMLInputElement>('checkbox', { name: 'Output polarity' }).disabled).toBe(true)
  expect(properties.getByRole<HTMLSelectElement>('combobox', { name: 'Output polarity' }).value).toBe('normal')
  expect(properties.getByRole<HTMLInputElement>('spinbutton', { name: 'Resistance (Ω)' }).disabled).toBe(true)
  expect(properties.getByRole<HTMLSelectElement>('combobox', { name: 'Load type' }).disabled).toBe(true)
  saved = await savedDraft()
  expect(saved.workflow.steps.at(-1).arguments).toEqual({ channel: 1, polarity: 'normal' })
  expect(saved.workflow.steps.at(-1).bindings).toBeUndefined()
}, 15000)

test('Wavegen Set Output counts false, zero, High-Z and binding-only as the last setting', async () => {
  const box = (name: string) => screen.getByRole<HTMLInputElement>('checkbox', { name })

  let view = renderWavegenStep(wavegenOutputStep({ channel: 1, voltage_limits_enabled: false }))
  expect(box('Voltage limits').checked).toBe(true)
  expect(box('Voltage limits').disabled).toBe(true)
  const limits = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Voltage limits' })
  expect(limits.value).toBe('false')
  expect(limits.disabled).toBe(false)
  fireEvent.change(limits, { target: { value: 'true' } })
  expect(view.step()?.arguments).toEqual({ channel: 1, voltage_limits_enabled: true })
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1 },
    { voltage_limit_low: { source: 'variable', variable: 'threshold' } }))
  expect(box('Voltage range').checked).toBe(true)
  expect(box('Voltage range').disabled).toBe(true)
  const source = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Lower voltage limit (V) Source' })
  expect(source.value).toBe('variable')
  fireEvent.change(screen.getByRole('combobox', { name: 'Referenced Variable' }), { target: { value: 'other' } })
  expect(view.step()?.bindings).toEqual({ voltage_limit_low: { source: 'variable', variable: 'other' } })
  fireEvent.change(source, { target: { value: 'literal' } })
  expect(view.step()?.arguments).toEqual({ channel: 1, voltage_limit_low: 0 })
  expect(view.step()?.bindings).toBeUndefined()
  expect(box('Voltage range').disabled).toBe(true)
  expect(screen.getByRole('alert').textContent).toContain('Enter both voltage limits together')
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1, voltage_limit_low: 0 }))
  expect(box('Voltage range').disabled).toBe(true)
  fireEvent.change(await screen.findByRole('spinbutton', { name: 'Lower voltage limit (V)' }), { target: { value: '-2' } })
  expect(view.step()?.arguments.voltage_limit_low).toBe(-2)
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1, load: 'high-z' }))
  expect(box('Load').disabled).toBe(true)
  expect(screen.getByRole<HTMLSelectElement>('combobox', { name: 'Load type' }).value).toBe('high-z')
  expect(screen.getByRole<HTMLInputElement>('spinbutton', { name: 'Resistance (Ω)' }).disabled).toBe(true)
  expect(screen.getByRole<HTMLInputElement>('spinbutton', { name: 'Resistance (Ω)' }).placeholder).toBe('—')
  fireEvent.change(screen.getByRole('combobox', { name: 'Load type' }), { target: { value: 'resistance' } })
  expect(view.step()?.arguments).toEqual({ channel: 1, load: 50 })
  expect(screen.getByRole<HTMLInputElement>('spinbutton', { name: 'Resistance (Ω)' }).value).toBe('50')
  fireEvent.change(screen.getByRole('combobox', { name: 'Load type' }), { target: { value: 'high-z' } })
  expect(view.step()?.arguments).toEqual({ channel: 1, load: 'high-z' })
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1 }))
  for (const field of ['Load', 'Output polarity', 'Voltage range', 'Voltage limits', 'Autorange']) {
    expect(box(field).checked).toBe(false)
    expect(box(field).disabled).toBe(false)
  }
  expect(view.changes).not.toHaveBeenCalled()
  fireEvent.click(box('Output polarity'))
  expect(view.step()?.arguments).toEqual({ channel: 1, polarity: 'normal' })
  expect(box('Load').checked).toBe(false)
  expect(box('Output polarity').disabled).toBe(true)
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1, polarity: 'inverted' }))
  expect(box('Load').checked).toBe(false)
  expect(box('Output polarity').disabled).toBe(true)
  expect(view.changes).not.toHaveBeenCalled()
  view.unmount()
})

test('Wavegen Set Output can repair an old step missing arguments without filling them on open', async () => {
  const view = renderWavegenStep({ ...wavegenOutputStep({}), arguments: undefined as never })
  const channel = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Channel' })
  expect(channel.value).toBe('')
  expect(view.changes).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('checkbox', { name: 'Load' }))
  expect(view.step()?.arguments).toEqual({ load: 50 })
  await waitFor(() => expect(channel.disabled).toBe(false))
  fireEvent.change(channel, { target: { value: '1' } })
  expect(view.step()?.arguments).toEqual({ channel: 1, load: 50 })
})

test('Wavegen Set Output removal clears bindings and busy state locks editing', async () => {
  const box = (name: string) => screen.getByRole<HTMLInputElement>('checkbox', { name })

  let view = renderWavegenStep(wavegenOutputStep({ channel: 1, polarity: 'normal' },
    { voltage_limit_low: { source: 'variable', variable: 'threshold' } }))
  expect(box('Voltage range').disabled).toBe(false)
  fireEvent.click(box('Voltage range'))
  expect(view.step()?.arguments).toEqual({ channel: 1, polarity: 'normal' })
  expect(view.step()?.bindings).toBeUndefined()
  expect(box('Output polarity').disabled).toBe(true)
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1, load: 75, polarity: 'normal', future: 1 },
    { load: { source: 'variable', variable: 'threshold' } }))
  expect(box('Load').disabled).toBe(false)
  fireEvent.click(box('Load'))
  expect(view.step()?.arguments).toEqual({ channel: 1, polarity: 'normal', future: 1 })
  expect(view.step()?.bindings).toBeUndefined()
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1, load: 50, future: 1 }))
  expect(box('Load').disabled).toBe(true)
  fireEvent.click(box('Output polarity'))
  fireEvent.click(box('Load'))
  expect(view.step()?.arguments).toEqual({ channel: 1, polarity: 'normal', future: 1 })
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1, load: 50 }), { disabled: true })
  expect(box('Load').disabled).toBe(true)
  expect(screen.getByRole<HTMLSelectElement>('combobox', { name: 'Load type' }).disabled).toBe(true)
  expect(box('Output polarity').disabled).toBe(true)
  expect(screen.getByRole<HTMLSelectElement>('combobox', { name: 'Channel' }).disabled).toBe(true)
  expect(screen.getByRole<HTMLSelectElement>('combobox', { name: 'Resistance (Ω) Source' }).disabled).toBe(true)
  expect(screen.getByRole<HTMLInputElement>('spinbutton', { name: 'Resistance (Ω)' }).disabled).toBe(true)
  fireEvent.change(screen.getByRole('spinbutton', { name: 'Resistance (Ω)' }), { target: { value: '75' } })
  fireEvent.change(screen.getByRole('combobox', { name: 'Output polarity' }), { target: { value: 'inverted' } })
  expect(view.changes).not.toHaveBeenCalled()
})

test('Wavegen Set Output labels render in Traditional Chinese', () => {
  renderWavegenStep(wavegenOutputStep({ channel: 1, load: 50 }), { language: 'zh-TW' })
  const load = screen.getByRole<HTMLInputElement>('checkbox', { name: '負載' })
  expect(load.checked).toBe(true)
  expect(load.disabled).toBe(true)
  expect(screen.getByRole<HTMLInputElement>('spinbutton', { name: '電阻 (Ω)' }).value).toBe('50')
  expect(screen.getByRole<HTMLInputElement>('checkbox', { name: '輸出極性' }).checked).toBe(false)
  expect(screen.getByRole<HTMLSelectElement>('combobox', { name: '輸出極性' }).disabled).toBe(true)
})

test('Wavegen Set Output updates voltage pairs atomically and preserves partial and mixed bindings', () => {
  const box = (name: string) => screen.getByRole<HTMLInputElement>('checkbox', { name })
  const number = (name: string) => screen.getByRole<HTMLInputElement>('spinbutton', { name })
  let view = renderWavegenStep(wavegenOutputStep({ channel: 1, load: 50 }))
  fireEvent.click(box('Voltage range'))
  expect(view.step()?.arguments).toEqual({ channel: 1, load: 50, voltage_limit_low: -5, voltage_limit_high: 5 })
  fireEvent.change(number('Lower voltage limit (V)'), { target: { value: '-2' } })
  fireEvent.change(number('Upper voltage limit (V)'), { target: { value: '3' } })
  expect(view.step()?.arguments).toEqual({ channel: 1, load: 50, voltage_limit_low: -2, voltage_limit_high: 3 })
  fireEvent.click(box('Load'))
  expect(box('Voltage range').disabled).toBe(true)
  fireEvent.click(box('Voltage range'))
  expect(view.step()?.arguments).toEqual({ channel: 1, voltage_limit_low: -2, voltage_limit_high: 3 })
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1, voltage_limit_high: 5 }))
  expect(number('Lower voltage limit (V)').value).toBe('')
  expect(box('Voltage range').checked).toBe(true)
  expect(view.changes).not.toHaveBeenCalled()
  fireEvent.change(number('Lower voltage limit (V)'), { target: { value: '-3' } })
  expect(view.step()?.arguments).toEqual({ channel: 1, voltage_limit_low: -3, voltage_limit_high: 5 })
  expect(screen.queryByRole('alert')).toBeNull()
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1, load: 75, voltage_limit_low: 0 },
    { voltage_limit_high: { source: 'variable', variable: 'threshold' } }))
  fireEvent.change(number('Lower voltage limit (V)'), { target: { value: '-1' } })
  expect(view.step()?.bindings).toEqual({ voltage_limit_high: { source: 'variable', variable: 'threshold' } })
  fireEvent.click(box('Voltage range'))
  expect(view.step()?.arguments).toEqual({ channel: 1, load: 75 })
  expect(view.step()?.bindings).toBeUndefined()
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1 }, {
    voltage_limit_low: { source: 'variable', variable: 'threshold' },
    voltage_limit_high: { source: 'variable', variable: 'other' },
  }))
  expect(box('Voltage range').checked).toBe(true)
  expect(box('Voltage range').disabled).toBe(true)
  expect(view.changes).not.toHaveBeenCalled()
})

test('Wavegen Set Output warns on a cleared selected bound without dropping the pair or its binding', () => {
  const warning = 'Enter both voltage limits together'
  const number = (name: string) => screen.getByRole<HTMLInputElement>('spinbutton', { name })
  const range = () => screen.getByRole<HTMLInputElement>('checkbox', { name: 'Voltage range' })
  let view = renderWavegenStep(wavegenOutputStep({
    channel: 1, voltage_limit_low: -5, voltage_limit_high: 5, voltage_limits_enabled: false,
  }))
  const low = number('Lower voltage limit (V)')
  const high = number('Upper voltage limit (V)')
  for (const input of [low, high]) {
    const key = input === low ? 'voltage_limit_low' : 'voltage_limit_high'
    const other = input === low ? high : low
    const previous = other.value
    fireEvent.change(input, { target: { value: '' } })
    expect(view.step()?.arguments[key]).toBeNull()
    expect(range().checked).toBe(true)
    expect(screen.getByRole('alert').textContent).toContain(warning)
    for (const value of ['-0', '-0.0', '-0.05', '0', '0.05']) {
      fireEvent.change(input, { target: { value } })
      expect(input.value).toBe(value)
      expect(view.step()?.arguments[key]).toBe(Number(value))
      expect(other.value).toBe(previous)
      expect(screen.queryByRole('alert')).toBeNull()
    }
  }
  view.unmount()

  const binding = { source: 'variable' as const, variable: 'threshold' }
  view = renderWavegenStep(wavegenOutputStep({
    channel: 1, voltage_limit_low: null, voltage_limits_enabled: true,
  }, { voltage_limit_high: binding }))
  expect(range().checked).toBe(true)
  expect(number('Lower voltage limit (V)').value).toBe('')
  expect(screen.getByRole('alert').textContent).toContain(warning)
  expect(view.changes).not.toHaveBeenCalled()
  fireEvent.change(number('Lower voltage limit (V)'), { target: { value: '0' } })
  expect(view.step()?.bindings).toEqual({ voltage_limit_high: binding })
  expect(view.step()?.arguments).toEqual({ channel: 1, voltage_limit_low: 0, voltage_limits_enabled: true })
  expect(screen.queryByRole('alert')).toBeNull()
  view.unmount()

  view = renderWavegenStep(wavegenOutputStep({ channel: 1, voltage_limit_low: null, voltage_limit_high: null, voltage_limits_enabled: false }))
  expect(range().checked).toBe(true)
  expect(screen.getByRole('alert').textContent).toContain(warning)
  expect(view.changes).not.toHaveBeenCalled()
})

test('Wavegen Set Output resistance edits preserve numeric boundaries and clear conflicting bindings', () => {
  const view = renderWavegenStep(wavegenOutputStep({ channel: 1, load: 50 }))
  const resistance = () => screen.getByRole<HTMLInputElement>('spinbutton', { name: 'Resistance (Ω)' })
  for (const value of [1, 75, 600, 10000, 0, 10001]) {
    fireEvent.change(resistance(), { target: { value: String(value) } })
    expect(view.step()?.arguments.load).toBe(value)
  }
  for (const value of ['50.0', '50.05', '10.0', '10.01', '1.0', '1.01']) {
    fireEvent.change(resistance(), { target: { value } })
    expect(resistance().value).toBe(value)
    expect(view.step()?.arguments.load).toBe(Number(value))
  }
  fireEvent.change(resistance(), { target: { value: '' } })
  expect(view.step()?.arguments.load).toBeNull()
  expect(resistance().value).toBe('')
  fireEvent.change(screen.getByRole('combobox', { name: 'Resistance (Ω) Source' }), { target: { value: 'variable' } })
  expect(view.step()?.arguments).toEqual({ channel: 1 })
  expect(view.step()?.bindings?.load).toEqual({ source: 'variable', variable: 'threshold' })
  fireEvent.change(screen.getByRole('combobox', { name: 'Load type' }), { target: { value: 'high-z' } })
  expect(view.step()?.arguments).toEqual({ channel: 1, load: 'high-z' })
  expect(view.step()?.bindings).toBeUndefined()
  fireEvent.change(screen.getByRole('combobox', { name: 'Load type' }), { target: { value: 'resistance' } })
  expect(view.step()?.arguments).toEqual({ channel: 1, load: 50 })
})

test('Wavegen existing Setup and Set Output steps load, copy and save without added load', async () => {
  const steps: ToolActionStep[] = [
    { type: 'tool-action', id: 'polarity-only', target: 'wavegen-1', action: 'set-output',
      arguments: { channel: 1, polarity: 'inverted' } },
    { type: 'tool-action', id: 'high-z-only', target: 'wavegen-1', action: 'set-output',
      arguments: { channel: 2, load: 'high-z' } },
    { type: 'tool-action', id: 'blank-output', target: 'wavegen-1', action: 'set-output',
      arguments: { channel: 1 } },
    { type: 'tool-action', id: 'partial-output', target: 'wavegen-1', action: 'set-output',
      arguments: { channel: 2, voltage_limit_high: 5 } },
    { type: 'tool-action', id: 'mixed-output', target: 'wavegen-1', action: 'set-output',
      arguments: { channel: 1, voltage_limit_low: -2 }, bindings: { voltage_limit_high: { source: 'variable', variable: 'existing' } } },
  ]
  state.loadedDraft = { ...structuredClone(original),
    tool_instances: original.tool_instances.map(item => item.tool === 'wavegen'
      ? { ...item, setup: { output: { channels: [{ channel: 1, load: 'high-z' }] } } } : item),
    workflow: { ...original.workflow, steps } }
  render(<I18nProvider initialLanguage="en"><App /></I18nProvider>)
  await screen.findByRole('button', { name: 'Expand wavegen details' })
  click('Open Template')
  await screen.findByText('Template loaded.')
  tab('Workflow')
  const properties = within(screen.getByRole('region', { name: 'Properties' }))
  const selectStep = (id: string) =>
    fireEvent.click(screen.getByRole('button', { name: new RegExp(`^Step .*${id}$`) }))

  selectStep('polarity-only')
  expect(properties.getByRole<HTMLInputElement>('checkbox', { name: 'Load' }).checked).toBe(false)
  expect(properties.getByRole<HTMLInputElement>('checkbox', { name: 'Output polarity' }).disabled).toBe(true)
  selectStep('high-z-only')
  expect(properties.getByRole<HTMLSelectElement>('combobox', { name: 'Load type' }).value).toBe('high-z')
  selectStep('blank-output')
  expect(properties.getByRole<HTMLInputElement>('checkbox', { name: 'Load' }).checked).toBe(false)
  expect(properties.getByRole<HTMLInputElement>('checkbox', { name: 'Load' }).disabled).toBe(false)

  selectStep('partial-output')
  expect(properties.getByRole<HTMLInputElement>('spinbutton', { name: 'Lower voltage limit (V)' }).value).toBe('')
  expect(properties.getByRole<HTMLInputElement>('checkbox', { name: 'Voltage range' }).checked).toBe(true)
  selectStep('mixed-output')
  expect(properties.getByRole<HTMLSelectElement>('combobox', { name: 'Upper voltage limit (V) Source' }).value).toBe('variable')
  let saved = await savedDraft()
  expect(saved.workflow.steps).toEqual(steps)
  expect(saved.tool_instances.find((item: { id: string }) => item.id === 'wavegen-1').setup)
    .toEqual({ output: { channels: [{ channel: 1, load: 'high-z' }] } })

  selectStep('polarity-only')
  const panel = screen.getByRole('tabpanel', { name: 'Workflow' })
  fireEvent.keyDown(panel, { key: 'c', ctrlKey: true })
  fireEvent.keyDown(panel, { key: 'v', ctrlKey: true })
  saved = await savedDraft()
  expect(saved.workflow.steps).toHaveLength(6)
  expect(saved.workflow.steps.filter((step: { arguments: unknown }) =>
    JSON.stringify(step.arguments) === JSON.stringify({ channel: 1, polarity: 'inverted' }))).toHaveLength(2)

  tab('Setup')
  fireEvent.click(await screen.findByRole('button', { name: 'Expand Output Setup' }))
  fireEvent.click(await screen.findByRole('checkbox', { name: 'Apply CH1 Output polarity' }))
  saved = await savedDraft()
  expect(saved.tool_instances.find((item: { id: string }) => item.id === 'wavegen-1').setup)
    .toEqual({ output: { channels: [{ channel: 1, load: 'high-z', polarity: 'normal' }] } })
  expect(saved.workflow.steps).toHaveLength(6)
  expect(saved.workflow.steps.find((step: { id: string }) => step.id === 'high-z-only').arguments).toEqual({ channel: 2, load: 'high-z' })

  tab('Workflow')
  selectStep('high-z-only')
  const propertiesAfterSetup = within(screen.getByRole('region', { name: 'Properties' }))
  fireEvent.click(propertiesAfterSetup.getByRole('checkbox', { name: 'Output polarity' }))
  fireEvent.click(propertiesAfterSetup.getByRole('checkbox', { name: 'Load' }))
  saved = await savedDraft()
  expect(saved.workflow.steps.find((step: { id: string }) => step.id === 'high-z-only').arguments).toEqual({ channel: 2, polarity: 'normal' })
  expect(saved.tool_instances.find((item: { id: string }) => item.id === 'wavegen-1').setup)
    .toEqual({ output: { channels: [{ channel: 1, load: 'high-z', polarity: 'normal' }] } })
}, 15000)
