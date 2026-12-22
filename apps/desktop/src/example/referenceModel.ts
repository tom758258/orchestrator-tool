import { allWorkflowSteps, outputPages, type WorkflowStep } from '../workflow.ts'
import { definitionNumericNames, minimumChartOutputs } from '../chartPanels.ts'
import type { WorkflowDraft } from '../templateDraft'
import type { Translate } from '../i18n/index.ts'
import { enumLabel } from '../i18n/presentation.ts'
import { curatedResultFields, COMPARISON_OPERATORS, EXPRESSION_OPERATORS } from '../inputValue.ts'
import { toolTypeLabel } from '../toolInstanceLabel.ts'
import { flatten, referenceFieldOrder, type Block, type Identity, type ReferenceView, type Locate } from './model.ts'

// Only explicit Workflow operations establish continuity. A matching ID
// cannot revive a tombstone. The caller supplies identity -> new target
// for a successful rename or a same-session cut/paste.
export function reconcileIdentities(
  previous: Identity[],
  workflow: WorkflowDraft,
  continuity: ReadonlyMap<string, string> = new Map(),
  newId = () => 'identity-' + crypto.randomUUID(),
): Identity[] {
  const targets = {
    step: new Set(allWorkflowSteps(workflow.workflow.steps).map(step => step.id)),
    tool: new Set(workflow.tool_instances.map(tool => tool.id)),
  }
  const used = new Set(previous.map(identity => identity.id))
  let changed = false
  const next = previous.map(identity => {
    const replacement = continuity.get(identity.id)
    if (replacement && targets[identity.kind].delete(replacement)) {
      if (identity.target === replacement) return identity
      changed = true
      return { id: identity.id, kind: identity.kind, target: replacement }
    }
    if (!identity.target || targets[identity.kind].delete(identity.target)) return identity
    changed = true
    return { id: identity.id, kind: identity.kind, deleted_target: identity.target }
  })
  for (const kind of ['step', 'tool'] as const) {
    for (const target of targets[kind]) {
      let id: string
      do { id = newId() } while (used.has(id))
      used.add(id)
      next.push({ id, kind, target })
      changed = true
    }
  }
  return changed ? next : previous
}

export function stepEntries(steps: readonly WorkflowStep[], prefix = ''): { step: WorkflowStep; position: string }[] {
  return steps.flatMap((step, index) => {
    const position = prefix + (index + 1)
    return [{ step, position }, ...(step.type === 'if'
      ? [...stepEntries(step.then_steps, position + '.IF.'), ...stepEntries(step.else_steps, position + '.ELSE.')]
      : step.type === 'for' || step.type === 'while' ? stepEntries(step.steps, position + '.') : [])]
  })
}

export function resolveTarget(view: ReferenceView | undefined | null, kind: 'step' | 'tool', id: string) {
  return view?.identities.find(identity => identity.kind === kind && identity.id === id)?.target ?? null
}

export function formerTarget(view: ReferenceView | undefined | null, kind: 'step' | 'tool', id: string) {
  const identity = view?.identities.find(item => item.id === id && item.kind === kind)
  return identity?.target ?? identity?.deleted_target ?? id
}

export function referenceTargets(view: ReferenceView | undefined | null, kind: Locate['kind'], readable?: ReadableContext) {
  if (!view) return []
  const ctx = readable && makeContext(view, readable)
  if (kind === 'chart') {
    const { template } = view
    const pages = outputPages(template.workflow.steps)
    return (template.output_views?.charts ?? []).flatMap((chart, index) => {
      if (!chart.id) return []
      const { source } = chart
      if (source) {
        const background = template.backgrounds?.find(item => item.id === source.background_id)
        if (!background || !template.tool_instances.some(tool => tool.id === background.tool_instance_id && tool.tool !== 'serial')) return []
        const measurements = background.scopes_measurements ?? []
        if (!(measurements.length ? measurements.some(item => item.id === source.field) : source.field === 'value')) return []
      } else {
        const page = pages.find(item => item.name === chart.page)
        if (!page || chart.outputs.length < minimumChartOutputs(chart.type) ||
            (chart.type === 'histogram' && chart.outputs.length !== 1)) return []
        const names = definitionNumericNames(page.outputs)
        if (!chart.outputs.every(name => names.includes(name))) return []
        const scatterX = chart.type === 'scatter' ? chart.scatter_x_output : null
        if (scatterX !== null && !names.includes(scatterX) &&
            !page.outputs.some(output => output.name === scatterX && output.value.source === 'timestamp')) return []
      }
      return [{ id: chart.id, label: ctx ? chartName(ctx, chart) : chart.title || ('Chart ' + (index + 1)) }]
    })
  }
  const identities = new Map(view.identities.filter(identity => identity.kind === kind && !!identity.target)
    .map(identity => [identity.target, identity.id]))
  const targets = kind === 'step'
    ? stepEntries(view.template.workflow.steps).map(entry => ({
      target: entry.step.id,
      label: entry.position + ' · ' + (ctx ? stepName(ctx, entry) : entry.step.id),
    }))
    : view.template.tool_instances.map(tool => ({ target: tool.id, label: ctx ? toolName(ctx, tool) : tool.id }))
  return targets.flatMap(({ target, label }) => {
    const id = identities.get(target)
    return id ? [{ id, label }] : []
  })
}

type ReferenceContent = Extract<Block['content'], { type: 'step-reference' | 'tool-reference' | 'chart-reference' }>

// One small readable-text layer shared by the docked reader, the detached
// reader, the editor preview and Convert to text. It only formats the
// currently valid target and the fields the author selected; it never
// invents defaults, units or values, and unknown data is expanded item by
// item instead of being dumped as JSON.
export type ReadableLine = { text: string; depth: number }
export type ReadableField = { key: string; label: string; lines: ReadableLine[] }
export type ReadableContext = {
  t: Translate
  labelStep: (step: WorkflowStep) => string
  fileSizes?: Record<string, number>
}
type Context = ReadableContext & {
  view: ReferenceView | undefined | null
  entries: StepEntry[]
}
type Chart = NonNullable<WorkflowDraft['output_views']>['charts'][number]
type Tool = WorkflowDraft['tool_instances'][number]

function makeContext(view: ReferenceView | undefined | null, readable: ReadableContext): Context {
  return { ...readable, view, entries: stepEntries(view?.template.workflow.steps ?? []) }
}
const line = (text: string, depth = 0): ReadableLine => ({ text, depth })
const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)
const entriesOf = (value: unknown): [string, unknown][] => isRecord(value) ? Object.entries(value) : []
const onOff = (ctx: Context, value: unknown) => ctx.t(value ? 'toolSetupEditor.on' : 'toolSetupEditor.off')
const enumText = (ctx: Context, labels: Record<string, string>, value: unknown) =>
  typeof value === 'string' && labels[value] ? ctx.t(labels[value]) : scalarText(ctx, value) ?? String(value)

// Numbers keep negative zero, and a magnitude beyond the safe-integer
// range is marked approximate: the stored integer may already have
// lost precision when it was parsed as a JavaScript number, so the
// printed digits must not be presented as exact.
function numberText(ctx: Context, value: number): string {
  if (Object.is(value, -0)) return '-0'
  const text = String(value)
  return Number.isFinite(value) && Math.abs(value) > Number.MAX_SAFE_INTEGER
    ? ctx.t('example.approximateNumber', { value: text }) : text
}
// Scalars keep meaningful empty values (0, false, ''); null and empty
// containers are handled by callers because their meaning depends on the
// field. Returns null for objects and arrays.
function scalarText(ctx: Context, value: unknown): string | null {
  if (value === '') return ctx.t('example.emptyString')
  if (typeof value === 'boolean') return ctx.t(value ? 'inputValueEditor.true' : 'inputValueEditor.false')
  if (value === null) return ctx.t('inputValueEditor.null')
  if (typeof value === 'number') return numberText(ctx, value)
  if (typeof value === 'string') return value
  return null
}
const numText = (ctx: Context, value: unknown) =>
  typeof value === 'number' ? numberText(ctx, value) : String(value)
const channelText = (ctx: Context, value: unknown) =>
  value === 'all' ? ctx.t('app.all')
    : value === '' || value === null || value === undefined ? ctx.t('example.emptyString')
    : 'CH' + (typeof value === 'number' ? numberText(ctx, value) : String(value))
// Serial TX data and RX delimiters are byte content: control
// characters would otherwise be invisible or break the line, so each
// one is shown bracketed ([CR], [LF], [TAB], [NUL], [DEL], or
// [U+00XX] for the C1 range). A literal '[' is doubled so stored text
// such as "[CR]" cannot be mistaken for a control character; every
// other character, including a literal backslash and stored escape
// notation such as \r, stays verbatim. Only the Serial content fields
// use this form; author text is never rewritten.
const CONTROL_NAMES = ['NUL', 'SOH', 'STX', 'ETX', 'EOT', 'ENQ', 'ACK', 'BEL', 'BS', 'TAB',
  'LF', 'VT', 'FF', 'CR', 'SO', 'SI', 'DLE', 'DC1', 'DC2', 'DC3', 'DC4', 'NAK', 'SYN', 'ETB',
  'CAN', 'EM', 'SUB', 'ESC', 'FS', 'GS', 'RS', 'US']
function serialContentText(ctx: Context, value: unknown): string | null {
  if (typeof value !== 'string') return scalarText(ctx, value)
  if (value === '') return ctx.t('example.emptyString')
  let text = ''
  for (const char of value) {
    const code = char.codePointAt(0)!
    if (char === '[') text += '[['
    else if (code < CONTROL_NAMES.length) text += '[' + CONTROL_NAMES[code] + ']'
    else if (code === 0x7f) text += '[DEL]'
    else if (code >= 0x80 && code <= 0x9f)
      text += '[U+' + code.toString(16).toUpperCase().padStart(4, '0') + ']'
    else if (code >= 0xd800 && code <= 0xdfff)
      text += '[U+' + code.toString(16).toUpperCase().padStart(4, '0') + ']'
    else text += char
  }
  return text
}
const isEmptyValue = (value: unknown) =>
  value === undefined || value === null ||
  (Array.isArray(value) && value.length === 0) ||
  (isRecord(value) && Object.keys(value).length === 0)
const isOperand = (value: unknown): value is Record<string, unknown> =>
  isRecord(value) && typeof value.source === 'string' &&
  ['literal', 'variable', 'step-output', 'elapsed-time', 'timestamp', 'expression'].includes(value.source)

// Unknown or nested data: keep every recognizable key and value, grouped
// and indented, without printing the raw structure.
function genericLines(ctx: Context, label: string, value: unknown, depth = 0,
  setupBoolean = false): ReadableLine[] {
  if (isEmptyValue(value)) return []
  if (isOperand(value)) return [line(label ? label + ': ' + sourceText(ctx, value) : sourceText(ctx, value), depth)]
  // A setup boolean is a switch (On/Off); a literal boolean elsewhere is
  // a value and keeps True/False.
  const scalar = typeof value === 'boolean' && setupBoolean ? onOff(ctx, value) : scalarText(ctx, value)
  if (scalar !== null) return [line(label ? label + ': ' + scalar : scalar, depth)]
  if (Array.isArray(value)) {
    const items = value.filter(item => !isEmptyValue(item))
    if (!items.length) return []
    if (items.every(item => scalarText(ctx, item) !== null && !isOperand(item)))
      return [line((label ? label + ': ' : '') + items.map(item =>
        typeof item === 'boolean' && setupBoolean ? onOff(ctx, item) : scalarText(ctx, item)).join(', '), depth)]
    return [...(label ? [line(label, depth)] : []),
      ...items.flatMap((item, index) => genericLines(ctx, String(index + 1), item, depth + 1, setupBoolean))]
  }
  const nested = entriesOf(value).flatMap(([key, item]) => genericLines(ctx, key, item, depth + 1, setupBoolean))
  return nested.length ? [...(label ? [line(label, depth)] : []), ...nested] : []
}
const joinedLines = (lines: ReadableLine[]) => lines.map(item => item.text).join(' · ')

