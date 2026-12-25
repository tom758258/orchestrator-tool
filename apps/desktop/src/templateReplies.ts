import { invoke } from '@tauri-apps/api/core'
import { savedChartsToPanels } from './chartPanels'
import type { WorkflowDraft } from './templateDraft'
import { allWorkflowSteps } from './workflow'

const record = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value)

// Validate the frontend envelope before using it. The existing Core
// validator remains authoritative for the complete Template wire contract.
export function parseTemplateReply(json: string): WorkflowDraft {
  const value = JSON.parse(json) as WorkflowDraft
  const interaction = value?.workflow?.interaction
  const buffer = interaction?.buffer
  if (!value || typeof value.name !== 'string' || !Array.isArray(value.tool_instances) ||
      !record(interaction) || typeof interaction.enabled !== 'boolean' ||
      !Number.isSafeInteger(interaction.max_active_command_status) ||
      !record(buffer) || typeof buffer.enabled !== 'boolean' ||
      !['fifo', 'ring'].includes(buffer.mode) || !['fail-run', 'continue'].includes(buffer.overflow_policy) ||
      !Array.isArray(value.workflow.steps) ||
      (value.backgrounds !== undefined && !Array.isArray(value.backgrounds)) ||
      (value.output_views !== undefined && !Array.isArray(value.output_views?.charts)) ||
      allWorkflowSteps(value.workflow.steps).some(step => !step || typeof step.id !== 'string' || typeof step.type !== 'string') ||
      value.tool_instances.some(instance => !instance || typeof instance.id !== 'string' || typeof instance.tool !== 'string' || !record(instance.setup)))
    throw Error('Invalid Template reply')
  if (value.output_views) savedChartsToPanels(value.output_views.charts)
  return value
}

// Core serialization may normalize defaults and reorder map keys. Compare
// decoded canonical values, not raw JSON text or a subset of fields.
export function equalTemplateReply(left: unknown, right: unknown): boolean {
  if (left === right) return true
  if (Array.isArray(left) && Array.isArray(right))
    return left.length === right.length && left.every((item, i) => equalTemplateReply(item, right[i]))
  if (!record(left) || !record(right)) return false
  const keys = Object.keys(left)
  return keys.length === Object.keys(right).length &&
    keys.every(key => Object.hasOwn(right, key) && equalTemplateReply(left[key], right[key]))
}

export async function canonicalTemplateReply(json: string): Promise<WorkflowDraft> {
  try { return parseTemplateReply(await invoke<string>('validate_workflow_draft', { templateJson: json })) }
  catch (problem) {
    if (record(problem) && typeof problem.message === 'string') throw Error(problem.message)
    throw problem
  }
}

export async function validatedTemplateCandidate(json: string): Promise<WorkflowDraft> {
  const value = parseTemplateReply(json)
  const verified = await canonicalTemplateReply(json)
  // Create and Load already return Core's canonical serialization. Refuse
  // a response that cannot round-trip through that same contract.
  if (!equalTemplateReply(value, verified)) throw Error('Invalid Template reply')
  return value
}

// Mirror only the two supported execution-file positions. Do not parse
// arbitrary strings as resource paths or duplicate Core's path ownership.
function serialFileArguments(draft: WorkflowDraft) {
  return allWorkflowSteps(draft.workflow.steps).flatMap(step => {
    if (step.type === 'tool-action' && step.action === 'send-file' &&
        draft.tool_instances.some(tool => tool.id === step.target && tool.tool === 'serial')) return [step.arguments]
    if (step.type === 'bg-interaction' && step.operation.kind === 'command' &&
        step.operation.command === 'serial-send-file') return [step.operation.arguments]
    return []
  })
}

export function hasSerialFiles(draft: WorkflowDraft | null) {
  return !!draft && serialFileArguments(draft).length > 0
}

// The native command returns a list even when there are no missing files.
// An invalid reply must not count as successful preflight.
export async function checkedSerialFileWarnings(draft: WorkflowDraft): Promise<string[]> {
  const warnings = await invoke<unknown>('check_serial_send_files', { templateJson: JSON.stringify(draft) })
  if (!Array.isArray(warnings) || Array.from(warnings).some(warning => typeof warning !== 'string'))
    throw Error('Invalid Serial Send File check reply')
  return warnings
}

export async function verifiedExportTemplate(path: string, submitted: string): Promise<WorkflowDraft> {
  const expected = await canonicalTemplateReply(submitted)
  const exported = parseTemplateReply(await invoke<string>('load_workflow_template', { path }))
  const candidate = structuredClone(exported)
  const oldFiles = serialFileArguments(expected)
  const newFiles = serialFileArguments(candidate)
  if (!oldFiles.length || oldFiles.length !== newFiles.length) throw Error('Invalid exported Template reply')
  for (let i = 0; i < oldFiles.length; i++) {
    if (typeof oldFiles[i].path !== 'string' || typeof newFiles[i].path !== 'string' ||
        !newFiles[i].path || oldFiles[i].path === newFiles[i].path) throw Error('Invalid exported Template resource path')
    newFiles[i].path = oldFiles[i].path
  }
  if (!equalTemplateReply(candidate, expected)) throw Error('Invalid exported Template reply')
  const warnings = await checkedSerialFileWarnings(exported)
  if (warnings.length) throw Error('Exported Template resources could not be confirmed')
  return exported
}
