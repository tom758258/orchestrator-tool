import type { ToolInstance } from './toolSetup/types'
import type { BackgroundConfig, WorkflowStep } from './workflow'
import { chartPanelToSavedChart, type ChartPanel, type SavedOutputViews } from './chartPanels.ts'

export type WorkflowDraft = {
  name: string
  tool_instances: ToolInstance[]
  backgrounds?: BackgroundConfig[]
  workflow: {
    interaction: import("./workflow").InteractionSettings
    steps: WorkflowStep[]
  }
  output_views?: SavedOutputViews
}

export function workflowOnlyDraft(draft: WorkflowDraft): WorkflowDraft {
  const workflowOnly = { ...draft }
  delete workflowOnly.output_views
  return workflowOnly
}

export function templateDraftJson(draft: WorkflowDraft, panels: readonly ChartPanel[], includeCharts: boolean): string {
  if (includeCharts) {
    for (const [index, panel] of panels.entries()) {
      if (panel.source && !draft.backgrounds?.some(background => background.id === panel.source!.background_id)) {
        throw new Error(`Chart ${index + 1} references Background ${panel.source.background_id}, which is missing from the current Workflow. Remove the chart, select a valid source, or turn off Save charts with template.`)
      }
    }
  }
  return JSON.stringify(includeCharts
    ? { ...draft, output_views: { charts: panels.map(chartPanelToSavedChart) } }
    : workflowOnlyDraft(draft))
}

// Core omits empty backgrounds on serialization. Toggling the last
// Background off leaves [] in the editor, which means the same thing.
// Normalize only the comparison signature, never the JSON sent to Core.
export function comparableTemplateSignature(signature: string): string {
  if (!signature || signature === 'invalid') return signature
  const value = JSON.parse(signature) as WorkflowDraft
  if (!Array.isArray(value.backgrounds) || value.backgrounds.length) return signature
  delete value.backgrounds
  return JSON.stringify(value)
}