function pointerField(ctx: Context, step: WorkflowStep, pointer: string): string {
  if (!pointer) return ctx.t('inputValueEditor.result')
  const fields = curatedResultFields(step, ctx.view?.template.tool_instances ?? [], ctx.t,
    ctx.view?.template.backgrounds ?? [], ctx.entries.map(entry => entry.step))
  const field = fields.find(item => item.pointer === pointer)
  if (field) return field.label.includes(' · ') ? field.label : ctx.t(field.label)
  // Known result-field segments keep their readable names (for example
  // an array-process /data); unknown segments stay recognizable.
  const segmentLabels: Record<string, string> = {
    data: 'example.data', value: 'resultFields.value', unit: 'resultFields.unit',
    channel: 'resultFields.channel', voltage: 'resultFields.voltage',
    current: 'resultFields.current', count: 'capability.count',
    points: 'scopesActionEditor.points', result: 'inputValueEditor.result',
  }
  return pointer.split('/').slice(1).map(part => {
    const segment = part.replace(/~1/g, '/').replace(/~0/g, '~')
    return segmentLabels[segment] ? ctx.t(segmentLabels[segment]) : segment
  }).join(' / ')
}

// A data source is described as a source, never as a fixed value it does
// not have. A missing step stays unavailable instead of being matched to
// a different step that happens to share a name.
function sourceText(ctx: Context, value: unknown): string {
  if (!isOperand(value)) {
    const scalar = scalarText(ctx, value)
    return scalar ?? joinedLines(genericLines(ctx, '', value))
  }
  switch (value.source) {
    case 'literal': {
      if (value.value === null) return ctx.t('example.noValue')
      const scalar = scalarText(ctx, value.value)
      const text = scalar ?? joinedLines(genericLines(ctx, '', value.value))
      return ctx.t('inputValueEditor.fixedValue') + ' ' + text
    }
    case 'variable':
      return ctx.t('inputValueEditor.variable') + ' ' + String(value.variable ?? '')
    case 'elapsed-time':
      return ctx.t('inputValueEditor.elapsedTime')
    case 'timestamp':
      return ctx.t('inputValueEditor.timestamp')
    case 'expression': {
      const operator = String(value.operator ?? '')
      const left = sourceText(ctx, value.left)
      if (['round', 'floor', 'ceil', 'trunc'].includes(operator))
        return ctx.t('inputOperator.' + operator) + '(' + left + ')'
      const symbol = EXPRESSION_OPERATORS[operator as keyof typeof EXPRESSION_OPERATORS] ?? operator
      return left + ' ' + symbol + ' ' + sourceText(ctx, value.right)
    }
    case 'step-output': {
      const entry = ctx.entries.find(item => item.step.id === value.step_id)
      const pointer = typeof value.pointer === 'string' ? value.pointer : ''
      if (!entry) return ctx.t('example.referenceUnavailable') + ': ' + String(value.step_id ?? '') +
        (pointer ? ' ' + pointer.split('/').slice(1).join(' / ') : '')
      return ctx.t('example.fromStep', { position: entry.position, field: pointerField(ctx, entry.step, pointer) })
    }
    default:
      return joinedLines(genericLines(ctx, '', value))
  }
}
const conditionText = (ctx: Context, left: unknown, operator: string, right: unknown) =>
  sourceText(ctx, left) + ' ' + (COMPARISON_OPERATORS[operator as keyof typeof COMPARISON_OPERATORS] ?? operator) +
  ' ' + sourceText(ctx, right)

// Custom name plus tool name; the instance name only appears when it is
// needed to tell same-type or same-name tools apart.
function toolName(ctx: Context, tool: Tool): string {
  const instances = ctx.view?.template.tool_instances ?? []
  const label = toolTypeLabel(tool.tool)
  const display = tool.display_name?.trim()
  if (display) {
    const duplicate = instances.some(other => other !== tool && other.display_name?.trim() === display)
    return display + ' · ' + label + (duplicate ? ' (' + tool.id + ')' : '')
  }
  return instances.filter(other => other.tool === tool.tool).length > 1 ? label + ' (' + tool.id + ')' : label
}
function backgroundName(ctx: Context, backgroundId: string): string {
  const background = ctx.view?.template.backgrounds?.find(item => item.id === backgroundId)
  if (!background) return ctx.t('example.referenceUnavailable') + ': ' + backgroundId
  const tool = ctx.view?.template.tool_instances.find(item => item.id === background.tool_instance_id)
  return ctx.t('app.background') + ' ' + background.id + (tool ? ' · ' + toolName(ctx, tool) : '')
}
// The Type field is the step kind alone (a tool action adds its
// action); variable names, loop ranges and command parameters belong
// to Name or Arguments, never to Type.
function stepTypeBaseText(ctx: Context, step: WorkflowStep): string {
  const key = 'example.stepType.' + step.type
  const label = ctx.t(key)
  return label === key ? step.type : label
}
function commandText(ctx: Context, command: unknown): string {
  return command === 'software-trigger' ? ctx.t('interactionEditor.softwareTrigger')
    : command === 'serial-send' ? ctx.t('app.serialSend')
    : command === 'serial-send-file' ? ctx.t('app.serialSendFile')
    : typeof command === 'string' ? command : ''
}
// The step's readable name. Only a genuinely missing embedded value
// (a loop variable or range bound, an action, an operation kind)
// falls back to the type name; a stored name that merely contains
// "undefined", "null" or similar words is a legitimate name and is
// kept verbatim.
function stepLabelText(ctx: Context, step: WorkflowStep): string {
  if (step.type === 'tool-action') {
    if (!step.action) return stepTypeBaseText(ctx, step)
    const tool = ctx.view?.template.tool_instances.find(item => item.id === step.target)
    if (tool?.tool === 'wavegen' && step.action === 'set-output')
      return ctx.t('example.wavegenSetOutput')
    const label = ctx.labelStep(step).trim()
    if (label && label !== step.target + ' / ' + step.action) return label
    // An unknown or custom action keeps its original name, qualified
    // by the readable tool name instead of the instance id.
    return tool ? toolName(ctx, tool) + ' / ' + step.action : step.action
  }
  if (step.type === 'bg-interaction') {
    if (!step.operation?.kind) return stepTypeBaseText(ctx, step)
    const raw = ctx.labelStep(step).trim()
    // An unknown operation kind keeps its original name instead of
    // the untranslated label key.
    const label = raw === 'steps.interaction.' + step.operation.kind ? step.operation.kind : raw
    if (step.operation.kind === 'command') {
      const command = commandText(ctx, step.operation.command)
      if (command) return ctx.t('example.nameWithCommand', { name: label, command })
    }
    return label || stepTypeBaseText(ctx, step)
  }
  if (step.type === 'background') {
    if (!step.action) return stepTypeBaseText(ctx, step)
    const label = ctx.labelStep(step).trim()
    return label === 'steps.background.' + step.action ? step.action : label
  }
  if (step.type === 'while') return stepTypeBaseText(ctx, step)
  if (step.type === 'for' &&
      (step.variable === null || step.variable === undefined ||
        step.range?.start === null || step.range?.start === undefined ||
        step.range?.stop === null || step.range?.stop === undefined))
    return stepTypeBaseText(ctx, step)
  const label = ctx.labelStep(step).trim()
  return label || stepTypeBaseText(ctx, step)
}
function stepTypeText(ctx: Context, step: WorkflowStep): string {
  const base = stepTypeBaseText(ctx, step)
  if (step.type !== 'tool-action') return base
  const action = stepLabelText(ctx, step)
  return action && action !== base
    ? ctx.t('example.typeWithAction', { type: base, action }) : base
}
function stepName(ctx: Context, entry: StepEntry, disambiguate = false): string {
  const step = entry.step
  const label = stepLabelText(ctx, step)
  // The Name field identifies the entity: an output by its output
  // name, a set-variable by the variable it sets. The Type field
  // stays the plain kind for both.
  const name = step.type === 'output' && typeof step.name === 'string' && step.name !== ''
    ? label + ': ' + step.name
    : step.type === 'set-variable' && typeof step.variable === 'string' && step.variable !== ''
      ? label + ': ' + step.variable : label
  if (!disambiguate) return name
  const duplicate = ctx.entries.some(other => other.step.id !== step.id && stepName(ctx, other) === name)
  return duplicate ? name + ' (' + ctx.t('example.stepPosition', { position: entry.position }) + ')' : name
}
function chartSourceName(ctx: Context, chart: Chart): string {
  if (chart.source) return backgroundName(ctx, chart.source.background_id)
  return [chart.page, ...(chart.outputs ?? [])].filter(Boolean).join(' · ')
}
function chartBaseName(ctx: Context, chart: Chart): string {
  const title = chart.title?.trim()
  if (title) return title
  const source = chart.source
    ? ctx.view?.template.backgrounds?.some(item => item.id === chart.source!.background_id)
      ? backgroundName(ctx, chart.source.background_id) : ''
    : chartSourceName(ctx, chart)
  // An untitled chart identifies itself as untitled plus its source;
  // a missing background is reported in the Source field, not
  // presented as the chart's title.
  return source ? ctx.t('example.untitledChart') + ' (' + source + ')'
    : ctx.t('example.untitledChart')
}
function chartName(ctx: Context, chart: Chart): string {
  const charts = ctx.view?.template.output_views?.charts ?? []
  const base = chartBaseName(ctx, chart)
  const duplicates = charts.filter(other => other !== chart && chartBaseName(ctx, other) === base)
  if (!duplicates.length) return base
  const source = chart.source &&
      !ctx.view?.template.backgrounds?.some(item => item.id === chart.source!.background_id)
    ? '' : chartSourceName(ctx, chart)
  if (source && source !== base && !duplicates.some(other => chartSourceName(ctx, other) === source))
    return base + ' · ' + source
  return chart.id ? base + ' (' + chart.id + ')' : base
}
function fileText(ctx: Context, value: unknown): string {
  const path = String(value ?? '')
  if (!path) return ctx.t('example.emptyString')
  const size = ctx.fileSizes?.[path]
  const name = size !== undefined || path.startsWith('resources/') ? path.split('/').at(-1)! : path
  return size === undefined ? name : name + ' (' + ctx.t(size === 1 ? 'example.byteCountOne' : 'example.byteCount', { count: numberText(ctx, size) }) + ')'
}

