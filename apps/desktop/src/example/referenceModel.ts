import { allWorkflowSteps, type WorkflowStep } from '../workflow.ts'
import type { WorkflowDraft } from '../templateDraft'
import type { Block, Identity, ReferenceView, Locate } from './model'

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
  const steps = new Map(kind === 'step' ? stepEntries(view.template.workflow.steps).map(item => [item.step.id, item] as const) : [])
  const tools = new Map(kind === 'tool' ? view.template.tool_instances.map(item => [item.id, item] as const) : [])
  return view.identities.filter(identity => identity.kind === kind && !!identity.target).map(identity => {
    const target = identity.target!
    const tool = tools.get(target)
    const step = steps.get(target)
    return { id: identity.id, label: tool?.display_name ? tool.display_name + ' (' + target + ')' : step ? step.position + ' · ' + target : target }
  })
}

export function isReference(block: Block) {
  return block.content.type === 'step-reference' || block.content.type === 'workflow-overview' ||
    block.content.type === 'tool-reference' || block.content.type === 'chart-reference'
}
