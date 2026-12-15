import { allWorkflowSteps, type WorkflowStep } from '../workflow.ts'
import type { WorkflowDraft } from '../templateDraft'
import { referenceFieldOrder, type Block, type Identity, type ReferenceView, type Locate } from './model.ts'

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

export function referenceTargets(view: ReferenceView | undefined | null, kind: Locate['kind']) {
  if (!view) return []
  if (kind === 'chart') return (view.template.output_views?.charts ?? [])
    .filter(chart => !!chart.id).map((chart, index) => ({ id: chart.id!, label: chart.title || ('Chart ' + (index + 1)) }))
  const identities = new Map(view.identities.filter(identity => identity.kind === kind && !!identity.target)
    .map(identity => [identity.target, identity.id]))
  const targets = kind === 'step'
    ? stepEntries(view.template.workflow.steps).map(({ step, position }) => ({ target: step.id, label: position + ' · ' + step.id }))
    : view.template.tool_instances.map(tool => ({ target: tool.id, label: tool.display_name ? tool.display_name + ' (' + tool.id + ')' : tool.id }))
  return targets.flatMap(({ target, label }) => {
    const id = identities.get(target)
    return id ? [{ id, label }] : []
  })
}

type ReferenceContent = Extract<Block['content'], { type: 'step-reference' | 'tool-reference' | 'chart-reference' }>
type ReferenceDetails = { target: string; fields: { key: string; value: unknown }[] } | { unavailable: string }

// The reader and Convert use the same selected, current configuration.
export function referenceDetails(content: ReferenceContent, view: ReferenceView | undefined | null,
  labelStep: (step: WorkflowStep) => string): ReferenceDetails {
  const selected = (target: string, values: Record<string, unknown>): ReferenceDetails => ({
    target,
    fields: referenceFieldOrder[content.type].flatMap(key => content.props.fields.includes(key) && values[key] !== undefined
      ? [{ key, value: values[key] }] : []),
  })
  if (content.type === 'step-reference') {
    const target = resolveTarget(view, 'step', content.props.identity)
    const entry = view && stepEntries(view.template.workflow.steps).find(item => item.step.id === target)
    if (!entry) return { unavailable: formerTarget(view, 'step', content.props.identity) }
    const step = entry.step
    const { id: _id, type: _type, steps: _steps, then_steps: _then, else_steps: _else, bindings, ...settings } = step as unknown as Record<string, unknown>
    const bindingSettings = bindings ?? (step.type === 'bg-interaction' && step.operation.kind === 'command' && 'bindings' in step.operation ? step.operation.bindings : undefined) ??
      (step.type === 'bg-interaction' && step.operation.kind === 'get-buffer-data' && step.operation.selection.kind === 'count' ? { count: step.operation.selection.count } : undefined) ??
      (step.type === 'show-message' && step.fields.some(field => field.kind === 'output') ? step.fields.filter(field => field.kind === 'output') : undefined) ??
      (step.type === 'output' || step.type === 'set-variable' ? step.value : step.type === 'if' || step.type === 'while' || step.type === 'assert' ? { left: step.left, right: step.right } :
        step.type === 'string-process' || step.type === 'byte-process' || step.type === 'array-process' ? step.arguments : undefined)
    return selected(step.id, { name: labelStep(step) + ' (' + step.id + ')', position: entry.position, type: step.type,
      target: 'target' in step ? step.target : 'background_id' in step ? step.background_id : undefined,
      arguments: step.type === 'tool-action' ? step.arguments : settings, bindings: bindingSettings })
  }
  if (content.type === 'tool-reference') {
    const tool = view?.template.tool_instances.find(item => item.id === resolveTarget(view, 'tool', content.props.identity))
    if (!tool) return { unavailable: formerTarget(view, 'tool', content.props.identity) }
    return selected(tool.id, { name: tool.display_name ? tool.display_name + ' (' + tool.id + ')' : tool.id, tool: tool.tool, setup: tool.setup })
  }
  const chart = view?.template.output_views?.charts.find(item => item.id === content.props.chart_id)
  if (!chart) return { unavailable: content.props.chart_id }
  const { id, title, source, page, outputs, ...settings } = chart
  return selected(chart.id!, { title: title || id, source: source ?? { page, outputs }, settings })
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

export function configurationText(value: unknown): string {
  return typeof value === 'string' ? value : JSON.stringify(value, null, 2) ?? ''
}

export function isReference(block: Block) {
  return block.content.type === 'step-reference' || block.content.type === 'workflow-overview' ||
    block.content.type === 'tool-reference' || block.content.type === 'chart-reference'
}