// Tool setup in the order it is stored, aligned with the setup editors'
// names, enumerations and units. Fields without a clear meaning keep
// their recognizable key; no unit is guessed.
function setupLines(ctx: Context, tool: Tool): ReadableLine[] {
  // Canonical serialization omits some effective defaults (Meters
  // software trigger, Serial TCP timeouts); restore them at their
  // canonical position so the teaching shows what will actually run.
  // Explicit values are never overwritten, and an empty setup (for
  // example Powers) stays empty instead of gaining invented settings.
  const stored = tool.setup as Record<string, unknown>
  const entries: [string, unknown][] = entriesOf(stored)
  const restoreDefault = (key: string, value: unknown, after: string | string[]) => {
    if (!entries.length || key in stored) return
    const anchors = Array.isArray(after) ? after : [after]
    const index = Math.max(...anchors.map(name => entries.findIndex(([entry]) => entry === name)))
    entries.splice(index < 0 ? entries.length : index + 1, 0, [key, value])
  }
  if (tool.tool === 'meters') {
    restoreDefault('trigger_mode', 'software', 'auto_zero')
    // A custom trigger runs sample_count samples per trigger; the wire
    // omits the default of 1. allow_buffer_overflow_risk is an explicit
    // risk acceptance and is never restored.
    if (typeof stored.trigger_mode === 'string' && stored.trigger_mode.endsWith('-custom'))
      restoreDefault('sample_count', 1, ['hw_trigger_delay_s', 'hw_trigger_slope', 'trigger_mode'])
  }
  if (tool.tool === 'serial' && stored.transport === 'tcp') {
    restoreDefault('connect_timeout_ms', 3000, 'transport')
    restoreDefault('io_timeout_ms', 1000, 'connect_timeout_ms')
  }
  if (tool.tool === 'serial' && stored.transport === 'serial') {
    // The wire defaults for omitted UART fields (8/none/1/none/1000)
    // are what will actually run; a hand-written setup that omits
    // them must not teach as if they were unspecified.
    restoreDefault('data_bits', 8, 'baud')
    restoreDefault('parity', 'none', ['data_bits', 'baud'])
    restoreDefault('stop_bits', 1, ['parity', 'data_bits', 'baud'])
    restoreDefault('flow_control', 'none', ['stop_bits', 'parity', 'data_bits', 'baud'])
    restoreDefault('timeout_ms', 1000, ['flow_control', 'stop_bits', 'parity', 'data_bits', 'baud'])
  }
  const setup = Object.fromEntries(entries) as Record<string, unknown>
  const setupGeneric = (label: string, value: unknown, depth = 0) =>
    genericLines(ctx, label, value, depth, true)
  const t = ctx.t
  const labeled = (labelKey: string, value: unknown, suffix = ''): ReadableLine[] =>
    isEmptyValue(value) ? [] : [line(t(labelKey) + ': ' + (scalarText(ctx, value) ?? joinedLines(setupGeneric('', value))) + suffix)]
  const choice = (labelKey: string, labels: Record<string, string>, value: unknown): ReadableLine[] =>
    isEmptyValue(value) ? [] : [line(t(labelKey) + ': ' + enumText(ctx, labels, value))]
  const toggle = (labelKey: string, value: unknown): ReadableLine[] =>
    typeof value === 'boolean' ? [line(t(labelKey) + ': ' + onOff(ctx, value))] : setupGeneric(t(labelKey), value)
  const handled = new Set<string>()
  const handlers: Record<string, () => ReadableLine[]> = {}
  const take = (key: string, produce: () => ReadableLine[]) => { handlers[key] = produce }
  if (tool.tool === 'meters' && (setup.range_mode === 'auto' || setup.range_mode === 'manual')) handled.add('manual_range')
  if (tool.tool === 'meters') {
    const unit = setup.measurement === 'current-dc' ? 'A' : 'V'
    // Mode-specific fields are teaching content only in the mode where
    // the editor lets them take effect; a stored value from another
    // mode does not run.
    const triggerMode = typeof setup.trigger_mode === 'string' ? setup.trigger_mode : 'software'
    const externalTrigger = triggerMode === 'external' || triggerMode === 'external-custom'
    const customTrigger = triggerMode.endsWith('-custom')
    take('measurement', () => choice('toolSetupEditor.measurement',
      { 'voltage-dc': 'toolSetupEditor.dCVoltage', 'current-dc': 'toolSetupEditor.dCCurrent' }, setup.measurement))
    take('range_mode', () => {
      handled.add('manual_range')
      if (setup.range_mode === 'auto') return [line(t('toolSetupEditor.rangeMode') + ': ' + t('toolSetupEditor.autoRange'))]
      if (setup.range_mode === 'manual') return [line(t('toolSetupEditor.rangeMode') + ': ' +
        (typeof setup.manual_range === 'number'
          ? t('toolSetupEditor.manualRangeSummary', { value1: numberText(ctx, setup.manual_range), value2: unit })
          : t('toolSetupEditor.manualRange2') + ' ' + t('toolSetupEditor.notSpecified')))]
      return choice('toolSetupEditor.rangeMode', {}, setup.range_mode)
    })
    take('manual_range', () => labeled('toolSetupEditor.manualRange2', setup.manual_range, ' ' + unit))
    take('nplc', () => labeled('toolSetupEditor.nPLC', setup.nplc))
    take('auto_zero', () => choice('toolSetupEditor.autoZero',
      { on: 'toolSetupEditor.on', off: 'toolSetupEditor.off', once: 'toolSetupEditor.once' }, setup.auto_zero))
    take('dcv_input_impedance', () => setup.measurement !== 'voltage-dc' ? []
      : choice('toolSetupEditor.inputImpedance',
        { default: 'toolSetupEditor.default', 'ten-megohm': 'toolSetupEditor.10M', auto: 'toolSetupEditor.auto' },
        setup.dcv_input_impedance))
    take('current_terminal', () => setup.measurement !== 'current-dc' ||
        setup.current_terminal === null || setup.current_terminal === undefined ? []
      : choice('toolSetupEditor.currentTerminalOptional',
        { '3': 'toolSetupEditor.3ATerminal', '10': 'toolSetupEditor.10ATerminal' }, String(setup.current_terminal)))
    take('vm_comp_slope', () => choice('toolSetupEditor.vMCompSlope',
      { pos: 'toolSetupEditor.positive', neg: 'toolSetupEditor.negative' }, setup.vm_comp_slope))
    take('trigger_mode', () => choice('toolSetupEditor.triggerMode', {
      software: 'interactionEditor.softwareTrigger', immediate: 'toolSetupEditor.immediate',
      external: 'toolSetupEditor.external', 'software-custom': 'toolSetupEditor.softwareCustom',
      'immediate-custom': 'toolSetupEditor.immediateCustom', 'external-custom': 'toolSetupEditor.externalCustom',
    }, setup.trigger_mode))
    take('hw_trigger_slope', () => externalTrigger
      ? choice('toolSetupEditor.hardwareTriggerSlope',
        { pos: 'toolSetupEditor.positive', neg: 'toolSetupEditor.negative' }, setup.hw_trigger_slope) : [])
    take('hw_trigger_delay_s', () => externalTrigger
      ? labeled('toolSetupEditor.hardwareTriggerDelayS', setup.hw_trigger_delay_s) : [])
    take('sample_count', () => customTrigger ? labeled('toolSetupEditor.sampleCount', setup.sample_count) : [])
    take('buffer_drain_size', () => customTrigger
      ? labeled('toolSetupEditor.bufferDrainSizeOptional', setup.buffer_drain_size) : [])
    take('allow_buffer_overflow_risk', () => customTrigger
      ? toggle('toolSetupEditor.allowBufferOverflowRisk', setup.allow_buffer_overflow_risk) : [])
  } else if (tool.tool === 'powers') {
    take('protection', () => {
      const channels = isRecord(setup.protection) && Array.isArray(setup.protection.channels)
        ? setup.protection.channels : []
      const channelLines = channels.flatMap(channel => {
        if (!isRecord(channel)) return setupGeneric('', channel, 1)
        const known = new Set(['channel', 'ovp_voltage', 'ocp', 'ocp_delay', 'ocp_delay_trigger'])
        return [line(t('toolSetupEditor.channel') + ' ' + (typeof channel.channel === 'number' ? numberText(ctx, channel.channel) : String(channel.channel ?? '')), 1),
          ...(isEmptyValue(channel.ovp_voltage) ? [] : [line(t('toolSetupEditor.oVPVoltageV') + ': ' + scalarText(ctx, channel.ovp_voltage), 2)]),
          ...(isEmptyValue(channel.ocp) ? [] : [line(t('toolSetupEditor.oCP') + ': ' +
            enumText(ctx, { on: 'toolSetupEditor.on', off: 'toolSetupEditor.off' }, channel.ocp), 2)]),
          ...(isEmptyValue(channel.ocp_delay) ? [] : [line(t('toolSetupEditor.oCPDelayS') + ': ' + scalarText(ctx, channel.ocp_delay), 2)]),
          ...(isEmptyValue(channel.ocp_delay_trigger) ? [] : [line(t('toolSetupEditor.oCPDelayTrigger') + ': ' +
            enumText(ctx, { 'setting-change': 'toolSetupEditor.settingChange', 'cc-transition': 'toolSetupEditor.cCTransition' },
              channel.ocp_delay_trigger), 2)]),
          ...entriesOf(channel).filter(([key]) => !known.has(key))
            .flatMap(([key, value]) => setupGeneric(key, value, 2))]
      })
      const extra = isRecord(setup.protection)
        ? entriesOf(setup.protection).filter(([key]) => key !== 'channels')
          .flatMap(([key, value]) => setupGeneric(key, value, 1)) : setupGeneric('', setup.protection, 1)
      return channelLines.length || extra.length
        ? [line(t('toolSetupEditor.protectionSetup2')), ...channelLines, ...extra] : []
    })
  } else if (tool.tool === 'serial') {
    const tcp = setup.transport === 'tcp'
    take('transport', () => choice('toolSetupEditor.transport',
      { serial: 'toolSetupEditor.uARTCOMPort', tcp: 'toolSetupEditor.tCPClient' }, setup.transport))
    if (tcp) {
      take('connect_timeout_ms', () => labeled('toolSetupEditor.connectTimeoutMs', setup.connect_timeout_ms))
      take('io_timeout_ms', () => labeled('toolSetupEditor.iOTimeoutMs', setup.io_timeout_ms))
      // UART fields have no meaning for a TCP client.
      for (const key of ['baud', 'data_bits', 'parity', 'stop_bits', 'flow_control', 'timeout_ms']) handled.add(key)
    } else {
      take('baud', () => labeled('toolSetupEditor.baudRate', setup.baud, ' baud'))
      take('data_bits', () => labeled('toolSetupEditor.dataBits', setup.data_bits))
      take('parity', () => choice('toolSetupEditor.parity',
        { none: 'toolSetupEditor.none', odd: 'toolSetupEditor.odd', even: 'toolSetupEditor.even' }, setup.parity))
      take('stop_bits', () => labeled('toolSetupEditor.stopBits', setup.stop_bits))
      take('flow_control', () => choice('toolSetupEditor.flowControl',
        { none: 'toolSetupEditor.none', software: 'toolSetupEditor.software', hardware: 'toolSetupEditor.hardware' },
        setup.flow_control))
      take('timeout_ms', () => labeled('toolSetupEditor.timeoutMs', setup.timeout_ms))
      handled.add('connect_timeout_ms')
      handled.add('io_timeout_ms')
    }
  } else if (tool.tool === 'scopes') {
    take('acquisition', () => {
      if (!isRecord(setup.acquisition)) return setupGeneric(t('toolSetupEditor.acquisitionSetup2'), setup.acquisition)
      const known = new Set(['acquisition_type', 'average_count'])
      const nested = [
        ...(isEmptyValue(setup.acquisition.acquisition_type) ? [] : [line(t('toolSetupEditor.acquisitionType') + ': ' +
          enumLabel(t, 'capability', String(setup.acquisition.acquisition_type)), 1)]),
        ...(setup.acquisition.acquisition_type !== 'average' || isEmptyValue(setup.acquisition.average_count)
          ? [] : [line(t('toolSetupEditor.averageCount') + ': ' +
          scalarText(ctx, setup.acquisition.average_count), 1)]),
        ...entriesOf(setup.acquisition).filter(([key]) => !known.has(key))
          .flatMap(([key, value]) => setupGeneric(key, value, 1)),
      ]
      return nested.length ? [line(t('toolSetupEditor.acquisitionSetup2')), ...nested] : []
    })
    take('channels', () => {
      const channels = Array.isArray(setup.channels) ? setup.channels : []
      const channelLines = channels.flatMap(channel => {
        if (!isRecord(channel)) return setupGeneric('', channel, 1)
        const known = new Set(['channel', 'coupling', 'probe_ratio', 'bandwidth_limit', 'invert', 'units'])
        const setting = (labelKey: string, value: unknown, format: (v: unknown) => string) =>
          isEmptyValue(value) ? [] : [line(t(labelKey) + ': ' + format(value), 2)]
        return [line(channelText(ctx, channel.channel), 1),
          ...setting('toolSetupEditor.inputCoupling', channel.coupling, v => String(v).toUpperCase()),
          ...setting('toolSetupEditor.probeRatio', channel.probe_ratio, v => scalarText(ctx, v) ?? ''),
          ...setting('toolSetupEditor.bandwidthLimit', channel.bandwidth_limit, v => onOff(ctx, v)),
          ...setting('toolSetupEditor.waveformInvert', channel.invert, v => onOff(ctx, v)),
          ...setting('toolSetupEditor.channelUnits', channel.units,
            v => enumText(ctx, { volt: 'toolSetupEditor.volt', amp: 'toolSetupEditor.amp' }, v)),
          ...entriesOf(channel).filter(([key]) => !known.has(key))
            .flatMap(([key, value]) => setupGeneric(key, value, 2))]
      })
      return channelLines.length ? [line(t('toolSetupEditor.channelConfiguration2')), ...channelLines] : []
    })
  } else if (tool.tool === 'electronicload') {
    take('protection', () => {
      if (!isRecord(setup.protection)) return setupGeneric(t('load.protectionSetup'), setup.protection)
      const nested = entriesOf(setup.protection).flatMap(([key, value]) => {
        if (isEmptyValue(value)) return []
        if (key === 'software_current_enabled')
          return [line(t('load.software_current_enabled') + ': ' + onOff(ctx, value), 1)]
        const label = t('load.' + key)
        return setupGeneric(label === 'load.' + key ? key : label, value, 1)
      })
      return nested.length ? [line(t('load.protectionSetup')), ...nested] : []
    })
    take('average', () => labeled('load.average_count', setup.average))
    take('von', () => {
      if (!isRecord(setup.von)) return setupGeneric('VON', setup.von)
      const known = new Set(['voltage', 'latch'])
      const nested = [
        ...(isEmptyValue(setup.von.voltage) ? [] : [line(t('load.vonVoltage') + ': ' + scalarText(ctx, setup.von.voltage) + ' V', 1)]),
        ...(isEmptyValue(setup.von.latch) ? [] : [line(t('load.vonLatch') + ': ' +
          enumText(ctx, { on: 'toolSetupEditor.on', off: 'toolSetupEditor.off' }, setup.von.latch), 1)]),
        ...entriesOf(setup.von).filter(([key]) => !known.has(key))
          .flatMap(([key, value]) => setupGeneric(key, value, 1)),
      ]
      return nested.length ? [line('VON'), ...nested] : []
    })
  }
  // Stored order is preserved; anything not covered above is still shown.
  const lines: ReadableLine[] = []
  for (const [key, value] of entries) {
    if (handled.has(key)) continue
    lines.push(...(handlers[key] ? handlers[key]() : setupGeneric(key, value)))
  }
  return lines
}

// Step parameters aligned with each action editor. A bound parameter is
// shown by its data source, so a stored fixed value is never presented
// as the effective value when the workflow will replace it.
type ParamSpec = { label: string; suffix?: string; format?: (value: unknown) => string | null }
const wavegenUnits: Record<string, string> = {
  "amplitude_vpp": "Vpp",
  "offset_v": "V",
  "high_level_v": "V",
  "low_level_v": "V",
  "voltage_v": "V",
  "voltage_limit_low": "V",
  "voltage_limit_high": "V",
  "frequency_hz": "Hz",
  "bandwidth_hz": "Hz",
  "start_frequency_hz": "Hz",
  "stop_frequency_hz": "Hz",
  "frequencies_hz": "Hz",
  "bit_rate_bps": "bit/s",
  "phase_deg": "°",
  "start_phase_deg": "°",
  "duty_cycle_percent": "%",
  "symmetry_percent": "%",
  "depth_percent": "%",
  "amplitude_percent": "%",
  "pulse_width_s": "s",
  "edge_time_s": "s",
  "leading_edge_s": "s",
  "trailing_edge_s": "s",
  "sweep_time_s": "s",
  "hold_time_s": "s",
  "return_time_s": "s",
  "dwell_s": "s",
  "period_s": "s",
  "trigger_timer_s": "s",
  "trigger_delay_s": "s",
  "deviation_s": "s",
  "modulation_frequency_hz": "Hz",
  "rate_hz": "Hz",
  "deviation_hz": "Hz",
  "hop_frequency_hz": "Hz",
  "deviation_deg": "°",
  "phase_shift_deg": "°"
}

function paramSpec(ctx: Context, toolKind: string | undefined, action: string, key: string): ParamSpec | null {
  const t = ctx.t
  const choice = (labelKey: string, labels: Record<string, string>): ParamSpec =>
    ({ label: t(labelKey), format: value => enumText(ctx, labels, value) })
  const toggle = (labelKey: string): ParamSpec =>
    ({ label: t(labelKey), format: value => typeof value === 'boolean' ? onOff(ctx, value) : scalarText(ctx, value) })
  const serialKeys = ['path', 'tx_format', 'tx_value', 'delimiter_format', 'delimiter_value',
    'receive_mode', 'max_bytes', 'expected_bytes', 'idle_gap_ms', 'fail_on_read_timeout', 'enable_rx_text']
  const scopesKeys = ['channels', 'on', 'off', 'query', 'volts_per_division', 'volts',
    'seconds_per_division', 'seconds', 'level', 'slope', 'item', 'trigger_timeout_ms',
    'trigger_poll_interval_ms', 'points', 'format', 'acquire_mode']
  const loadKeys = ['vdrop', 'mode', 'range', 'rise_slew', 'fall_slew']
  if (toolKind === 'wavegen' && key !== 'channel' && key !== 'source_channel' && key !== 'waveform') {
    const name = t('wave.' + key)
    if (name !== 'wave.' + key) {
      const unit = wavegenUnits[key]
      return { label: name + (unit ? ' (' + unit + ')' : '') }
    }
  }
  if (serialKeys.includes(key) && toolKind !== 'serial') return null
  if (scopesKeys.includes(key) && toolKind !== 'scopes') return null
  if (loadKeys.includes(key) && toolKind !== 'electronicload') return null
  switch (key) {
    case 'channel':
      return { label: '', format: value => Array.isArray(value)
        ? value.map(item => channelText(ctx, item)).join(', ') : channelText(ctx, value) }
    case 'source_channel':
      return { label: t('scopesActionEditor.sourceChannel'),
        format: value => Array.isArray(value)
          ? value.map(item => channelText(ctx, item)).join(', ') : channelText(ctx, value) }
    case 'channels':
      return { label: t('scopesActionEditor.channelsMode'),
        format: value => Array.isArray(value) ? value.map(item => channelText(ctx, item)).join(', ')
          : enumText(ctx, { all: 'scopesActionEditor.all', displayed: 'scopesActionEditor.displayed' }, value) }
    case 'voltage':
      return { label: t(toolKind === 'electronicload' ? 'load.voltage' : 'app.voltage'), suffix: ' V' }
    case 'current':
      return { label: t(toolKind === 'powers' ? 'app.currentLimit' : 'load.current'), suffix: ' A' }
    case 'frequency': return { label: t('capability.frequency'), suffix: ' Hz' }
    // No unit is guessed for amplitude: its reference (peak, peak-to-peak
    // or RMS) is not part of the stored key.
    case 'amplitude': return { label: t('capability.amplitude') }
    // Wavegen quantities; no unit is guessed for offset, phase or
    // duty cycle either, matching the HTML export's labels.
    case 'offset': return { label: t('example.offset') }
    case 'phase': return { label: t('example.phase') }
    case 'waveform': return { label: t('example.waveform') }
    case 'duty_cycle': return { label: t('capability.duty_cycle') }
    case 'resistance': return { label: t('load.resistance'), suffix: ' Ω' }
    case 'power': return { label: t('load.power'), suffix: ' W' }
    case 'vdrop': return { label: t('load.vdrop'), suffix: ' V' }
    case 'mode':
      return choice('load.mode', { CC: 'load.mode.CC', CV: 'load.mode.CV', CR: 'load.mode.CR',
        CW: 'load.mode.CW', 'CR-LED': 'load.mode.CR-LED' })
    case 'range':
      return choice('load.range', { auto: 'load.range.auto', low: 'load.range.low', high: 'load.range.high' })
    case 'rise_slew': return { label: t('load.rise_slew') }
    case 'fall_slew': return { label: t('load.fall_slew') }
    case 'path': return { label: t('example.file'), format: value => fileText(ctx, value) }
    case 'tx_format':
      return choice('serialActionEditor.tXFormat',
        { text: 'serialActionEditor.textUTF8String', 'hex-byte': 'serialActionEditor.hexByteOneByte' })
    case 'tx_value':
      return { label: t('serialActionEditor.tXValue'), format: value => serialContentText(ctx, value) }
    case 'delimiter_format':
      return choice('serialActionEditor.delimiterFormat',
        { text: 'serialActionEditor.text', hex: 'serialActionEditor.hexBytes' })
    case 'delimiter_value':
      return { label: t('serialActionEditor.delimiterValue'), format: value => serialContentText(ctx, value) }
    case 'receive_mode':
      return { label: t('serialActionEditor.receiveMode'),
        format: value => enumText(ctx, {
          single: 'serialActionEditor.mode.single', delimiter: 'serialActionEditor.mode.delimiter',
          fixed: 'serialActionEditor.mode.fixed', idle: 'serialActionEditor.mode.idle',
        }, value) }
    case 'max_bytes': return { label: t('serialActionEditor.maxBytes11048576') }
    case 'expected_bytes': return { label: t('serialActionEditor.expectedRXBytes') }
    case 'idle_gap_ms': return { label: t('serialActionEditor.idleGapMs') }
    case 'fail_on_read_timeout': return toggle('serialActionEditor.failOnReadTimeout')
    case 'enable_rx_text': return toggle('serialActionEditor.enableRXText')
    case 'on': return toggle('scopesActionEditor.display')
    // Channel display is stored as on:true or off:true; the off form
    // is the same Display switch, not a raw boolean field.
    case 'off': return { label: t('scopesActionEditor.display'),
      format: value => typeof value === 'boolean' ? onOff(ctx, !value) : scalarText(ctx, value) }
    case 'query': return { label: t('scopesActionEditor.display'),
      format: value => value === true ? t('example.query')
        : typeof value === 'boolean' ? onOff(ctx, value) : scalarText(ctx, value) }
    case 'volts_per_division': return { label: t('scopesActionEditor.voltsPerDivision'), suffix: ' V' }
    case 'volts': return { label: t('scopesActionEditor.offsetV') }
    case 'seconds_per_division': return { label: t('scopesActionEditor.secondsPerDivision'), suffix: ' s' }
    case 'seconds': return { label: t('scopesActionEditor.positionS') }
    case 'level': return { label: t('scopesActionEditor.levelV') }
    case 'slope':
      return { label: t('scopesActionEditor.slope'), format: value => enumLabel(t, 'capability', String(value)) }
    case 'item':
      return { label: t('scopesActionEditor.measurementItem'), format: value => enumLabel(t, 'capability', String(value)) }
    case 'trigger_timeout_ms': return { label: t('scopesActionEditor.triggerTimeoutMs') }
    case 'trigger_poll_interval_ms': return { label: t('scopesActionEditor.pollIntervalMs') }
    case 'points': return { label: t('scopesActionEditor.points') }
    case 'format':
      return { label: t('scopesActionEditor.imageFormat'), format: value => String(value).toUpperCase() }
    case 'acquire_mode':
      return choice('scopesActionEditor.acquireMode',
        { normal: 'scopesActionEditor.normal', current: 'scopesActionEditor.current' })
    default:
      return null
  }
}
// A literal binding is the parameter's fixed value, so it is formatted
// with the parameter's own label rules (channels as CH1, CH2, choices by
// name) instead of as a raw scalar.
function bindingText(ctx: Context, spec: ParamSpec | null, binding: unknown): string {
  if (isOperand(binding) && binding.source === 'literal' && binding.value === null)
    return ctx.t('example.noValue')
  if (isOperand(binding) && binding.source === 'literal' && spec?.format) {
    const formatted = spec.format(binding.value)
    if (formatted !== null)
      return ctx.t('inputValueEditor.fixedValue') + ' ' + formatted + (spec.suffix ?? '')
  }
  const suffix = spec?.suffix && isOperand(binding) && binding.source === 'literal' ? spec.suffix : ''
  return sourceText(ctx, binding) + suffix
}
// Known parameters that cannot take effect for this tool/action/mode
// are not teaching content: Core rejects or ignores them (a stored
// delimiter in single mode, a range in CW, RX settings on Send).
// Unknown keys are always retained so new data stays recognizable,
// and an unknown tool/action/mode disables gating entirely.
const KNOWN_PARAMS = new Set(['channel', 'source_channel', 'channels', 'voltage', 'current',
  'frequency', 'amplitude', 'offset', 'phase', 'waveform', 'duty_cycle',
  'resistance', 'power', 'vdrop', 'mode', 'range', 'rise_slew',
  'fall_slew', 'path', 'tx_format', 'tx_value', 'delimiter_format', 'delimiter_value',
  'receive_mode', 'max_bytes', 'expected_bytes', 'idle_gap_ms', 'fail_on_read_timeout',
  'enable_rx_text', 'on', 'off', 'query', 'volts_per_division', 'volts', 'seconds_per_division',
  'seconds', 'level', 'slope', 'item', 'trigger_timeout_ms', 'trigger_poll_interval_ms',
  'points', 'format', 'acquire_mode'])
function applicableParams(toolKind: string | undefined, action: string,
  args: Record<string, unknown>): Set<string> | null {
  const serialRx = (mode: unknown) => {
    const base = ['receive_mode', 'fail_on_read_timeout', 'enable_rx_text']
    if (mode === 'delimiter') return [...base, 'delimiter_format', 'delimiter_value', 'max_bytes']
    if (mode === 'fixed') return [...base, 'expected_bytes']
    if (mode === 'idle') return [...base, 'idle_gap_ms', 'max_bytes']
    if (mode === 'single') return [...base, 'max_bytes']
    return null
  }
  switch (toolKind) {
    case 'meters':
      return action === 'measure' ? new Set() : null
    case 'powers':
      if (action === 'set-output') return new Set(['channel', 'voltage', 'current'])
      return ['measure', 'output-on', 'output-off', 'protection-status'].includes(action)
        ? new Set(['channel']) : null
    case 'serial': {
      if (action === 'send') return new Set(['tx_format', 'tx_value'])
      if (action === 'send-file') return new Set(['path'])
      if (action !== 'receive' && action !== 'query') return null
      const mode = args.receive_mode ?? (action === 'receive' ? 'single' : 'delimiter')
      const rx = serialRx(mode)
      return rx ? new Set(action === 'query' ? ['tx_format', 'tx_value', ...rx] : rx) : null
    }
    case 'scopes': {
      const table: Record<string, string[]> = {
        'channel-display': ['channel', 'on', 'off', 'query'],
        'channel-scale': ['channel', 'volts_per_division'],
        'channel-offset': ['channel', 'volts'],
        'timebase-scale': ['seconds_per_division'],
        'timebase-position': ['seconds'],
        'trigger-edge': ['source_channel', 'level', 'slope'],
        'single-wait': ['trigger_timeout_ms', 'trigger_poll_interval_ms'],
        measure: ['channel', 'item'],
        capture: ['channel', 'points'],
        screenshot: ['format'],
        autoscale: ['source_channel', 'acquire_mode', 'channels'],
      }
      return table[action] ? new Set(table[action]) : null
    }
    case 'electronicload': {
      if (action !== 'set-load')
        return ['input-on', 'input-off', 'measure', 'input-state', 'readback', 'protection-status']
          .includes(action) ? new Set() : null
      const setpoint: Record<string, string[]> = {
        CC: ['current', 'rise_slew', 'fall_slew'], CV: ['voltage'], CR: ['resistance'],
        CW: ['power'], 'CR-LED': ['resistance', 'vdrop'],
      }
      const keys = typeof args.mode === 'string' ? setpoint[args.mode] : undefined
      return keys ? new Set(['mode', ...(args.mode === 'CW' ? [] : ['range']), ...keys]) : null
    }
    default:
      return null
  }
}
const paramVisible = (applicable: Set<string> | null, key: string) =>
  !applicable || !KNOWN_PARAMS.has(key) || applicable.has(key)
// Effective defaults the wire may omit (old Serial templates, Scopes
// single-wait) are restored so the teaching shows what will run;
// explicit values and bindings are never overwritten.
function withParamDefaults(toolKind: string | undefined, action: string,
  args: Record<string, unknown>, bindings: Record<string, unknown>): Record<string, unknown> {
  const defaults: [string, unknown][] = []
  if (toolKind === 'serial' && (action === 'receive' || action === 'query')) {
    const mode = args.receive_mode ?? (action === 'receive' ? 'single' : 'delimiter')
    defaults.push(['receive_mode', mode])
    if (mode !== 'fixed') defaults.push(['max_bytes', 1024])
    defaults.push(['fail_on_read_timeout', false], ['enable_rx_text', false])
  }
  if (toolKind === 'scopes' && action === 'single-wait')
    defaults.push(['trigger_timeout_ms', 5000], ['trigger_poll_interval_ms', 100])
  if (toolKind === 'scopes' && action === 'screenshot')
    defaults.push(['format', 'png'])
  const missing = defaults.filter(([key]) => !(key in args) && !(key in bindings))
  return missing.length ? { ...args, ...Object.fromEntries(missing) } : args
}
function parameterLines(ctx: Context, toolKind: string | undefined, action: string,
  storedArgs: Record<string, unknown>, bindings: Record<string, unknown>,
  effective = true): ReadableLine[] {
  // Effective mode (workflow overview) shows a bound parameter by its
  // data source. Arguments mode shows only the stored parameters the
  // author selected; data sources belong to the Bindings field alone.
  const args = withParamDefaults(toolKind, action, storedArgs, bindings)
  const applicable = applicableParams(toolKind, action, args)
  const keys = (effective
    ? [...Object.keys(args), ...Object.keys(bindings).filter(key => !(key in args))]
    : Object.keys(args)).filter(key => paramVisible(applicable, key))
  return keys.flatMap(key => {
    const spec = paramSpec(ctx, toolKind, action, key)
    if (effective && key in bindings) {
      const label = spec?.label || (key === 'channel' ? ctx.t('app.channel') : key)
      return [line(label + ': ' + bindingText(ctx, spec, bindings[key]))]
    }
    const value = args[key]
    if (isEmptyValue(value)) return []
    if (!spec) return genericLines(ctx, key, value)
    const formatted = spec.format ? spec.format(value) : scalarText(ctx, value)
    if (formatted === null) return genericLines(ctx, spec.label || key, value)
    return [line((spec.label ? spec.label + ': ' : '') + formatted + (spec.suffix ?? ''))]
  })
}
function bindingLines(ctx: Context, toolKind: string | undefined, action: string,
  bindings: Record<string, unknown>): ReadableLine[] {
  // The Bindings field is explicitly selected by the author, so every
  // stored source stays recognizable here even if it cannot take
  // effect; applicability filtering applies to Arguments/overview.
  return Object.entries(bindings).flatMap(([key, binding]) => {
    const spec = paramSpec(ctx, toolKind, action, key)
    const label = spec?.label || (key === 'channel' ? ctx.t('app.channel') : key)
    return [line(label + ': ' + bindingText(ctx, spec, binding))]
  })
}
function processArgumentLines(ctx: Context, step: WorkflowStep): ReadableLine[] {
  if (step.type !== 'string-process' && step.type !== 'byte-process' && step.type !== 'array-process') return []
  const kind = step.type === 'byte-process' ? step.operation.kind : step.operation
  return Object.entries(step.arguments).map(([key, value]) => {
    const label = key !== 'input' ? ctx.t('process.parameter.' + key)
      : step.type === 'array-process' ? ctx.t('process.inputArray')
      : step.type === 'string-process' || kind === 'text-to-hex' ? ctx.t('process.inputString')
      : kind === 'number-to-hex' ? ctx.t('process.inputNumber') : ctx.t('process.inputHex')
    return line((label === 'process.parameter.' + key ? key : label) + ': ' + sourceText(ctx, value))
  })
}
function argumentLines(ctx: Context, step: WorkflowStep, effective = true): ReadableLine[] {
  const t = ctx.t
  // A missing or empty stored name reads as the empty-string marker,
  // never as the word "undefined"; a stored name containing that word
  // is kept verbatim by scalarText.
  const nameText = (value: unknown) => scalarText(ctx, value) ?? t('example.emptyString')
  switch (step.type) {
    case 'tool-action': {
      const tool = ctx.view?.template.tool_instances.find(item => item.id === step.target)
      return parameterLines(ctx, tool?.tool, step.action, step.arguments ?? {}, step.bindings ?? {}, effective)
    }
    case 'wait':
      return [line(t('app.durationMs') + ': ' + numText(ctx, step.duration_ms))]
    case 'for':
      return [line(t('app.loopVariable') + ': ' + nameText(step.variable)),
        line(t('app.start') + ': ' + nameText(step.range?.start)),
        line(t('app.stop').trim() + ': ' + nameText(step.range?.stop)),
        line(t('app.step') + ': ' + nameText(step.range?.step))]
    case 'while':
      return [line(conditionText(ctx, step.left, step.operator, step.right)),
        line(t('app.maxIterations') + ': ' + (step.max_iterations === null ? t('app.unlimited') : numText(ctx, step.max_iterations)))]
    case 'if':
      return [line(conditionText(ctx, step.left, step.operator, step.right))]
    case 'assert':
      return [line(conditionText(ctx, step.left, step.operator, step.right)),
        ...(step.message ? [line(t('app.failureMessage') + ': ' + step.message)] : [])]
    case 'set-variable':
      return [line(t('app.variable') + ': ' + nameText(step.variable)),
        line(t('example.source') + ': ' + sourceText(ctx, step.value))]
    case 'output': {
      const lines = [...(effective ? [line(t('app.outputName') + ': ' + nameText(step.name))] : []),
        line(t('app.pageName') + ': ' + nameText(step.page)),
        line(t('example.source') + ': ' + sourceText(ctx, step.value))]
      if (step.time_format?.kind === 'elapsed-time')
        lines.push(line(t('inputValueEditor.timeFormat') + ': ' + t('timeFormat.' + step.time_format.format)))
      else if (step.time_format?.kind === 'timestamp') {
        lines.push(line(t('inputValueEditor.includeDate') + ': ' + onOff(ctx, step.time_format.include_date)))
        lines.push(line(t('inputValueEditor.includeUTCOffset') + ': ' + onOff(ctx, step.time_format.include_utc_offset)))
      }
      return lines
    }
    case 'show-message': {
      const target = t('messages.' + step.target)
      return [...(effective ? [line(t('showMessageEditor.targetMessage') + ': ' +
          (target === 'messages.' + step.target ? step.target : target))] : []),
        ...step.fields.map(field => field.kind === 'text'
          ? line(t('showMessageEditor.text') + ': ' + (field.text || t('example.emptyString')) +
            ' · ' + t('showMessageEditor.newlineAfterThisField') + ': ' + onOff(ctx, field.newline))
          : line(t('showMessageEditor.output') + ': ' +
            sourceText(ctx, { source: 'step-output', step_id: field.step_id, pointer: field.pointer }) +
            ' · ' + t('showMessageEditor.newlineAfterThisField') + ': ' + onOff(ctx, field.newline)))]
    }
    case 'string-process':
    case 'array-process': {
      const operationLabel = t('process.operation.' + step.operation)
      return [line(t('process.operation') + ': ' +
          (operationLabel === 'process.operation.' + step.operation ? step.operation : operationLabel)),
        ...processArgumentLines(ctx, step)]
    }
    case 'byte-process': {
      const operation = step.operation
      const operationLabel = t('process.operation.' + operation.kind)
      return [line(t('process.operation') + ': ' +
          (operationLabel === 'process.operation.' + operation.kind ? operation.kind : operationLabel)),
        ...processArgumentLines(ctx, step),
        ...('byte_order' in operation ? [line(t('process.byteOrder') + ': ' +
          t(operation.byte_order === 'msb-first' ? 'process.msbFirst' : 'process.lsbFirst'))] : []),
        ...('number_format' in operation ? [line(t('process.numberFormat') + ': ' +
          t(operation.number_format === 'signed' ? 'process.signed' : 'process.unsigned'))] : [])]
    }
    case 'background':
      return step.action === 'worker-on' || step.action === 'worker-off' || step.capture
        ? [line(t('app.simultaneousCapture').trim() + ': ' + onOff(ctx, step.capture))] : []
    case 'bg-interaction': {
      const operation = step.operation
      const lines: ReadableLine[] = []
      if (operation.kind === 'command') {
        const command = commandText(ctx, operation.command)
        lines.push(line(t('interactionEditor.command') + ': ' + command))
        if ('arguments' in operation)
          lines.push(...parameterLines(ctx, 'serial',
            operation.command === 'serial-send' ? 'send' : 'send-file',
            operation.arguments ?? {}, operation.bindings ?? {}, effective))
        lines.push(line(t('interactionEditor.waitForCompletion') + ': ' + onOff(ctx, operation.wait_for_completion)))
      } else if (operation.kind === 'get-buffer-data') {
        lines.push(line(t('interactionEditor.readMode') + ': ' +
          t(operation.read_mode === 'peek' ? 'example.readModePeek' : 'example.readModePop')))
        lines.push(operation.selection.kind === 'all'
          ? line(t('interactionEditor.getMode') + ': ' + t('scopesActionEditor.all'))
          : line(t('interactionEditor.count') + ': ' + sourceText(ctx, operation.selection.count)))
      } else if (operation.kind === 'get-command-result') {
        const source = ctx.entries.find(entry => entry.step.id === operation.source_step)
        lines.push(line(t('interactionEditor.sourceBGCommandStep') + ': ' + (source
          ? t('example.stepPosition', { position: source.position }) + ' · ' + stepName(ctx, source)
          : t('example.referenceUnavailable') + ': ' + operation.source_step)))
      }
      if (step.timeout_ms !== null && step.timeout_ms !== undefined)
        lines.push(line(t('interactionEditor.stepTimeoutMs') + ': ' + numText(ctx, step.timeout_ms)))
      return lines
    }
    default: {
      const { id: _id, type: _type, name: _name, target: _target, background_id: _bg,
        action: _action, steps: _steps, then_steps: _then, else_steps: _else, ...settings } =
        step as unknown as Record<string, unknown>
      return entriesOf(settings).flatMap(([key, value]) => genericLines(ctx, key, value))
    }
  }
}
// Only the data sources, independently of the full parameters: selecting
// Bindings must not pull in unselected Arguments, and vice versa.
function stepBindingLines(ctx: Context, step: WorkflowStep): ReadableLine[] | null {
  const t = ctx.t
  if (step.type === 'tool-action') {
    if (!step.bindings || !Object.keys(step.bindings).length) return null
    const tool = ctx.view?.template.tool_instances.find(item => item.id === step.target)
    return bindingLines(ctx, tool?.tool, step.action, step.bindings)
  }
  if (step.type === 'bg-interaction') {
    const operation = step.operation
    if (operation.kind === 'command' && 'bindings' in operation && operation.bindings &&
        Object.keys(operation.bindings).length)
      return bindingLines(ctx, 'serial', operation.command === 'serial-send' ? 'send' : 'send-file', operation.bindings)
    if (operation.kind === 'get-buffer-data' && operation.selection.kind === 'count')
      return [line(t('interactionEditor.count') + ': ' + sourceText(ctx, operation.selection.count))]
    return null
  }
  if (step.type === 'show-message') {
    const outputs = step.fields.flatMap(field => field.kind === 'output' ? [field] : [])
    if (!outputs.length) return null
    return outputs.map((field, index) => line(t('showMessageEditor.output') +
      (outputs.length > 1 ? ' ' + (index + 1) : '') + ': ' +
      sourceText(ctx, { source: 'step-output', step_id: field.step_id, pointer: field.pointer }) +
      ' · ' + t('showMessageEditor.newlineAfterThisField') + ': ' + onOff(ctx, field.newline)))
  }
  if (step.type === 'output' || step.type === 'set-variable')
    return [line(t('example.source') + ': ' + sourceText(ctx, step.value))]
  if (step.type === 'if' || step.type === 'while' || step.type === 'assert')
    return [line(t('inputValueEditor.left') + ': ' + sourceText(ctx, step.left)),
      line(t('inputValueEditor.right') + ': ' + sourceText(ctx, step.right))]
  if (step.type === 'string-process' || step.type === 'byte-process' || step.type === 'array-process') {
    const lines = processArgumentLines(ctx, step)
    return lines.length ? lines : null
  }
  return null
}

// Chart source traces each output field back to the step that produces
// it, so the reader sees where the plotted values come from.
function outputSourceText(ctx: Context, chart: Chart, output: string): string {
  const entry = ctx.entries.find(item => item.step.type === 'output' &&
    item.step.name === output && item.step.page === chart.page)
  if (!entry || entry.step.type !== 'output') return ctx.t('example.referenceUnavailable')
  return sourceText(ctx, entry.step.value)
}
function chartSourceLines(ctx: Context, chart: Chart): ReadableLine[] {
  const t = ctx.t
  if (chart.source) {
    const fieldLabels: Record<string, string> = {
      value: 'resultFields.value', unit: 'resultFields.unit', rx_hex: 'resultFields.rXHex',
      rx_bytes: 'resultFields.rXBytes', tx_hex: 'resultFields.tXHex', tx_bytes: 'resultFields.tXBytes',
    }
    const measurement = ctx.view?.template.backgrounds
      ?.find(item => item.id === chart.source!.background_id)?.scopes_measurements
      ?.find(item => item.id === chart.source!.field)
    return [line(t('app.background') + ': ' + backgroundName(ctx, chart.source.background_id)),
      line(t('example.outputField') + ': ' + (measurement
        ? channelText(ctx, measurement.channel) + ' · ' + enumLabel(t, 'capability', measurement.item)
        : fieldLabels[chart.source.field]
          ? t(fieldLabels[chart.source.field]) : chart.source.field)),
      line(t('chartSettings.xAxis') + ': ' + t(chart.source.x_axis === 'elapsed' ? 'inputValueEditor.elapsedTime'
        : chart.source.x_axis === 'timestamp' ? 'inputValueEditor.timestamp' : 'chartSettings.iteration'))]
  }
  return [...(chart.page ? [line(t('outputCharts.page') + ': ' + chart.page)] : []),
    ...(chart.outputs ?? []).map(output =>
      line(t('example.outputField') + ': ' + output + ' (' + outputSourceText(ctx, chart, output) + ')'))]
}

// Effective chart settings: the type always, plus settings that differ
// from the defaults a new chart starts with. Custom values (including
// 0, off and an empty axis title) are kept; settings that cannot affect
// the current chart type are not teaching content.
function chartSettingLines(ctx: Context, chart: Chart): ReadableLine[] {
  const t = ctx.t
  const typeLabels: Record<string, string> = {
    line: 'chartSettings.line', scatter: 'chartSettings.xYScatter', column: 'chartSettings.column',
    area: 'chartSettings.area', bar: 'chartSettings.bar', combo: 'chartSettings.combo',
    histogram: 'chartSettings.histogram', boxplot: 'chartSettings.boxAmpWhisker',
  }
  const axisLines = (labelKey: string, axis: Chart['x_axis'], defaultTitle: string, defaultGrid: boolean, numeric = true) => {
    if (!isRecord(axis)) return genericLines(ctx, t(labelKey), axis)
    const known = new Set(['title', 'min', 'max', 'interval', 'show_labels', 'show_ticks', 'show_major_grid'])
    const nested = [
      ...(axis.title !== defaultTitle
        ? [line(t('chartSettings.title') + ': ' + (axis.title || t('example.emptyString')), 1)] : []),
      ...(numeric && axis.min !== null && axis.min !== undefined
        ? [line(t('chartSettings.minimum') + ': ' + numText(ctx, axis.min), 1)] : []),
      ...(numeric && axis.max !== null && axis.max !== undefined
        ? [line(t('chartSettings.maximum') + ': ' + numText(ctx, axis.max), 1)] : []),
      ...(numeric && axis.interval !== null && axis.interval !== undefined
        ? [line(t('chartSettings.majorUnit') + ': ' + numText(ctx, axis.interval), 1)] : []),
      ...(axis.show_labels !== true
        ? [line(t('chartSettings.showLabels') + ': ' + onOff(ctx, axis.show_labels), 1)] : []),
      ...(axis.show_ticks !== true
        ? [line(t('chartSettings.showTickMarks') + ': ' + onOff(ctx, axis.show_ticks), 1)] : []),
      ...(axis.show_major_grid !== defaultGrid
        ? [line(t('chartSettings.showMajorGridlines') + ': ' + onOff(ctx, axis.show_major_grid), 1)] : []),
      ...entriesOf(axis).filter(([key]) => !known.has(key))
        .flatMap(([key, value]) => genericLines(ctx, key, value, 1)),
    ]
    return nested.length ? [line(t(labelKey)), ...nested] : []
  }
  const group = (label: string, nested: ReadableLine[]) =>
    nested.length ? [line(label), ...nested] : []
  const handlers: Record<string, () => ReadableLine[]> = {
    type: () => [line(t('chartSettings.chartType') + ': ' + enumText(ctx, typeLabels, chart.type))],
    scatter_x_output: () => chart.type === 'scatter' && chart.scatter_x_output
      ? [line(t('chartSettings.xSource') + ': ' + chart.scatter_x_output +
        ' (' + outputSourceText(ctx, chart, chart.scatter_x_output) + ')')] : [],
    scatter: () => {
      if (chart.type !== 'scatter' || !isRecord(chart.scatter)) return []
      const known = new Set(['display', 'marker_size', 'line_width'])
      return group(t('chartSettings.scatter'), [
        ...(chart.scatter.display !== 'markers' ? [line(t('chartSettings.display') + ': ' + enumText(ctx, {
          markers: 'chartSettings.markers', lines: 'chartSettings.lines', 'lines-markers': 'chartSettings.linesMarkers',
        }, chart.scatter.display), 1)] : []),
        ...(chart.scatter.display !== 'lines' && chart.scatter.marker_size !== 4
          ? [line(t('chartSettings.markerSize') + ': ' + numText(ctx, chart.scatter.marker_size), 1)] : []),
        ...(chart.scatter.display !== 'markers' && chart.scatter.line_width !== 2
          ? [line(t('chartSettings.lineWidth') + ': ' + numText(ctx, chart.scatter.line_width), 1)] : []),
        ...entriesOf(chart.scatter).filter(([key]) => !known.has(key))
          .flatMap(([key, value]) => genericLines(ctx, key, value, 1)),
      ])
    },
    line: () => chart.type !== 'line' ? [] : group(t('chartSettings.tab.Series'),
      entriesOf(isRecord(chart.line) ? chart.line.series : undefined).filter(([output]) => (chart.outputs ?? []).includes(output)).flatMap(([output, series]) =>
        isRecord(series) && series.markers === true
          ? [line(output + ': ' + t('chartSettings.linesMarkers'), 1)]
          : genericLines(ctx, output, isRecord(series)
            ? Object.fromEntries(entriesOf(series).filter(([key]) => key !== 'markers')) : series, 1))),
    marker_styles: () => group(t('chartSettings.style'),
      entriesOf(chart.marker_styles).filter(([output]) => (chart.outputs ?? []).includes(output) && (
        chart.type === 'line' ? isRecord(chart.line?.series?.[output]) &&
            (chart.line.series[output] as Record<string, unknown>).markers === true
          : chart.type === 'scatter' ? chart.scatter?.display !== 'lines'
          : chart.type === 'combo' ? isRecord(chart.combo?.series?.[output]) &&
              (chart.combo.series[output] as Record<string, unknown>).kind === 'line' &&
              (chart.combo.series[output] as Record<string, unknown>).markers === true
          : false)).flatMap(([output, style]) => {
        if (!isRecord(style)) return genericLines(ctx, output, style, 1)
        const known = new Set(['shape', 'size', 'fill_color', 'border_color'])
        const parts = [
          ...(style.shape ? [t('chartSettings.markerShape') + ' ' + enumText(ctx, {
            circle: 'chartSettings.circle', square: 'chartSettings.square',
            diamond: 'chartSettings.diamond', triangle: 'chartSettings.triangle',
          }, style.shape)] : []),
          ...(style.size !== undefined && chart.type !== 'scatter'
            ? [t('chartSettings.markerSize') + ' ' + numText(ctx, style.size)] : []),
          ...(style.fill_color ? [t('chartSettings.markerFill') + ' ' + style.fill_color] : []),
          ...(style.border_color ? [t('chartSettings.markerBorder') + ' ' + style.border_color] : []),
        ]
        return [...(parts.length ? [line(output + ': ' + parts.join(' · '), 1)] : []),
          ...entriesOf(style).filter(([key]) => !known.has(key))
            .flatMap(([key, value]) => genericLines(ctx, key, value, 2))]
      })),
    series_colors: () => chart.type === 'boxplot' ? [] : group(t('chartSettings.seriesColors'),
      entriesOf(chart.series_colors).filter(([output]) => (chart.outputs ?? []).includes(output)).flatMap(([output, color]) => genericLines(ctx, output, color, 1))),
    show_legend: () => chart.type !== 'histogram' && chart.type !== 'boxplot' && chart.show_legend === false
      ? [line(t('chartSettings.showLegend') + ': ' + onOff(ctx, false))] : [],
    legend_position: () => chart.type !== 'histogram' && chart.type !== 'boxplot' &&
      chart.show_legend !== false && chart.legend_position !== 'top'
      ? [line(t('chartSettings.legendPosition') + ': ' + enumText(ctx, {
        top: 'chartSettings.top', bottom: 'chartSettings.bottom',
        left: 'chartSettings.left', right: 'chartSettings.right',
      }, chart.legend_position))] : [],
    image_background: () => chart.image_background !== 'light'
      ? [line(t('chartSettings.background') + ': ' + enumText(ctx,
        { light: 'chartSettings.light', dark: 'chartSettings.dark' }, chart.image_background))] : [],
    // Raw-data display only affects line rendering.
    show_all_raw_data: () => chart.type === 'line' && chart.show_all_raw_data === true
      ? [line(t('chartSettings.showAllRawData') + ': ' + onOff(ctx, true))] : [],
    zoom: () => {
      if (!['line', 'area', 'column', 'combo'].includes(chart.type)) return []
      if (!isRecord(chart.zoom)) return genericLines(ctx, t('chartSettings.zoom'), chart.zoom)
      const known = new Set(['enabled', 'show_slider'])
      const nested = [
        ...(chart.zoom.enabled ? [line(t('chartSettings.enableZoom') + ': ' + onOff(ctx, true), 1)] : []),
        ...(chart.zoom.enabled && chart.zoom.show_slider === false
          ? [line(t('chartSettings.showZoomSlider') + ': ' + onOff(ctx, false), 1)] : []),
        ...entriesOf(chart.zoom).filter(([key]) => !known.has(key))
          .flatMap(([key, value]) => genericLines(ctx, key, value, 1)),
      ]
      return group(t('chartSettings.zoom'), nested)
    },
    x_axis: () => axisLines(chart.type === 'bar' ? 'chartSettings.yAxis' : 'chartSettings.xAxis',
      chart.x_axis,
      chart.source ? (chart.source.x_axis === 'elapsed' ? 'Elapsed Time (s)'
        : chart.source.x_axis === 'timestamp' ? 'Timestamp' : 'Sample Index')
        : chart.type === 'scatter' ? (chart.scatter_x_output ?? 'Iteration')
        : chart.type === 'histogram' ? (chart.outputs?.[0] ?? '')
        : chart.type === 'boxplot' ? '' : 'Iteration',
      false, chart.type !== 'histogram' && chart.type !== 'boxplot'),
    y_axis: () => axisLines(chart.type === 'bar' ? 'chartSettings.xAxis'
        : chart.type === 'combo' ? 'chartSettings.leftYAxis' : 'chartSettings.yAxis',
      chart.y_axis, chart.type === 'histogram' ? 'Count' : '', true),
    combo: () => {
      if (chart.type !== 'combo' || !isRecord(chart.combo)) return []
      const stored = isRecord(chart.combo.series) ? chart.combo.series : {}
      const series = group(t('chartSettings.tab.Series'),
        [...(chart.outputs ?? [])]
          .flatMap((output, index) => {
          const item = stored[output] ?? (index === 0
            ? { kind: 'column', axis: 'left', markers: false }
            : { kind: 'line', axis: 'right', markers: false })
          if (!isRecord(item)) return genericLines(ctx, output, item, 1)
          const parts = [enumText(ctx, { line: 'chartSettings.line', column: 'chartSettings.column' }, item.kind),
            t(item.axis === 'right' ? 'chartSettings.rightY' : 'chartSettings.leftY'),
            ...(item.markers ? [t('chartSettings.linesMarkers')] : [])]
          return [line(output + ': ' + parts.join(' · '), 1)]
        }))
      const hasRight = (chart.outputs ?? []).some((output, index) => {
        const item = stored[output]
        return isRecord(item) ? item.axis === 'right' : index > 0
      })
      return [...series, ...(hasRight
        ? axisLines('chartSettings.rightYAxis', chart.combo.right_axis, '', false) : [])]
    },
    histogram: () => {
      if (chart.type !== 'histogram' || !isRecord(chart.histogram)) return []
      const known = new Set(['mode', 'value', 'show_normal_curve', 'mean', 'std_dev'])
      const nested = [
        ...(chart.histogram.mode !== 'auto'
          ? [line(t('chartSettings.bins') + ': ' + enumText(ctx, {
            auto: 'chartSettings.auto', count: 'chartSettings.count', width: 'chartSettings.width',
          }, chart.histogram.mode) +
            (chart.histogram.value !== null && chart.histogram.value !== undefined
              ? ' ' + numText(ctx, chart.histogram.value) : ''), 1)] : []),
        ...(chart.histogram.show_normal_curve
          ? [line(t('chartSettings.showNormalCurve') + ': ' + onOff(ctx, true), 1)] : []),
        ...(chart.histogram.mean !== null && chart.histogram.mean !== undefined
          ? [line(t('chartSettings.mean') + ': ' + numText(ctx, chart.histogram.mean), 1)] : []),
        ...(chart.histogram.std_dev !== null && chart.histogram.std_dev !== undefined
          ? [line(t('chartSettings.stdDev') + ': ' + numText(ctx, chart.histogram.std_dev), 1)] : []),
        ...entriesOf(chart.histogram).filter(([key]) => !known.has(key))
          .flatMap(([key, value]) => genericLines(ctx, key, value, 1)),
      ]
      return group(t('chartSettings.histogram'), nested)
    },
    box_plot: () => chart.type === 'boxplot' && isRecord(chart.box_plot) && chart.box_plot.show_outliers === false
      ? [line(t('chartSettings.showOutliers') + ': ' + onOff(ctx, false))] : [],
  }
  const skip = new Set(['id', 'page', 'source', 'outputs', 'title'])
  const lines: ReadableLine[] = []
  for (const [key, value] of entriesOf(chart)) {
    if (skip.has(key)) continue
    lines.push(...(handlers[key] ? handlers[key]() : genericLines(ctx, key, value)))
  }
  return lines
}

export type ReadableReference =
  | { title: string; fields: ReadableField[] }
  | { unavailable: string }

// The reader and Convert use the same selected, current configuration.
export function readableReference(content: ReferenceContent, view: ReferenceView | undefined | null,
  readable: ReadableContext): ReadableReference {
  const ctx = makeContext(view, readable)
  const selected = (title: string, values: Record<string, ReadableLine[] | null>): ReadableReference => ({
    title,
    // The author's selected order wins; duplicates and unknown fields
    // are dropped instead of being rearranged into a fixed order.
    fields: [...new Set(content.props.fields)]
      .filter(key => referenceFieldOrder[content.type].includes(key))
      .flatMap(key => {
        const lines = values[key]
        return lines?.length ? [{ key, label: ctx.t('example.' + key), lines }] : []
      }),
  })
  if (content.type === 'step-reference') {
    const target = resolveTarget(view, 'step', content.props.identity)
    const entry = ctx.entries.find(item => item.step.id === target)
    if (!entry) return { unavailable: formerTarget(view, 'step', content.props.identity) }
    const step = entry.step
    const targetLines = step.type === 'tool-action'
      ? [line((() => {
        const tool = view?.template.tool_instances.find(item => item.id === step.target)
        return tool ? toolName(ctx, tool) : ctx.t('example.referenceUnavailable') + ': ' + step.target
      })())]
      : step.type === 'bg-interaction' || step.type === 'background'
        ? [line(backgroundName(ctx, step.background_id))]
        : step.type === 'show-message'
          ? [line((() => {
            const label = ctx.t('messages.' + step.target)
            return label === 'messages.' + step.target ? step.target : label
          })())]
          : null
    const args = argumentLines(ctx, step, false)
    const bothSelected = content.props.fields.includes('arguments') &&
      content.props.fields.includes('bindings')
    // For these steps the Bindings field is wholly derived from the same
    // operands Arguments already shows, so selecting both omits the
    // derived section instead of repeating it in another wording.
    const derivedBindings = ['if', 'while', 'assert', 'show-message', 'output', 'set-variable',
      'string-process', 'byte-process', 'array-process'].includes(step.type) ||
      (step.type === 'bg-interaction' && step.operation.kind === 'get-buffer-data' &&
        step.operation.selection.kind === 'count')
    const bindings = bothSelected && derivedBindings ? null : stepBindingLines(ctx, step)
    return selected(entry.position + ' · ' + stepName(ctx, entry), {
      name: [line(stepName(ctx, entry, true))],
      position: [line(entry.position)],
      type: [line(stepTypeText(ctx, step))],
      target: targetLines,
      arguments: args.length ? args : null,
      bindings: bindings?.length ? bindings : null,
    })
  }
  if (content.type === 'tool-reference') {
    const tool = view?.template.tool_instances.find(item => item.id === resolveTarget(view, 'tool', content.props.identity))
    if (!tool) return { unavailable: formerTarget(view, 'tool', content.props.identity) }
    const setup = setupLines(ctx, tool)
    return selected(toolName(ctx, tool), {
      name: [line(toolName(ctx, tool))],
      tool: [line(toolTypeLabel(tool.tool))],
      // No initial setup (for example Powers) means no setup section,
      // not an empty box claiming the device was configured.
      setup: setup.length ? setup : null,
    })
  }
  const chart = view?.template.output_views?.charts.find(item => item.id === content.props.chart_id)
  if (!chart) return { unavailable: content.props.chart_id }
  const settings = chartSettingLines(ctx, chart)
  return selected(chartName(ctx, chart), {
    title: [line(chartName(ctx, chart))],
    source: chartSourceLines(ctx, chart),
    settings: settings.length ? settings : null,
  })
}

// Exact decimal equality with 1, without floating point. The decimal
// contract allows an optional sign, digits, underscore separators
// between digits and one point; exponent notation is not part of it,
// so it is never guessed to be the default.
export function decimalIsOne(value: string): boolean {
  const text = String(value)
  const digits = text.startsWith('+') ? text.slice(1) : text
  if (!/^[0-9]/.test(digits)) return false
  for (let index = 0; index < digits.length; index++) {
    if (digits[index] === '_' &&
      !(/[0-9]/.test(digits[index - 1] ?? '') && /[0-9]/.test(digits[index + 1] ?? '')))
      return false
  }
  const cleaned = digits.replaceAll('_', '')
  const [integer, fraction = ''] = cleaned.split('.')
  return cleaned.split('.').length <= 2 &&
    integer.replace(/^0+/, '') === '1' && /^0*$/.test(fraction)
}

// One correct position, the action name and a short parameter summary.
// The position comes from the current workflow, so a selected root that
// is step 3 stays step 3 instead of being renumbered from 1.
export function overviewStepText(entry: StepEntry, view: ReferenceView | undefined | null,
  readable: ReadableContext): { title: string; summary: string; text: string } {
  const ctx = makeContext(view, readable)
  const step = entry.step
  // The summary carries the output/variable name, so the title stays the
  // plain action name instead of repeating it.
  const title = entry.position + ' · ' + stepLabelText(ctx, step)
  // The overview lists every non-default parameter; truncating the tail
  // would hide settings (such as wait-for-completion or a timeout) that
  // change what the step does.
  let parts: string[]
  switch (step.type) {
    case 'wait':
      parts = [numText(ctx, step.duration_ms) + ' ms']
      break
    case 'output':
      parts = [(scalarText(ctx, step.name) ?? ctx.t('example.emptyString')) + ': ' + sourceText(ctx, step.value),
        ...(step.page ? [ctx.t('app.pageName') + ': ' + step.page] : []),
        ...(step.time_format?.kind === 'elapsed-time'
          ? [ctx.t('inputValueEditor.timeFormat') + ': ' + ctx.t('timeFormat.' + step.time_format.format)]
          : step.time_format?.kind === 'timestamp'
            ? [ctx.t('inputValueEditor.includeDate') + ': ' + onOff(ctx, step.time_format.include_date),
              ctx.t('inputValueEditor.includeUTCOffset') + ': ' + onOff(ctx, step.time_format.include_utc_offset)]
            : [])]
      break
    case 'set-variable':
      parts = [(scalarText(ctx, step.variable) ?? ctx.t('example.emptyString')) + ': ' + sourceText(ctx, step.value)]
      break
    case 'for':
      // A non-default increment changes what the loop does; the default
      // step of 1 stays implicit. Decimals keep their exact text, and
      // equality with 1 is exact: 1.0000000000000001 is a different
      // increment even though Number cannot tell it from 1.
      parts = !step.range?.step || decimalIsOne(step.range.step) ? [] : [ctx.t('app.step') + ' ' + step.range.step]
      break
    case 'while':
      parts = [conditionText(ctx, step.left, step.operator, step.right),
        ctx.t('app.maxIterations') + ': ' +
          (step.max_iterations === null ? ctx.t('app.unlimited') : numText(ctx, step.max_iterations))]
      break
    case 'if':
      parts = [conditionText(ctx, step.left, step.operator, step.right)]
      break
    case 'assert':
      parts = [conditionText(ctx, step.left, step.operator, step.right),
        ...(step.message ? [ctx.t('app.failureMessage') + ': ' + step.message] : [])]
      break
    case 'show-message': {
      const target = ctx.t('messages.' + step.target)
      parts = [target === 'messages.' + step.target ? step.target : target,
        ...step.fields.map(field => (field.kind === 'text'
          ? field.text || ctx.t('example.emptyString')
          : sourceText(ctx, { source: 'step-output', step_id: field.step_id, pointer: field.pointer })) +
          ' · ' + ctx.t('showMessageEditor.newlineAfterThisField') + ': ' + onOff(ctx, field.newline))]
      break
    }
    case 'tool-action': {
      parts = argumentLines(ctx, step).map(item => item.text)
      // Name the target whenever it distinguishes this step (custom name
      // or several tools of the same type), matching the HTML export;
      // identical parameters on two supplies must not look identical.
      const tool = view?.template.tool_instances.find(item => item.id === step.target)
      if (tool && (tool.display_name?.trim() ||
          (view?.template.tool_instances.filter(other => other.tool === tool.tool).length ?? 0) > 1))
        parts = [toolName(ctx, tool), ...parts]
      break
    }
    case 'background':
    case 'bg-interaction': {
      parts = argumentLines(ctx, step).map(item => item.text)
      // The title already names a background command; the summary
      // carries its parameters without repeating the command line.
      if (step.type === 'bg-interaction' && step.operation?.kind === 'command') {
        const operation = step.operation
        parts = parts.filter(part => part !==
          ctx.t('interactionEditor.command') + ': ' + commandText(ctx, operation.command))
      }
      // Name the background only when it distinguishes this step (several
      // backgrounds, or a target that no longer resolves), matching the
      // tool-action rule; a single background needs no prefix.
      const backgrounds = view?.template.backgrounds ?? []
      if (backgrounds.length > 1 || !backgrounds.some(item => item.id === step.background_id))
        parts = [backgroundName(ctx, step.background_id), ...parts]
      break
    }
    default:
      parts = argumentLines(ctx, step).map(item => item.text)
  }
  const summary = parts.filter(Boolean).join(' · ')
  return { title, summary, text: summary ? title + ' — ' + summary : title }
}

export type StepEntry = { step: WorkflowStep; position: string }
const siblingEntries = (steps: readonly WorkflowStep[], prefix = ''): StepEntry[] =>
  steps.map((step, index) => ({ step, position: prefix + (index + 1) }))

export function overviewBranches({ step, position }: StepEntry): { label?: 'thenBranch' | 'elseBranch'; entries: StepEntry[] }[] {
  if (step.type === 'if') return [
    { label: 'thenBranch', entries: siblingEntries(step.then_steps, position + '.IF.') },
    { label: 'elseBranch', entries: siblingEntries(step.else_steps, position + '.ELSE.') },
  ]
  return step.type === 'for' || step.type === 'while' ? [{ entries: siblingEntries(step.steps, position + '.') }] : []
}

export function overviewSections(view: ReferenceView | undefined | null, roots: readonly string[]):
  ({ key: string; entry: StepEntry } | { key: string; unavailable: string })[] {
  if (!roots.length) return siblingEntries(view?.template.workflow.steps ?? []).map(entry => ({ key: entry.step.id, entry }))
  const entries = stepEntries(view?.template.workflow.steps ?? [])
  return roots.map(root => ({
    root, index: entries.findIndex(item => item.step.id === resolveTarget(view, 'step', root)),
  })).sort((a, b) => (a.index < 0 ? entries.length : a.index) - (b.index < 0 ? entries.length : b.index))
    .map(({ root, index }) => index < 0
      ? { key: root, unavailable: formerTarget(view, 'step', root) }
      : { key: root, entry: entries[index] })
}

// Keep the whitespace definition aligned with the offline HTML renderer.
const referenceWhitespace = /[\p{White_Space}\uFEFF]/u

export function trimReferenceText(text?: string | null): string {
  const value = text ?? ''
  let start = 0
  let end = value.length
  while (start < end && referenceWhitespace.test(value[start])) start++
  while (end > start && referenceWhitespace.test(value[end - 1])) end--
  return value.slice(start, end)
}

// The reader shows one title per reference: the author's teaching
// title when it has visible text, otherwise the localized component
// name. Surrounding whitespace is not part of the title; the stored
// value and the target's real name are never changed.
export function teachingTitle(custom: string | undefined | null, fallback: string): string {
  return trimReferenceText(custom) || fallback
}

// Step summaries for the workflow overview, keyed by the current Step
// ID. In document order, the first visible Step Reference that still
// resolves to the Step and carries a non-blank summary supplies it;
// hidden subtrees, unresolved (deleted) identities and blank summaries
// never do, so a recreated Step with the same name or position cannot
// inherit a summary through anything but its own identity.
export function stepSummaries(blocks: Block[], view: ReferenceView | undefined | null): Map<string, string> {
  const summaries = new Map<string, string>()
  if (!view) return summaries
  const stepIds = new Set(stepEntries(view.template.workflow.steps).map(entry => entry.step.id))
  for (const { block } of flatten(blocks, true)) {
    if (block.content.type !== 'step-reference') continue
    const summary = trimReferenceText(block.content.props.step_summary)
    if (!summary) continue
    const target = resolveTarget(view, 'step', block.content.props.identity)
    if (target && stepIds.has(target) && !summaries.has(target)) summaries.set(target, summary)
  }
  return summaries
}

export function isReference(block: Block) {
  return block.content.type === 'step-reference' || block.content.type === 'workflow-overview' ||
    block.content.type === 'tool-reference' || block.content.type === 'chart-reference'
}
