import { useExamples } from './example/useExamples'
import type { Locate } from './example/model'
import { ChartDialogsContext } from './chartDialog'
import { uiMessage, useMessage } from './i18n/useMessage'
import { useI18n } from './i18n/I18nProvider'
import type { Translate } from './i18n/index.ts'
import StepPropertiesEditor from './StepPropertiesEditor'
import { STEP_CATEGORIES, STEP_CATEGORY_KEYS, getStepPresets, createPresetStep, nextStepId, stepLabel as getStepLabel, type StepPreset, type StepPresetOption } from './stepPresets'
import { useLivePreflight } from './useLivePreflight'
import { tcpEndpointParts, formatTcpEndpoint, formatLiveResourceConfirmation, type ResourceIdentity, type LiveResourceCandidate, type VisaBackend } from './resourceFormatting'
import { flushSync } from 'react-dom'
import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from 'react'
import { getVersion } from '@tauri-apps/api/app'
import { Channel, invoke } from '@tauri-apps/api/core'
import { emitTo } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { effectiveTheme, nextThemePreference, readThemePreference, writeThemePreference } from './theme'
import { confirm, open, save } from '@tauri-apps/plugin-dialog'
import SequenceEditor, { type SequenceEditorHandle, type StepDensity } from './SequenceEditor'
import { canPlaceControl, canPlaceSteps, canMoveSteps, copySteps, deleteSteps, isEditableTarget, moveSteps, pasteSteps, reconcileSelection, renameStepId, renameStepReferenceInInput, relocateSteps, replaceSiblings, selectAllSteps, selectStep, singleSelection, stepClipboardShortcut, stepContainer, explicitPasteContainer, type SequenceDropTarget } from './stepEditing'
import type { StepSelection } from './stepEditing'
import OutputCharts, { LiveMonitors } from './OutputCharts'
import Collapsible from './Collapsible'
import type { BackgroundChartSelections } from './BackgroundChartPanel'
import { EXECUTION_WINDOW_SIZE, MESSAGE_WINDOW_SIZE } from './executionWindow'
import VirtualizedOutputTable from './VirtualizedOutputTable'
import PageResultSummary from './PageResultSummary'
import { ensureChartIds, reconcileRunChartPanels, savedChartsToPanels, type ChartPanel } from './chartPanels'
import { parseChartThresholdPercent, pruneChartData, type ChartChangeSettings, type PageChartData } from './chartData'
import { claimRunGate, isCurrentRunGeneration, lastRunWorkspaceState, prepareLastRunReplacement, releaseRunGate } from './runLifecycle'
import FailureDetails from './FailureDetails'
import WorkflowRunSummary from './WorkflowRunSummary'
import { InteractionSettingsEditor, type InteractionCommandDrafts } from './InteractionEditor'
import { templateDraftJson, workflowOnlyDraft, type WorkflowDraft } from './templateDraft'
import { canonicalTemplateReply, equalTemplateReply, parseTemplateReply, validatedTemplateCandidate, checkedSerialFileWarnings } from './templateReplies'
import ToolSetupEditor from './ToolSetupEditor'
import { loadReadbackPeers, type LoadReadbackRevision, type LoadSettingOperation } from './electronicload'
import { type ErrorQueueResult, type ErrorQueueTool } from './ErrorQueueSetup'
import LiveDeviceSetup from './LiveDeviceSetup'
import PowersDeviceStatus, { type PowersClearResult, type PowersProtectionStatus, type PowersStatusState } from './PowersDeviceStatus'
import BackgroundOutput from './BackgroundOutput'
import type { ToolInstance } from './toolSetup/types'
import { toolTypeLabel } from './toolInstanceLabel'
import { protectionChannelNumbers } from './powersProtectionSetup'
import { DEFAULT_NUMERIC_DISPLAY_FORMAT } from './outputTime'
import type { NumericDisplayFormat } from './outputTime'
import type { InputValueWire } from './inputValue'
import { allWorkflowSteps, containerPath, mapWorkflowSteps, loopPath, outputPages, outputPageContext, outputDefinitions, occurrenceKey, visibleMessageWindow, MESSAGE_TARGETS } from './workflow'
import type { WorkflowStep, ToolActionStep, WorkflowRunEventDto, StepExecutionDto, RunMetadataDto, MessageTargetWire, MessageWindow, StepBranch } from './workflow'
import type { PowerSetpoint } from './powerSetpoint'
import { DEFAULT_EXECUTION_MODE, executionModeLabel, manualOperationRequiresSavedResource, workflowRunCommand } from './executionMode'
import type { ExecutionMode } from './executionMode'

type ToolStatus = {
  tool_id: string
  path: string | null
  source: string | null
  executable_status: string
  compatibility: string
  tool_version: string | null
  worker_schema_versions: number[]
  reason: string | null
}

type ActiveTab = 'tools' | 'setup' | 'workflow' | 'output'
type ValidationStatus = 'idle' | 'validating' | 'valid'
// The Core decides compatibility. This metadata is only used to present
// its first conflict in the current language.
type DraftValidationIssue = { step_id: string | null; message: string; wavegen_channel?: unknown }

function wavegenValidationMessage(issue: DraftValidationIssue, t: Translate): string {
  const detail = issue.wavegen_channel
  if (!detail || typeof detail !== 'object' || !('instance_id' in detail) || typeof detail.instance_id !== 'string'
      || !('model_name' in detail) || typeof detail.model_name !== 'string'
      || !('action' in detail) || typeof detail.action !== 'string'
      || !('field' in detail) || !('value' in detail)) return issue.message
  const requested = detail.field === 'source_channel' && detail.value === 2 ? t('wave.validationSyncSource')
    : detail.field === 'channel' && detail.value === 'all' ? t('wave.validationAll')
    : detail.field === 'channel' && detail.value === 2 ? 'CH2' : null
  if (!requested) return issue.message
  const location = issue.step_id
    ? t('wave.validationStep', { id: issue.step_id, action: t('steps.wavegen.' + detail.action) })
    : t('wave.outputSetup')
  return t('wave.validationConflict', { instance: detail.instance_id, model: detail.model_name, location, requested })
}

function hasWavegen(draft: WorkflowDraft): boolean {
  return draft.tool_instances.some(instance => instance.tool === 'wavegen')
}

type TemplateIoStatus = 'idle' | 'loading' | 'saving'
type RunStatus = 'idle' | 'running'
type WorkflowStopRequest = { generation: number; sent: boolean; error?: string }

function formatWorkerSchemas(versions: number[]): string {
  if (versions.length === 0) {
    return '—'
  }
  return versions.join(', ')
}

function formatMeasurement(output: unknown): string | null {
  if (!output || typeof output !== 'object' || Array.isArray(output)) {
    return null
  }

  const value = (output as Record<string, unknown>).value
  const unit = (output as Record<string, unknown>).unit
  if (typeof value !== 'number' || !Number.isFinite(value) || typeof unit !== 'string') {
    return null
  }

  return `${value} ${unit}`
}

type CsvStreamStatus = {
  path: string
  rows: number
  error: string | null
  finished: boolean
  workflow_succeeded: boolean
}
type DesktopRunEvent = WorkflowRunEventDto | { type: 'csv-stream'; status: CsvStreamStatus }
function backgroundCsvOptions(enabled: boolean, hasBackgrounds: boolean, folder: string | null, target: string, scopesFormat: string, serialFormat: string) {
  return enabled && hasBackgrounds ? { output_folder: folder ?? 'data', background_id: target === 'all' ? null : target, scopes_format: scopesFormat, serial_format: serialFormat } : null
}

function readLiveBindings() {
  return Promise.all([
    invoke<Record<string, string>>('get_live_resources'),
    invoke<Record<string, ResourceIdentity>>('get_live_resource_identities'),
    invoke<Record<string, VisaBackend>>('get_live_backends'),
  ])
}

type ExecutionRowsResponse = {
  run_id: number
  total_executions: number
  offset: number
  executions: StepExecutionDto[]
}
type MessageRowsResponse = {
  run_id: number
  target: MessageTargetWire
  revision: number
  total_messages: number
  offset: number
  messages: string[]
}

const EMPTY_MESSAGE_COUNTS: readonly MessageWindow[] = []

/**
 * Both run paths snapshot the Chart Sampling Options through this one rule, so
 * Simulation and Live cannot disagree about an invalid threshold. Called only when the
 * option is enabled; throws before a run starts if the threshold is unusable.
 */
function chartSamplingSnapshot(options: { enabled: boolean; threshold: string; showMarkers: boolean }): ChartChangeSettings {
  const thresholdPercent = parseChartThresholdPercent(options.threshold)
  if (Number.isNaN(thresholdPercent)) {
    throw new Error('Chart Sampling change threshold must be a finite number greater than zero.')
  }
  return { enabled: true, thresholdPercent, showMarkers: options.showMarkers }
}

function streamingOptions(enabled: boolean, outputFolder: string | null, page: string, allPages: boolean) {  if (!enabled) return null
  const timestamp = new Date(Date.now() + 8 * 60 * 60 * 1000).toISOString()
    .slice(0, 19).replace(/[T:]/g, '-')
  return { output_folder: outputFolder, timestamp, page, all_pages: allPages }
}

const STEP_DENSITY_STORAGE_KEY = 'orchestrator-tool.step-density'

function readStepDensity(): StepDensity {
  try {
    const stored = localStorage.getItem(STEP_DENSITY_STORAGE_KEY)
    return stored === 'compact' || stored === 'comfortable' ? stored : 'standard'
  } catch {
    return 'standard'
  }
}

function App() {
  const { locale, setLocale, t } = useI18n()
  useEffect(() => {
    // With WebView-native drag and drop enabled, reject unsupported drops
    // instead of letting a file or URL navigate away from the workflow.
    function preventUnsupportedDrop(event: DragEvent) {
      const target = event.target
      const textField = target instanceof HTMLTextAreaElement ||
        (target instanceof HTMLInputElement && ['text', 'search', 'url', 'tel', 'email', 'password'].includes(target.type))
      if (textField && !target.matches(':disabled') && !target.readOnly && !event.dataTransfer?.types.includes('Files')) return
      event.preventDefault()
      event.stopPropagation()
      if (event.dataTransfer) event.dataTransfer.dropEffect = 'none'
    }
    document.addEventListener('dragover', preventUnsupportedDrop, true)
    document.addEventListener('drop', preventUnsupportedDrop, true)
    return () => {
      document.removeEventListener('dragover', preventUnsupportedDrop, true)
      document.removeEventListener('drop', preventUnsupportedDrop, true)
    }
  }, [])
  const STEP_PRESETS = getStepPresets(t)

  const EXECUTABLE_LABELS: Record<string, string> = {
    'not-configured': t("app.notConfigured"),
    available: t("app.available"),
    missing: t("app.missing"),
    'not-file': t("app.notAFile"),
    error: t("app.error"),
  }

  const COMPATIBILITY_LABELS: Record<string, string> = {
    compatible: t("app.compatible"),
    incompatible: t("app.incompatible"),
    'not-probed': '—',
    error: t("app.error"),
  }

  const SOURCE_LABELS: Record<string, string> = {
    configured: t("app.configured"),
    'not-configured': t("app.notConfigured"),
  }

  function stepLabel(step: WorkflowStep, instances: ToolInstance[], translate: Translate = t): string {
    return getStepLabel(step, instances, translate)
  }

  const [backgroundCsvEnabled, setBackgroundCsvEnabled] = useState(false)
  const [backgroundCsvMode, setBackgroundCsvMode] = useState<'values-only' | 'values-quality'>('values-only')
  const [serialCsvMode, setSerialCsvMode] = useState<'hex' | 'text'>('hex')
  const [backgroundCsvTarget, setBackgroundCsvTarget] = useState('all')
  const [backgroundCsvFolder, setBackgroundCsvFolder] = useState<string | null>(null)
  const [backgroundCsvError, setBackgroundCsvError] = useState<string | null>(null)
  const [themePreference, setThemePreference] = useState(readThemePreference)
  const [stepDensity, setStepDensity] = useState<StepDensity>(readStepDensity)
  const [collapsedStepIds, setCollapsedStepIds] = useState<Set<string>>(() => new Set())
  const [collapsedBranches, setCollapsedBranches] = useState<Set<string>>(() => new Set())
  useEffect(() => {
    try {
      localStorage.setItem(STEP_DENSITY_STORAGE_KEY, stepDensity)
    } catch {
      // A disabled preference store must not prevent editing.
    }
  }, [stepDensity])
  const [applicationVersion, setApplicationVersion] = useState<string | null>(null)
  const [helpError, setHelpError] = useState<string | null>(null)
  async function handleOpenHelp() {
    setHelpError(null)
    try {
      await invoke('open_help', { locale, theme: themePreference })
    } catch (message) {
      setHelpError(String(message))
    }
  }

  useEffect(() => {
    void (async () => {
      try {
        const version = await getVersion()
        if (version.trim()) {
          setApplicationVersion(version)
        }
      } catch {
        // Tauri runtime is unavailable, such as browser-only Vite mode.
      }
    })()
  }, [])

  const themeLabel = (value: string) => t(`preferences.theme.${value}`)
  const nextThemeLabel = themeLabel(nextThemePreference(themePreference))

  useEffect(() => {
    writeThemePreference(themePreference)
    if ('__TAURI_INTERNALS__' in window) {
      for (const label of ['example-editor', 'example-viewer']) {
        void emitTo(label, 'example-theme', themePreference).catch((error) => console.warn('Could not sync Example appearance:', error))
      }
    }
    let media: MediaQueryList | undefined
    if (themePreference === 'system') {
      try {
        media = window.matchMedia('(prefers-color-scheme: dark)')
      } catch {
        // Use light when the system preference is unavailable.
      }
    }
    const updateTheme = () => {
      document.documentElement.dataset.theme = effectiveTheme(themePreference, media?.matches ?? false)
    }
    updateTheme()
    media?.addEventListener('change', updateTheme)
    void (async () => {
      try {
        await getCurrentWindow().setTheme(themePreference === 'system' ? null : themePreference)
      } catch (error) {
        console.warn('Could not sync native window theme:', error)
      }
    })()
    return () => media?.removeEventListener('change', updateTheme)
  }, [themePreference])

  const [selectedRunPage, setSelectedRunPage] = useState('Results')
  const [numericFormat, setNumericFormat] = useState<NumericDisplayFormat>(DEFAULT_NUMERIC_DISPLAY_FORMAT)
  const [streamPage, setStreamPage] = useState('Results')
  const [streamAllPages, setStreamAllPages] = useState(false)
  const [scopesOutputFolder, setScopesOutputFolder] = useState<string | null>(null)
  const [scopesOutputError, setScopesOutputError] = useMessage()
  const [streamOutputFolder, setStreamOutputFolder] = useState<string | null>(null)
  const [streamOutputFolderError, setStreamOutputFolderError] = useMessage()
  const [chartSaveCount, setChartSaveCount] = useState(0)
  const chartSaveCountRef = useRef(0)
  const chartSaving = chartSaveCount > 0
  const handleChartSavingChange = useCallback((saving: boolean) => {
    chartSaveCountRef.current += saving ? 1 : -1
    setChartSaveCount(chartSaveCountRef.current)
  }, [])
  const [chartDialogOwner, setChartDialogOwner] = useState<string | null>(null)
  const chartDialogRef = useRef<string | null>(null)
  const releaseChartDialog = useCallback((owner: string) => {
    if (chartDialogRef.current !== owner) return
    chartDialogRef.current = null
    setChartDialogOwner(null)
  }, [])
  const [choosingStreamOutputFolder, setChoosingStreamOutputFolder] = useState(false)
  const [exportAllPages, setExportAllPages] = useState(false)
  const [exportFormat, setExportFormat] = useState<'csv' | 'xlsx'>('xlsx')
  const [chartPanels, setChartPanels] = useState<ChartPanel[]>([])
  const [saveChartsWithTemplate, setSaveChartsWithTemplate] = useState(false)
  const [chartSamplingOptions, setChartSamplingOptions] = useState({ enabled: false, threshold: '5', showMarkers: false })
  const [chartFitData, setChartFitData] = useState(false)
  // Snapshots of Chart Options captured when the current run started.
  const [runChartSampling, setRunChartSampling] = useState<ChartChangeSettings | null>(null)
  const [runChartFitData, setRunChartFitData] = useState(false)
  const [expandedStepCategories, setExpandedStepCategories] = useState<Record<string, boolean>>(
    () => Object.fromEntries(STEP_CATEGORIES.map(({ category }) => [category, true])),
  )
  const [unavailableCategoriesExpanded, setUnavailableCategoriesExpanded] = useState(false)
  const [stepsExpanded, setStepsExpanded] = useState(true)
  const [selectedPaletteStep, setSelectedPaletteStep] = useState<StepPreset | null>(null)
  const sequenceEditorRef = useRef<SequenceEditorHandle>(null)
  const paletteDragRef = useRef<{
    preset: StepPreset; pointerId: number; handle: HTMLButtonElement;
    startX: number; startY: number; started: boolean
  } | null>(null)
  const suppressPaletteClickRef = useRef<StepPreset | null>(null)
  const [streamingExpanded, setStreamingExpanded] = useState(false)
  const [scopesOutputExpanded, setScopesOutputExpanded] = useState(false)
  const [chartOptionsExpanded, setChartOptionsExpanded] = useState(false)
  const [chartSamplingExpanded, setChartSamplingExpanded] = useState(true)
  const [chartYAxisExpanded, setChartYAxisExpanded] = useState(true)
  const [executionsExpanded, setExecutionsExpanded] = useState(true)
  const [messagesExpanded, setMessagesExpanded] = useState(true)
  const [messageTarget, setMessageTarget] = useState<MessageTargetWire>('message-1')
  const [activeTab, setActiveTab] = useState<ActiveTab>('tools')
  const [exampleLocation, setExampleLocation] = useState<(Locate & { sequence: number }) | null>(null)
  const exampleLocationSequence = useRef(0)
  const exampleLocationRef = useRef<(Locate & { sequence: number }) | null>(null)
  // Assigned after useExamples below; finishExampleLocation runs from
  // child effects once the located target has been scrolled into view.
  const collapseObscuredReader = useRef<((target: Locate) => void) | null>(null)
  const finishExampleLocation = useCallback((sequence: number) => {
    const location = exampleLocationRef.current
    if (location?.sequence === sequence) {
      exampleLocationRef.current = null
      collapseObscuredReader.current?.(location)
    }
    setExampleLocation(current => current?.sequence === sequence ? null : current)
  }, [])
  // Loading an Example must not mount capability probes, even if Setup
  // was open for the previous Template. Keep Setup mounted after first use.
  const [deferSetup, setDeferSetup] = useState(false)
  const [executionMode, setExecutionMode] = useState<ExecutionMode>(DEFAULT_EXECUTION_MODE)
  const [lastRunExecutionMode, setLastRunExecutionMode] = useState<ExecutionMode | null>(null)
  const [tools, setTools] = useState<ToolStatus[]>([])
  const [toolRefreshRevision, setToolRefreshRevision] = useState(0)
  const [loadExecutableUnconfirmed, setLoadExecutableUnconfirmed] = useState(true)
  const [expandedToolIds, setExpandedToolIds] = useState<string[]>([])
  const [templateUiGeneration, setTemplateUiGeneration] = useState(0)
  useEffect(() => {
    setExpandedToolIds(current => {
      const remaining = current.filter(id => tools.some(tool => tool.tool_id === id && tool.executable_status !== 'not-configured'))
      return remaining.length === current.length ? current : remaining
    })
  }, [tools])
  const configuredTools = tools.filter(tool => tool.executable_status !== 'not-configured')
  const configuredToolTypes = configuredTools.map(tool => tool.tool_id as ToolInstance['tool'])
  const unconfiguredTools = tools.filter(tool => tool.executable_status === 'not-configured')
  const [toolToAdd, setToolToAdd] = useState('')
  const selectedToolToAdd = unconfiguredTools.some(tool => tool.tool_id === toolToAdd)
    ? toolToAdd : unconfiguredTools[0]?.tool_id ?? ''
  const metersTool = tools.find(tool => tool.tool_id === 'meters')
  const metersExecutableKey = JSON.stringify([metersTool?.source ?? null, metersTool?.path ?? null, toolRefreshRevision])
  const powersTool = tools.find(status => status.tool_id === 'powers')
  const scopesTool = tools.find(tool => tool.tool_id === 'scopes')
  const scopesExecutableKey = JSON.stringify([scopesTool?.source ?? null, scopesTool?.path ?? null, toolRefreshRevision])
  const wavegenTool = tools.find(tool => tool.tool_id === 'wavegen')
  const wavegenExecutableKey = JSON.stringify([wavegenTool?.source, wavegenTool?.path, wavegenTool?.tool_version, toolRefreshRevision])
  const loadTool = tools.find(tool => tool.tool_id === 'electronicload')
  const loadExecutableKey = JSON.stringify([loadTool?.source, loadTool?.path, loadTool?.tool_version, toolRefreshRevision, loadExecutableUnconfirmed])
  const loadExecutableReady = !loadExecutableUnconfirmed && loadTool?.executable_status === 'available'
  const powersExecutableKey = JSON.stringify([powersTool?.source ?? null, powersTool?.path ?? null, toolRefreshRevision])
  const [resourceIdentities, setResourceIdentities] = useState<Record<string, ResourceIdentity | null>>({})
  const [resourceIdentityDrafts, setResourceIdentityDrafts] = useState<Record<string, ResourceIdentity | null>>({})
  const [resourceDrafts, setResourceDrafts] = useState<Record<string, string>>({})
  const [savedResources, setSavedResources] = useState<Record<string, string>>({})
  const [savedBackends, setSavedBackends] = useState<Record<string, VisaBackend>>({})
  const [backendDrafts, setBackendDrafts] = useState<Record<string, VisaBackend>>({})
  const discoveryRequests = useRef<Record<string, number>>({})
  const [powersStatuses, setPowersStatuses] = useState<Record<string, PowersStatusState>>({})
  const [loadReadbackRevisions, setLoadReadbackRevisions] = useState<Record<string, LoadReadbackRevision>>({})
  const invalidateLoadReadbacks = useCallback((ids: readonly string[], scope: keyof LoadReadbackRevision = 'all') => {
    if (!ids.length) return
    setLoadReadbackRevisions(current => {
      const next = { ...current }
      for (const id of new Set(ids)) {
        const previous = next[id] ?? { all: 0, protection: 0, queue: 0 }
        next[id] = { ...previous, [scope]: previous[scope] + 1 }
      }
      return next
    })
  }, [])
  const [powersOperationBusy, setPowersOperationBusy] = useState<string | null>(null)
  const [errorQueueBusy, setErrorQueueBusy] = useState(false)
  const errorQueueInFlight = useRef(false)
  const [loadedPowersCapabilityChannels, setPowersCapabilityChannels] = useState<{
    request: object; key: string; models: Record<string, { status: 'ready'; channels: number[]; command_support?: Record<string, { simulate: boolean }> } | { status: 'error' }>
  } | null>(null)
  const [discoveredResources, setDiscoveredResources] = useState<Record<string, LiveResourceCandidate[] | undefined>>({})
  const [discoveryErrors, setDiscoveryErrors] = useState<Record<string, string | {
    notice: 'load.discoveryIncomplete' | 'load.identificationFailed' | null; diagnostics: string
  } | null>>({})
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [toolConfigBusy, setToolConfigBusy] = useState<string | null>(null)
  const [toolConfigError, setToolConfigError] = useState<string | null>(null)
  const [workflowDraft, setWorkflowDraft] = useState<WorkflowDraft | null>(null)
  const currentSimulationTarget = useRef({ executionMode, instances: workflowDraft?.tool_instances })
  currentSimulationTarget.current = { executionMode, instances: workflowDraft?.tool_instances }

  const [interactionCommandDrafts, setInteractionCommandDrafts] = useState<Record<string, InteractionCommandDrafts>>({})
  useEffect(() => {
    const commandIds = new Set(allWorkflowSteps(workflowDraft?.workflow.steps ?? [])
      .filter(step => step.type === 'bg-interaction' && step.operation.kind === 'command').map(step => step.id))
    setInteractionCommandDrafts(current => {
      const remaining = Object.fromEntries(Object.entries(current).filter(([id]) => commandIds.has(id)))
      return Object.keys(remaining).length === Object.keys(current).length ? current : remaining
    })
  }, [workflowDraft?.workflow.steps])
  useEffect(() => {
    if (backgroundCsvTarget !== 'all' && !workflowDraft?.backgrounds?.some(background => background.id === backgroundCsvTarget)) {
      setBackgroundCsvTarget('all')
    }
  }, [workflowDraft?.backgrounds, backgroundCsvTarget])
  const scopesOutputLocked = !workflowDraft?.tool_instances.some(instance => instance.tool === 'scopes')
  const scopesOutputVisible = !scopesOutputLocked && scopesOutputExpanded
  const powersModels = executionMode === 'simulate'
    ? [...new Set((workflowDraft?.tool_instances ?? []).filter(i => i.tool === 'powers').map(i => i.simulation_model_id ?? null))].sort()
    : [...new Set((workflowDraft?.tool_instances ?? []).flatMap(instance => {
        const modelId = resourceIdentityDrafts[instance.id]?.model_id
        return instance.tool === 'powers' && modelId ? [modelId] : []
      }))].sort()
  const powersCapabilityKey = JSON.stringify([executionMode, powersExecutableKey, powersModels])
  const [draftLoading, setDraftLoading] = useState(true)
  // The initial blank request is only a fallback. A verified snapshot
  // may supply the real working Template before that request settles.
  const startupDraft = useRef<{ requested: boolean; outcome: 'pending' | 'created' | 'failed' | 'snapshot' }>({
    requested: false, outcome: 'pending',
  })
  const [draftCreationError, setDraftCreationError] = useState<string | null>(null)
  const [validationStatus, setValidationStatus] = useState<ValidationStatus>('idle')
  const [validationError, setValidationError] = useMessage()
  const [rawValidationIssue, setValidationIssue] = useState<DraftValidationIssue | null>(null)
  const validationIssue = useMemo(() => rawValidationIssue && {
    ...rawValidationIssue, message: wavegenValidationMessage(rawValidationIssue, t),
  }, [rawValidationIssue, t])
  const validationGenerationRef = useRef(0)
  const clearValidation = useCallback(() => {
    validationGenerationRef.current++
    setValidationIssue(null)
    setValidationError(null)
    setValidationStatus('idle')
  }, [])
  const validateTemplate = useCallback(async (templateJson: string, checkSimulation = false) => {
    const generation = ++validationGenerationRef.current
    setValidationStatus('validating')
    setValidationIssue(null)
    setValidationError(null)
    try {
      const canonical = await invoke<string>('validate_workflow_draft', { templateJson, ...(checkSimulation ? { checkSimulation: true } : {}) })
      if (generation === validationGenerationRef.current) setValidationStatus(validationStatus)
      return canonical
    } catch (error) {
      const issue = typeof error === 'object' && error !== null && 'message' in error && typeof error.message === 'string'
        ? { message: error.message, step_id: 'step_id' in error && typeof error.step_id === 'string' ? error.step_id : null, wavegen_channel: 'wavegen_channel' in error ? error.wavegen_channel : undefined }
        : { message: String(error), step_id: null }
      if (generation === validationGenerationRef.current) {
        setValidationIssue(issue)
        setValidationError(issue.message)
        setValidationStatus('idle')
      }
      throw issue.message
    }
  }, [validationStatus])
  const [stepSelection, setStepSelection] = useState<StepSelection>(() => singleSelection(null))
  const [editingStepId, setEditingStepId] = useState<string | null>(null)
  const [stepIdDraft, setStepIdDraft] = useState('')
  const [stepIdEditError, setStepIdEditError] = useState<string | null>(null)
  const selection = reconcileSelection(workflowDraft?.workflow.steps ?? [], stepSelection)
  const { active: selectedStepId, ids: selectedStepIds } = selection
  useEffect(() => {
    setEditingStepId(null)
    setStepIdEditError(null)
  }, [selectedStepId])
  const setSelectedStepId = useCallback((id: string | null) => setStepSelection(singleSelection(id)), [])
  const [preferredIfBranch, setPreferredIfBranch] = useState<{ id: string; branch: StepBranch }>({ id: '', branch: 'then' })

  const revealSequencePath = useCallback((steps: readonly WorkflowStep[], stepId: string,
    includeContainer = false, branch: StepBranch | null = null) => {
    const ancestors = containerPath(steps, stepId)
    const ids = [...ancestors.map(({ step }) => step.id), ...(includeContainer ? [stepId] : [])]
    const branches = ancestors.flatMap(({ step, branch }) => branch ? [`${step.id}:${branch}`] : [])
    if (includeContainer && branch) branches.push(`${stepId}:${branch}`)
    setCollapsedStepIds(current => {
      if (!ids.some(id => current.has(id))) return current
      const next = new Set(current)
      ids.forEach(id => next.delete(id))
      return next
    })
    setCollapsedBranches(current => {
      if (!branches.some(key => current.has(key))) return current
      const next = new Set(current)
      branches.forEach(key => next.delete(key))
      return next
    })
  }, [])

  const toggleSequenceContainer = useCallback((id: string) => {
    setCollapsedStepIds(current => {
      const next = new Set(current)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }, [])
  const toggleSequenceBranch = useCallback((id: string, branch: StepBranch) => {
    setCollapsedBranches(current => {
      const next = new Set(current)
      const key = `${id}:${branch}`
      if (next.has(key)) next.delete(key)
      else next.add(key)
      return next
    })
  }, [])
  const setAllSequenceExpanded = useCallback((expanded: boolean) => {
    const controls = allWorkflowSteps(workflowDraft?.workflow.steps ?? []).filter(
      step => step.type === 'if' || step.type === 'for' || step.type === 'while')
    setCollapsedStepIds(new Set(expanded ? [] : controls.map(step => step.id)))
    setCollapsedBranches(new Set(expanded ? [] : controls.flatMap(step => step.type === 'if'
      ? [`${step.id}:then`, `${step.id}:else`] : [])))
  }, [workflowDraft?.workflow.steps])

  useEffect(() => {
    const controls = allWorkflowSteps(workflowDraft?.workflow.steps ?? []).filter(
      step => step.type === 'if' || step.type === 'for' || step.type === 'while')
    const validIds = new Set(controls.map(step => step.id))
    const validBranches = new Set(controls.flatMap(step => step.type === 'if'
      ? [`${step.id}:then`, `${step.id}:else`] : []))
    setCollapsedStepIds(current => {
      const next = new Set([...current].filter(id => validIds.has(id)))
      return next.size === current.size ? current : next
    })
    setCollapsedBranches(current => {
      const next = new Set([...current].filter(key => validBranches.has(key)))
      return next.size === current.size ? current : next
    })
  }, [workflowDraft?.workflow.steps])

  useEffect(() => {
    if (validationIssue?.step_id && workflowDraft) {
      revealSequencePath(workflowDraft.workflow.steps, validationIssue.step_id)
    }
  }, [validationIssue, workflowDraft?.workflow.steps, revealSequencePath])
  const stepClipboardRef = useRef<WorkflowStep[]>([])
  const stepClipboardCutRef = useRef(false)
  const stepClipboardIdentityRef = useRef<{ session: number; identities: Map<string, string> } | null>(null)
  const pastedStepIdsRef = useRef(new Set<string>())
  const stepEditingBusyRef = useRef(false)
  const templateOperationBusyRef = useRef(false)
  useEffect(() => {
    setStepSelection(current => reconcileSelection(workflowDraft?.workflow.steps ?? [], current))
  }, [workflowDraft])
  const [templateIoStatus, setTemplateIoStatus] = useState<TemplateIoStatus>('idle')
  const [templateIoError, setTemplateIoError] = useState<string | null>(null)
  const [templateIoMessage, setTemplateIoMessage] = useMessage()
  const livePreflight = useLivePreflight(executionMode, workflowDraft, savedResources, resourceDrafts,
    resourceIdentities, resourceIdentityDrafts, powersExecutableKey, scopesExecutableKey,
    loading || draftLoading || templateIoStatus === 'loading' || toolConfigBusy !== null, savedBackends, backendDrafts)
  const runInFlightRef = useRef(false)
  const runGenerationRef = useRef(0)
  const [liveConfirmationPending, setLiveConfirmationPending] = useState(false)
  const [liveStartError, setLiveStartError] = useState<string | null>(null)
  const [runStatus, setRunStatus] = useState<RunStatus>('idle')
  const [runWorkflowSnapshot, setRunWorkflowSnapshot] = useState<WorkflowDraft | null>(null)
  const [workflowChangedSinceRun, setWorkflowChangedSinceRun] = useState(false)
  const [executionOffset, setExecutionOffset] = useState(0)
  const [runMetadata, setRunMetadata] = useState<RunMetadataDto | null>(null)
  const runIdRef = useRef<number | null>(null)
  const [executionPage, setExecutionPage] = useState<ExecutionRowsResponse | null>(null)
  const [executionRead, setExecutionRead] = useState<{ runId: number; offset: number; error?: string } | null>(null)
  const [executionRetry, setExecutionRetry] = useState(0)
  const [messageRead, setMessageRead] = useState<{ runId: number; target: string; error?: string } | null>(null)
  const [messageRetry, setMessageRetry] = useState(0)
  const [messagePage, setMessagePage] = useState<MessageRowsResponse | null>(null)
  const progressChannelRef = useRef<Channel<DesktopRunEvent> | null>(null)
  const [stopRequest, setStopRequest] = useState<{ loopId: string, error?: string } | null>(null)
  const [workflowStopRequest, setWorkflowStopRequest] = useState<WorkflowStopRequest | null>(null)
  const workflowStopRef = useRef<WorkflowStopRequest | null>(null)
  const resetWorkflowStop = useCallback(() => {
    workflowStopRef.current = null
    setWorkflowStopRequest(null)
  }, [])
  const sendWorkflowStop = useCallback(async () => {
    const request = workflowStopRef.current
    const runId = runIdRef.current
    if (!request || request.sent || request.error || runId === null || request.generation !== runGenerationRef.current) return
    request.sent = true
    try {
      const accepted = await invoke<boolean>('request_global_workflow_stop', { runId })
      if (!accepted) throw new Error('This workflow is no longer active.')
    } catch (message) {
      if (workflowStopRef.current !== request || request.generation !== runGenerationRef.current) return
      const failed = { ...request, error: String(message) }
      workflowStopRef.current = failed
      setWorkflowStopRequest(failed)
    }
  }, [])
  const workflowStopping = workflowStopRequest !== null && !workflowStopRequest.error
  const requestWorkflowStop = () => {
    if (runStatus !== 'running' || (workflowStopRef.current && !workflowStopRef.current.error)) return
    const request = { generation: runGenerationRef.current, sent: false }
    workflowStopRef.current = request
    setWorkflowStopRequest(request)
    void sendWorkflowStop()
  }
  const [runError, setRunError] = useState<string | null>(null)
  const [showLastRunError, setShowLastRunError] = useState(false)
  const clearRunFeedback = useCallback(() => {
    setRunError(null)
    setLiveStartError(null)
    setShowLastRunError(false)
  }, [])
  const [clearLastRunError, setClearLastRunError] = useMessage()
  const [streamCsv, setStreamCsv] = useState(false)
  const [csvStreamStatus, setCsvStreamStatus] = useState<CsvStreamStatus | null>(null)
  const [exporting, setExporting] = useState(false)
  const [exportError, setExportError] = useState<string | null>(null)
  const [exportMessage, setExportMessage] = useMessage()
  const selectedForInsertion = allWorkflowSteps(workflowDraft?.workflow.steps ?? []).find(step => step.id === selectedStepId)
  const deferPowers = deferSetup && !(selectedForInsertion?.type === 'tool-action' &&
    workflowDraft?.tool_instances.some(instance => instance.id === selectedForInsertion.target && instance.tool === 'powers'))
  const powersCapabilityRequest = useMemo(() => ({}), [powersCapabilityKey, deferPowers])
  const powersCapabilityChannels = loadedPowersCapabilityChannels?.request === powersCapabilityRequest ? loadedPowersCapabilityChannels : null
  useEffect(() => {
    if (deferPowers) return
    let cancelled = false
    void Promise.all(powersModels.map(async modelId => {
      const result = await invoke<{ channels: number[]; command_support?: Record<string, { simulate: boolean }> }>('get_powers_capabilities', { modelId, executionMode })
        .then(capabilities => ({ status: 'ready' as const, channels: capabilities.channels, command_support: capabilities.command_support }),
          () => ({ status: 'error' as const }))
      return [modelId ?? 'simulator', result] as const
    })).then(models => {
      if (!cancelled) setPowersCapabilityChannels({ request: powersCapabilityRequest, key: powersCapabilityKey, models: Object.fromEntries(models) })
    })
    return () => { cancelled = true }
  }, [executionMode, powersCapabilityKey, deferPowers, powersCapabilityRequest])
  const outputSteps = outputDefinitions(workflowDraft?.workflow.steps ?? [])
  const pages = outputPages(workflowDraft?.workflow.steps ?? [])
  const streamingPage = pages.some(page => page.name === streamPage) ? streamPage : pages[0]?.name ?? 'Results'
  const hasWorkflowOutputs = outputSteps.length > 0
  const runWorkflowSteps = runWorkflowSnapshot?.workflow.steps ?? []
  const runStepsById = useMemo(
    () => new Map(allWorkflowSteps(runWorkflowSnapshot?.workflow.steps ?? []).map(step => [step.id, step])),
    [runWorkflowSnapshot],
  )
  const { pages: runPages, page: runPage, outputs: runOutputs } = useMemo(() =>
    outputPageContext(runWorkflowSnapshot?.workflow.steps ?? [], selectedRunPage), [runWorkflowSnapshot, selectedRunPage])
  const hasRunOutputs = outputDefinitions(runWorkflowSteps).length > 0
  const runCompletedSuccessfully = runMetadata?.completed_successfully === true
  const partialRun = runMetadata !== null && runMetadata.status !== 'running' && (runMetadata.status === 'failed' || !runCompletedSuccessfully)
  const runExportable = runMetadata?.manual_exportable === true
  const runPageMetadata = runMetadata?.pages.find(page => page.name === runPage?.name)
  const hasExportableOutputRows = exportAllPages
    ? runMetadata?.pages.some(page => page.row_count > 0) ?? false
    : (runPageMetadata?.row_count ?? 0) > 0
  const latestExecution = runMetadata?.latest_execution
  const activeLoop = runStatus !== 'running' ? null : latestExecution?.for_iteration
    ? { kind: t("app.for"), id: latestExecution.for_iteration.for_step_id, index: latestExecution.for_iteration.iteration_index }
    : latestExecution?.while_iteration
      ? { kind: t("app.while"), id: latestExecution.while_iteration.while_step_id, index: latestExecution.while_iteration.iteration_index }
      : null
  const stopping = activeLoop !== null && stopRequest?.loopId === activeLoop.id && !stopRequest.error
  const runningText = workflowStopping ? t("app.stoppingWorkflowWaitingForTheCurrentOperationAndCleanup") : activeLoop
    ? t("app.loopRunning", { kind: activeLoop.kind, id: activeLoop.id, iteration: activeLoop.index + 1, status: stopping ? t("app.stopping") : t("app.running") })
    : t("app.running2")
  const activeAncestors = activeLoop ? loopPath(runWorkflowSteps, activeLoop.id) : []
  const requestStop = async (loopId = activeLoop?.id) => {
    if (!loopId || stopping) return
    const request = { loopId }
    setStopRequest(request)
    try {
      const accepted = await invoke<boolean>('request_workflow_stop', { loopStepId: request.loopId })
      if (!accepted) setStopRequest(current => current === request ? null : current)
    } catch (message) {
      setStopRequest(current => current === request ? { ...request, error: String(message) } : current)
    }
  }
  const stopControls = <>
    {runStatus === 'running' && <button className="action-button action-button-danger" type="button"
      disabled={workflowStopping} onClick={requestWorkflowStop}>
      {workflowStopping ? t("app.stoppingWorkflow") : t("app.stopWorkflow")}
    </button>}
    {activeLoop && <>
      {activeAncestors.map(loop => <button className="action-button action-button-danger" type="button" key={loop.id}
        disabled={workflowStopping || (stopRequest !== null && !stopRequest.error)} onClick={() => void requestStop(loop.id)}>{t("app.stop")}{loop.id}</button>)}
      <button className="action-button action-button-danger" type="button" onClick={() => void requestStop()} disabled={workflowStopping || (stopRequest !== null && !stopRequest.error)}>
        {stopping ? t("app.stopping") : t("app.stop")}
      </button>
    </>}
  </>
  const stopFeedback = <>
    {workflowStopRequest?.error && <p className="error" role="alert">{t("app.workflowStopRequestFailed")}{workflowStopRequest.error}</p>}
    {activeLoop && <p>{t("app.loopStopFinishesTheCurrentInnermostIterationThenStops")}</p>}
    {stopRequest?.error && <p className="error" role="alert">{t("app.stopRequestFailed")}{stopRequest.error}</p>}
  </>
  const displayedRun = runWorkflowSnapshot ? runMetadata : null
  const runWorkspace = lastRunWorkspaceState(!!runWorkflowSnapshot, runStatus === 'running', !!runMetadata)
  // Numeric arrays survive Page/Output tab switches, but never cross a run ID.
  const chartData = useMemo(() => new Map<string, PageChartData>(), [runMetadata?.run_id])
  const backgroundChartSelections = useMemo<BackgroundChartSelections>(() => new Map(), [runMetadata?.run_id])
  useEffect(() => {
    pruneChartData(chartData, chartPanels, activeTab === 'output' ? runPage?.name : undefined)
  }, [activeTab, chartData, chartPanels, runPage?.name])
  useEffect(() => {
    if (!displayedRun) { setExecutionPage(null); setExecutionRead(null); return }
    let cancelled = false
    const runId = displayedRun.run_id
    const offset = executionOffset
    setExecutionRead({ runId, offset })
    void invoke<ExecutionRowsResponse>('get_last_run_executions', {
      runId, offset, limit: EXECUTION_WINDOW_SIZE,
    }).then(response => {
      if (cancelled || runId !== runIdRef.current) return
      if (response.run_id !== runId || response.offset !== offset) {
        setExecutionRead({ runId, offset, error: t('app.resultReadMismatch') }); return
      }
      setExecutionPage(response)
      setExecutionRead(null)
    }).catch(error => {
      if (!cancelled && runId === runIdRef.current) setExecutionRead({ runId, offset, error: String(error) })
    })
    return () => { cancelled = true }
  }, [displayedRun?.run_id, displayedRun?.execution_revision, executionOffset, executionRetry])
  const visibleExecutionPage = executionPage?.run_id === displayedRun?.run_id ? executionPage : null
  const displayedOffset = visibleExecutionPage?.offset ?? 0
  const executionTotal = visibleExecutionPage?.total_executions ?? displayedRun?.execution_count ?? 0
  const executions = {
    items: visibleExecutionPage?.executions ?? [], offset: displayedOffset, total: executionTotal,
    start: !visibleExecutionPage?.executions.length ? 0 : displayedOffset + 1,
    end: Math.min(executionTotal, displayedOffset + (visibleExecutionPage?.executions.length ?? 0)),
    hasNewer: executionOffset > 0,
    hasOlder: executionOffset + EXECUTION_WINDOW_SIZE < (displayedRun?.execution_count ?? executionTotal),
  }
  const executionReadCurrent = executionRead?.runId === displayedRun?.run_id ? executionRead : null

  // Only the active Message tab is pulled, and only while the panel is expanded.
  // A window belonging to another run or tab is ignored rather than shown.
  const messageCounts = runMetadata?.messages ?? EMPTY_MESSAGE_COUNTS
  const messageWindow = visibleMessageWindow(
    messagePage === null ? null
      : { runId: messagePage.run_id, target: messagePage.target, messages: messagePage.messages },
    { runId: displayedRun?.run_id ?? null, target: messageTarget, counts: messageCounts })
  useEffect(() => {
    if (!displayedRun || !messagesExpanded) return
    let cancelled = false
    const runId = displayedRun.run_id
    const target = messageTarget
    setMessageRead({ runId, target })
    void invoke<MessageRowsResponse>('get_last_run_messages', {
      runId, target, offset: 0, limit: MESSAGE_WINDOW_SIZE,
    }).then(response => {
      if (cancelled || runId !== runIdRef.current) return
      if (response.run_id !== runId || response.target !== target || response.offset !== 0) {
        setMessageRead({ runId, target, error: t('app.resultReadMismatch') }); return
      }
      setMessagePage(response)
      setMessageRead(null)
    }).catch(error => {
      if (!cancelled && runId === runIdRef.current) setMessageRead({ runId, target, error: String(error) })
    })
    return () => { cancelled = true }
  }, [displayedRun?.run_id, messageWindow.revision, messageTarget, messagesExpanded, messageRetry])
  const currentMessageRead = messageRead?.runId === displayedRun?.run_id && messageRead?.target === messageTarget ? messageRead : null
  const messages = messageWindow
  const messagePageMatches = messagePage?.run_id === displayedRun?.run_id && messagePage?.target === messageTarget
  const messageVisibleTotal = messagesExpanded && messagePageMatches ? messagePage.total_messages : messages.total

  useEffect(() => {
    setExportError(null)
    setExportMessage(null)
  }, [workflowDraft, runMetadata, runStatus])

  const refresh = useCallback(async () => {
    setLoading(true)
    // A failed refresh must not leave old Electronic Load evidence usable.
    setLoadExecutableUnconfirmed(true)
    try {
      const statuses = await invoke<ToolStatus[]>('get_tool_status')
      setTools(statuses)
      setToolRefreshRevision(current => current + 1)
      const [resources, identities, backends] = await readLiveBindings()
      for (const id of Object.keys(discoveryRequests.current)) discoveryRequests.current[id]++
      setDiscoveredResources({})
      setDiscoveryErrors({})
      setSavedBackends(backends)
      setBackendDrafts(backends)
      setResourceDrafts(resources)
      setSavedResources(resources)
      setResourceIdentities(identities)
      setResourceIdentityDrafts(identities)
      setLoadExecutableUnconfirmed(false)
      setToolConfigError(null)
      setError(null)
    } catch (message) {
      setError(String(message))
    } finally {
      setLoading(false)
    }
  }, [])

  const clearRunWindows = useCallback(() => {
    setExecutionOffset(0)
    setExecutionPage(null)
    setMessagePage(null)
    setExecutionRead(null)
    setMessageRead(null)
  }, [])
  const installTemplate = useCallback((loadedDraft: WorkflowDraft, example = false) => {
    setExampleLocation(null)
    setDeferSetup(example)
    if (example) setActiveTab(tab => tab === 'setup' ? 'workflow' : tab)
    runGenerationRef.current += 1
    runIdRef.current = null
    setWorkflowDraft(workflowOnlyDraft(loadedDraft))
    setInteractionCommandDrafts({})
    setTemplateUiGeneration(current => current + 1)
    setUnavailableCategoriesExpanded(false)
    setExpandedToolIds([])
    setCollapsedStepIds(new Set())
    setCollapsedBranches(new Set())
    setSaveChartsWithTemplate(loadedDraft.output_views !== undefined)
    setExecutionMode(DEFAULT_EXECUTION_MODE)
    setPowersStatuses({})
    setSelectedStepId(null)
    setSelectedPaletteStep(null)
    clearValidation()
    if (!hasWavegen(loadedDraft)) setValidationStatus('valid')
    setRunMetadata(null)
    setLastRunExecutionMode(null)
    clearRunWindows()
    setRunWorkflowSnapshot(null)
    setChartPanels(loadedDraft.output_views ? savedChartsToPanels(loadedDraft.output_views.charts) : [])
    setWorkflowChangedSinceRun(false)
    setCsvStreamStatus(null)
    clearRunFeedback()
  }, [clearValidation, clearRunFeedback, clearRunWindows])

  function navigateExample(target: Locate): boolean {
    // Unlike a main-window button, a detached reader can send an event
    // through an open modal or file picker. Keep the existing operation alive.
    if (chartSaveCountRef.current > 0 || chartDialogRef.current !== null ||
        templateIoStatus !== 'idle' || draftLoading) return false
    if (!workflowDraft) return true
    if (target.kind === 'step') {
      if (!allWorkflowSteps(workflowDraft.workflow.steps).some(step => step.id === target.id)) return true
      setActiveTab('workflow')
      revealSequencePath(workflowDraft.workflow.steps, target.id)
      setSelectedStepId(target.id)
    } else if (target.kind === 'tool') {
      if (!workflowDraft.tool_instances.some(tool => tool.id === target.id)) return true
      setDeferSetup(false)
      setActiveTab('setup')
    } else {
      setActiveTab('output')
      if (!runWorkspace.visible || !runWorkflowSnapshot) {
        void getCurrentWindow().setFocus?.().catch(() => {})
        return true
      }
    }
    const location = { ...target, sequence: ++exampleLocationSequence.current }
    exampleLocationRef.current = location
    setExampleLocation(location)
    void getCurrentWindow().setFocus?.().catch(() => {})
    return true
  }
  const locatedExampleStep = useRef<number | undefined>(undefined)
  useEffect(() => {
    if (exampleLocation?.kind !== 'step' || activeTab !== 'workflow' || locatedExampleStep.current === exampleLocation.sequence) return
    const node = Array.from(document.querySelectorAll<HTMLElement>('[data-example-step]')).find(item => item.dataset.exampleStep === exampleLocation.id)
    if (node) {
      locatedExampleStep.current = exampleLocation.sequence
      node.scrollIntoView?.({ block: 'nearest' })
      finishExampleLocation(exampleLocation.sequence)
    }
  }, [exampleLocation, activeTab, collapsedStepIds, collapsedBranches, finishExampleLocation])
  // createDraft below needs examples.markTemplate, while closing an
  // Example by discarding its Workflow needs createDraft; the ref breaks
  // that cycle without a second reset implementation.
  const createDraftRef = useRef<
    (commitReplacement?: (runId: number | null) => Promise<void>) => Promise<boolean>
  >(async () => false)
  const saveTemplateRef = useRef<(path: string, assertCurrent: () => void) => Promise<boolean>>(async () => false)
  const examples = useExamples(workflowDraft, chartPanels, saveChartsWithTemplate, runStatus === 'running',
    () => templateOperationBusyRef.current || runInFlightRef.current || draftLoading || toolConfigBusy !== null ||
      chartDialogRef.current !== null || chartSaveCountRef.current > 0,
    () => startupDraft.current.outcome === 'failed',
    (draft, replace) => {
      if (replace) {
        startupDraft.current.outcome = 'snapshot'
        // A successful authoritative snapshot makes a still-pending
        // blank request (or its earlier failure) irrelevant.
        setDraftLoading(false)
        setDraftCreationError(null)
        installTemplate(draft, true)
        return
      }
      setWorkflowDraft(workflowOnlyDraft(draft))
      clearValidation()
    }, navigateExample, (commitReplacement) => createDraftRef.current(commitReplacement),
    (path, assertCurrent) => saveTemplateRef.current(path, assertCurrent),
    () => setTemplateIoMessage(uiMessage("app.templateSaved")))
  const exampleChartDraft = examples.active ? workflowDraft : null
  const chartDraft = examples.active || chartPanels.some(panel => panel.usesDraftPage) ? workflowDraft : null
  collapseObscuredReader.current = examples.collapseIfObscuring
  // A change in Example status does not reapply historical run metadata.
  const exampleIsActive = useEffectEvent(() => examples.active)
  useEffect(() => {
    if (!runWorkflowSnapshot || !displayedRun || saveChartsWithTemplate || exampleIsActive()) return
    setChartPanels(panels => reconcileRunChartPanels(
      panels, outputPages(runWorkflowSnapshot.workflow.steps), displayedRun.pages,
    ))
  }, [runWorkflowSnapshot, displayedRun, saveChartsWithTemplate])
  const chartDialogs = {
    owner: chartDialogOwner,
    claim: (owner: string) => {
      if (chartDialogRef.current !== null || examples.isBusy()) return false
      chartDialogRef.current = owner
      setChartDialogOwner(owner)
      return true
    },
    release: releaseChartDialog,
  }

  useEffect(() => {
    if (examples.active) setChartPanels(ensureChartIds)
  }, [examples.active, chartPanels])

  const createDraft = useCallback(async (commitReplacement?: (runId: number | null) => Promise<void>) => {
    const startup = commitReplacement === undefined
    if (startup) {
      if (startupDraft.current.requested) return true
      startupDraft.current.requested = true
    }
    const supersededStartup = () => startup && startupDraft.current.outcome === 'snapshot'
    if (!supersededStartup()) {
      validationGenerationRef.current++
      setDraftLoading(true)
    }
    try {
      const { draft, savedSignature } = await prepareLastRunReplacement(
        async () => {
          const reply = await invoke<string>('create_workflow_draft')
          // Startup has no prior Template/Last Run to destroy. A user
          // replacement additionally verifies the full canonical contract.
          const draft = commitReplacement ? await validatedTemplateCandidate(reply) : parseTemplateReply(reply)
          return { draft, savedSignature: templateDraftJson(draft, [], false) }
        },
        startup ? null : runIdRef.current,
        async runId => { await invoke('clear_last_run', { runId }) },
        commitReplacement,
      )
      // An Example/template reply can have arrived while the fallback
      // request was pending; never overwrite it or any subsequent edits.
      if (supersededStartup()) return true
      if (startup) startupDraft.current.outcome = 'created'
      runGenerationRef.current += 1
      runIdRef.current = null
      setExampleLocation(null)
      setWorkflowDraft(workflowOnlyDraft(draft))
      setDeferSetup(false)
      examples.markTemplate(savedSignature)
      setInteractionCommandDrafts({})
      setTemplateUiGeneration(current => current + 1)
      setUnavailableCategoriesExpanded(false)
      setExpandedToolIds([])
      setCollapsedStepIds(new Set())
      setCollapsedBranches(new Set())
      setSaveChartsWithTemplate(false)
      setExecutionMode(DEFAULT_EXECUTION_MODE)
      setPowersStatuses({})
      setSelectedStepId(null)
      setSelectedPaletteStep(null)
      setDraftCreationError(null)
      clearValidation()
      setRunMetadata(null)
      setLastRunExecutionMode(null)
      clearRunWindows()
      setRunWorkflowSnapshot(null)
      setChartPanels([])
      setExecutionOffset(0)
      setWorkflowChangedSinceRun(false)
      setCsvStreamStatus(null)
      clearRunFeedback()
    } catch (message) {
      if (supersededStartup()) return true
      if (startup) startupDraft.current.outcome = 'failed'
      setDraftCreationError(String(message))
      return false
    } finally {
      // Do not unlock an unrelated New operation started after the
      // authoritative Template was installed.
      if (!supersededStartup()) setDraftLoading(false)
    }
    return true
  }, [clearRunFeedback, clearValidation, clearRunWindows, examples.markTemplate])
  createDraftRef.current = createDraft

  useEffect(() => {
    let secondFrame: number | null = null
    const firstFrame = requestAnimationFrame(() => {
      secondFrame = requestAnimationFrame(() => {
        void refresh()
        void createDraft()
      })
    })
    return () => {
      cancelAnimationFrame(firstFrame)
      if (secondFrame !== null) cancelAnimationFrame(secondFrame)
    }
  }, [createDraft, refresh])

  const updateSteps = useCallback(
    (update: (steps: WorkflowStep[]) => WorkflowStep[]) => {
      setWorkflowDraft((current) => {
        if (!current) {
          return current
        }

        return {
          ...current,
          workflow: {
            ...current.workflow,
            steps: update(current.workflow.steps),
          },
        }
      })
      setWorkflowChangedSinceRun(true)
      clearRunFeedback()
      clearValidation()
      setTemplateIoMessage(null)
    },
    [clearValidation, clearRunFeedback],
  )

  const updateToolInstances = useCallback((tool_instances: ToolInstance[]) => {
    if (!workflowDraft) return
    const previous = workflowDraft.tool_instances
    const executionChanged = previous.length !== tool_instances.length || tool_instances.some((instance, index) => {
      const current = previous[index]
      return instance.id !== current.id || instance.tool !== current.tool
        || instance.simulation_model_id !== current.simulation_model_id
        || JSON.stringify(instance.setup) !== JSON.stringify(current.setup)
    })
    if (!executionChanged && tool_instances.every((instance, index) => instance.display_name === previous[index].display_name)) return
    examples.trackTools(tool_instances)
    setWorkflowDraft((current) => current ? { ...current, tool_instances } : current)
    if (!executionChanged) return
    setPowersStatuses(current => Object.fromEntries(
      Object.entries(current).filter(([id]) => tool_instances.some(instance => instance.id === id && instance.simulation_model_id === previous.find(old => old.id === id)?.simulation_model_id)),
    ))
    for (const instance of previous) {
      if (!tool_instances.some(next => next.id === instance.id)) {
        discoveryRequests.current[instance.id] = (discoveryRequests.current[instance.id] ?? 0) + 1
        setDiscoveredResources(current => ({ ...current, [instance.id]: undefined }))
        setDiscoveryErrors(current => ({ ...current, [instance.id]: null }))
      }
    }
    setWorkflowChangedSinceRun(true)
    clearRunFeedback()
    clearValidation()
    setTemplateIoMessage(null)
  }, [workflowDraft, examples.trackTools, clearValidation, clearRunFeedback])

  const insertStepAt = useCallback((preset: StepPresetOption, location: SequenceDropTarget) => {
    if (!workflowDraft || stepEditingBusyRef.current || runInFlightRef.current) return
    const steps = workflowDraft.workflow.steps
    const { parentId, branch, index } = location
    const parent = parentId === null ? null : allWorkflowSteps(steps).find(step => step.id === parentId)
    if ((parentId === null && branch !== null) ||
        (parentId !== null && (!parent || (parent.type === 'if'
          ? branch !== 'then' && branch !== 'else'
          : (parent.type !== 'for' && parent.type !== 'while') || branch !== null)))) return
    const siblings = parent?.type === 'if'
      ? branch === 'else' ? parent.else_steps : parent.then_steps
      : parent?.type === 'for' || parent?.type === 'while' ? parent.steps : steps
    if (!Number.isInteger(index) || index < 0 || index > siblings.length) return
    if (preset.value.startsWith('bg-') && !workflowDraft.workflow.interaction.enabled) {
      setValidationError(uiMessage("app.enableFGBGInteractionInWorkflowSettingsBeforeAdding")); return
    }
    if (preset.value.startsWith('bg-get-buffer-') && !workflowDraft.workflow.interaction.buffer.enabled) {
      setValidationError(uiMessage('interactionEditor.enableBufferFirst')); return
    }
    const target = (preset.value.startsWith('background-') || preset.value.startsWith('bg-')) ? workflowDraft.backgrounds?.[0]?.id
      : workflowDraft.tool_instances.find(instance => instance.tool === preset.tool &&
          !workflowDraft.backgrounds?.some(background => background.tool_instance_id === instance.id))?.id
    if ((preset.value.startsWith('background-') || preset.value.startsWith('bg-')) && !target) {
      setValidationError(uiMessage("app.configureABackgroundInToolSetupBeforeAddingThis"))
      return
    }
    if (preset.tool && !target) {
      setValidationError(uiMessage("app.requireToolInstance", { value1: preset.tool }))
      return
    }
    const id = nextStepId(preset.prefix, steps)
    const newStep = createPresetStep(preset.value, id, target ?? '')
    if (!canPlaceSteps(steps, [newStep], parentId)) return
    if (newStep.type === 'bg-interaction' && newStep.operation.kind === 'command' &&
      workflowDraft.tool_instances.find(instance => instance.id === workflowDraft.backgrounds?.find(b => b.id === target)?.tool_instance_id)?.tool === 'serial') {
      newStep.operation = { kind: 'command', command: 'serial-send', wait_for_completion: false,
        arguments: { tx_format: 'text', tx_value: '' } }
    }
    updateSteps(current => {
      const currentParent = parentId === null ? null : allWorkflowSteps(current).find(step => step.id === parentId)
      const currentSiblings = currentParent?.type === 'if'
        ? branch === 'else' ? currentParent.else_steps : currentParent.then_steps
        : currentParent?.type === 'for' || currentParent?.type === 'while' ? currentParent.steps : current
      if (index > currentSiblings.length) return current
      return replaceSiblings(current, parentId,
        [...currentSiblings.slice(0, index), newStep, ...currentSiblings.slice(index)], branch)
    })
    setSelectedStepId(id)
    setSelectedPaletteStep(null)
    if (parentId) revealSequencePath(steps, parentId, true, branch)
  }, [workflowDraft, updateSteps, setSelectedStepId, revealSequencePath])

  const addStep = useCallback((preset: StepPresetOption) => {
    if (!workflowDraft) return
    const steps = workflowDraft.workflow.steps
    const selected = allWorkflowSteps(steps).find(step => step.id === selectedStepId)
    const container = selected?.type === 'if'
      ? { parentId: selected.id, branch: preferredIfBranch.id === selected.id ? preferredIfBranch.branch : 'then' as StepBranch }
      : selected?.type === 'for' || selected?.type === 'while'
        ? { parentId: selected.id, branch: null }
        : selectedStepId
          ? (stepContainer(steps, selectedStepId) ?? { parentId: null, branch: null })
          : { parentId: null, branch: null }
    const parent = container.parentId === null ? null : allWorkflowSteps(steps).find(step => step.id === container.parentId)
    const siblings = parent?.type === 'if'
      ? container.branch === 'else' ? parent.else_steps : parent.then_steps
      : parent?.type === 'for' || parent?.type === 'while' ? parent.steps : steps
    const selectedIndex = siblings.findIndex(step => step.id === selectedStepId)
    insertStepAt(preset, { ...container, index: selectedIndex < 0 ? siblings.length : selectedIndex + 1 })
  }, [workflowDraft, selectedStepId, preferredIfBranch, insertStepAt])

  const finishPaletteDrag = useCallback(() => {
    const drag = paletteDragRef.current
    paletteDragRef.current = null
    sequenceEditorRef.current?.clearPaletteDrop()
    if (drag?.handle.hasPointerCapture(drag.pointerId)) drag.handle.releasePointerCapture(drag.pointerId)
  }, [])

  const deleteStep = useCallback(
    (stepId: string) => {
      if (stepEditingBusyRef.current || runInFlightRef.current || !workflowDraft) return
      const ids = selection.ids.includes(stepId) ? selection.ids : [stepId]
      examples.trackSteps(deleteSteps(workflowDraft.workflow.steps, ids))
      updateSteps(steps => deleteSteps(steps, ids))
      setStepSelection(current => reconcileSelection(deleteSteps(workflowDraft.workflow.steps, ids), current))
    },
    [updateSteps, workflowDraft, selection, examples.trackSteps],
  )

  const clearWorkflow = useCallback(async () => {
    if (!workflowDraft || workflowDraft.workflow.steps.length === 0 || stepEditingBusyRef.current || runInFlightRef.current) {
      return
    }

    const approved = await confirm(
      t("app.clearWorkflowConfirm"),
      { title: t("app.clearWorkflow"), kind: 'warning', okLabel: t("app.clear"), cancelLabel: t("app.cancel") },
    )
    if (!approved) {
      return
    }

    if (stepEditingBusyRef.current || runInFlightRef.current) return
    examples.trackSteps([])
    updateSteps(() => [])
    setSelectedStepId(null)
  }, [updateSteps, workflowDraft, t, examples.trackSteps])

  const updateStep = useCallback(
    (stepId: string, update: (step: WorkflowStep) => WorkflowStep) => {
      updateSteps(steps => mapWorkflowSteps(steps, step => step.id === stepId ? update(step) : step))
    },
    [updateSteps],
  )

  const saveEditedStepId = useCallback((oldId: string) => {
    if (!workflowDraft || stepEditingBusyRef.current || runInFlightRef.current) return
    const result = renameStepId(workflowDraft.workflow.steps, oldId, stepIdDraft)
    if (result.error) {
      setStepIdEditError(result.error === 'duplicate' ? t("app.duplicateStepID")
        : result.error === 'invalid' ? t("app.invalidStepID") : t("app.missingStepID"))
      return
    }
    if (result.steps !== workflowDraft.workflow.steps) {
      const identity = examples.identityForStep(oldId)
      examples.trackSteps(result.steps, identity ? new Map([[identity, stepIdDraft]]) : undefined)
      updateSteps(() => result.steps)
      const mapped = (id: string | null) => id === oldId ? stepIdDraft : id
      setStepSelection(current => ({
        ids: current.ids.map(id => mapped(id)!),
        active: mapped(current.active),
        anchor: mapped(current.anchor),
      }))
      setCollapsedStepIds(current => new Set([...current].map(id => mapped(id)!)))
      setCollapsedBranches(current => new Set([...current].map(key => key.startsWith(`${oldId}:`)
        ? `${stepIdDraft}${key.slice(oldId.length)}` : key)))
      setPreferredIfBranch(current => current.id === oldId ? { ...current, id: stepIdDraft } : current)
      setInteractionCommandDrafts(current => {
        const renamed: Record<string, InteractionCommandDrafts> = {}
        for (const [id, commands] of Object.entries(current)) {
          renamed[id === oldId ? stepIdDraft : id] = Object.fromEntries(Object.entries(commands).map(([kind, operation]) => [
            kind,
            operation.command === 'software-trigger' || !operation.bindings ? operation : {
              ...operation,
              bindings: Object.fromEntries(Object.entries(operation.bindings).map(([key, value]) =>
                [key, renameStepReferenceInInput(value, oldId, stepIdDraft)])),
            },
          ]))
        }
        return renamed
      })
      if (pastedStepIdsRef.current.delete(oldId)) pastedStepIdsRef.current.add(stepIdDraft)
    }
    setEditingStepId(null)
    setStepIdEditError(null)
  }, [workflowDraft, stepIdDraft, updateSteps, examples.identityForStep, examples.trackSteps, t])

  const updateToolArgument = useCallback(
    (stepId: string, name: string, value: number | 'all') => {
      updateStep(stepId, (step) => {
        if (step.type !== 'tool-action') {
          return step
        }

        const bindings = { ...step.bindings }
        delete bindings[name]
        const updated: ToolActionStep = {
          ...step,
          arguments: {
            ...step.arguments,
            [name]: value,
          },
          bindings,
        }
        if (Object.keys(bindings).length === 0) delete updated.bindings
        return updated
      })
    },
    [updateStep],
  )

  const updateSetpointValue = useCallback(
    (stepId: string, name: PowerSetpoint, value: InputValueWire) => {
      updateStep(stepId, (step) => {
        if (step.type !== 'tool-action') {
          return step
        }
        const bindings = { ...step.bindings }
        const arguments_ = { ...step.arguments }
        if (value.source === 'literal' && typeof value.value === 'number') {
          arguments_[name] = value.value
          delete bindings[name]
        } else {
          bindings[name] = value
        }
        const updated: ToolActionStep = { ...step, arguments: arguments_, bindings }
        if (Object.keys(bindings).length === 0) {
          delete updated.bindings
        }
        return updated
      })
    },
    [updateStep],
  )

  const moveStep = useCallback(
    (stepId: string, offset: -1 | 1) => {
      if (stepEditingBusyRef.current || runInFlightRef.current || !workflowDraft) return
      const ids = selection.ids.includes(stepId) ? selection.ids : [stepId]
      if (!canMoveSteps(workflowDraft.workflow.steps, ids, offset)) return
      updateSteps(steps => moveSteps(steps, ids, offset))
    },
    [updateSteps, selection, workflowDraft],
  )

  const reorderStep = useCallback((ids: string[], parentId: string | null, index: number, branch: StepBranch | null = null) => {
    if (stepEditingBusyRef.current || runInFlightRef.current || !workflowDraft) return
    if (relocateSteps(workflowDraft.workflow.steps, ids, parentId, index, branch) === workflowDraft.workflow.steps) return
    updateSteps(steps => relocateSteps(steps, ids, parentId, index, branch))
  }, [updateSteps, workflowDraft])

  function handleStepClipboard(event: React.KeyboardEvent<HTMLElement>) {
    const shortcut = stepClipboardShortcut(event, activeTab === 'workflow', isEditableTarget(event.target))
    if (!shortcut || event.defaultPrevented || !workflowDraft) return
    if (shortcut === 'select-all') {
      sequenceEditorRef.current?.clearPasteLocation()
      event.preventDefault()
      setStepSelection(selectAllSteps(workflowDraft.workflow.steps, selection))
      return
    }
    if (shortcut === 'copy' || shortcut === 'cut') {
      if (!selection.ids.length || (shortcut === 'cut' && (stepEditingBusyRef.current || runInFlightRef.current))) return
      event.preventDefault()
      sequenceEditorRef.current?.clearPasteLocation()
      stepClipboardRef.current = copySteps(workflowDraft.workflow.steps, selection)
      stepClipboardCutRef.current = shortcut === 'cut'
      stepClipboardIdentityRef.current = null
      if (shortcut === 'cut') {
        if (examples.runVersion) {
          const identities = new Map<string, string>()
          for (const step of allWorkflowSteps(stepClipboardRef.current)) {
            const identity = examples.identityForStep(step.id)
            if (identity) identities.set(step.id, identity)
          }
          stepClipboardIdentityRef.current = { session: examples.runVersion.session, identities }
        }
        deleteStep(selection.active!)
      }
    } else if (shortcut === 'delete') {
      if (!selection.active || stepEditingBusyRef.current || runInFlightRef.current) return
      event.preventDefault()
      deleteStep(selection.active)
    } else {
      if (stepEditingBusyRef.current || runInFlightRef.current || !stepClipboardRef.current.length) return
      event.preventDefault()
      const location = sequenceEditorRef.current?.getPasteLocation()
      if (location && !explicitPasteContainer(workflowDraft.workflow.steps, location)) {
        sequenceEditorRef.current?.clearPasteLocation()
        return
      }
      const pasted = pasteSteps(workflowDraft.workflow.steps, stepClipboardRef.current, selection,
        pastedStepIdsRef.current, stepClipboardCutRef.current,
        preferredIfBranch.id === selection.active ? preferredIfBranch.branch : 'then', location ?? undefined)
      if (pasted.steps === workflowDraft.workflow.steps) return
      const cut = stepClipboardIdentityRef.current
      const continuity = new Map<string, string>()
      if (stepClipboardCutRef.current && cut && cut.session === examples.runVersion?.session) {
        for (const [oldId, newId] of pasted.idMap ?? []) {
          const identity = cut.identities.get(oldId)
          if (identity) continuity.set(identity, newId)
        }
      }
      sequenceEditorRef.current?.clearPasteLocation()
      stepClipboardCutRef.current = false
      stepClipboardIdentityRef.current = null
      for (const step of allWorkflowSteps(pasted.steps)) pastedStepIdsRef.current.add(step.id)
      examples.trackSteps(pasted.steps, continuity)
      updateSteps(() => pasted.steps)
      setStepSelection(pasted.selection)
      if (pasted.selection.active) revealSequencePath(pasted.steps, pasted.selection.active)
    }
  }

  const validateDraft = useCallback(async () => {
    if (!workflowDraft) {
      return
    }

    clearRunFeedback()
    let templateJson: string
    try {
      templateJson = templateDraftJson(workflowDraft, chartPanels, saveChartsWithTemplate)
    } catch (error) {
      clearValidation()
      const message = error instanceof Error ? error.message : String(error)
      setValidationIssue({ step_id: null, message })
      setValidationError(message)
      return
    }
    const generation = validationGenerationRef.current + 1
    try {
      const canonicalJson = await validateTemplate(templateJson, executionMode === 'simulate' && hasWavegen(workflowDraft))
      if (generation !== validationGenerationRef.current) return
      const canonicalDraft = workflowOnlyDraft(JSON.parse(canonicalJson) as WorkflowDraft)
      setWorkflowDraft(canonicalDraft)
      setStepSelection(current => reconcileSelection(canonicalDraft.workflow.steps, current))
      setValidationStatus('valid')
    } catch {
      // validateTemplate presents the authoritative Core error.
    }
  }, [workflowDraft, chartPanels, saveChartsWithTemplate, validateTemplate, clearValidation, clearRunFeedback, executionMode])

  const handleLoadTemplate = useCallback(async (commitReplacement?: (runId: number | null) => Promise<void>) => {
    validationGenerationRef.current++
    setTemplateIoStatus('loading')
    setDraftCreationError(null)
    setTemplateIoError(null)
    setTemplateIoMessage(null)
    try {
      const path = await open({
        multiple: false,
        directory: false,
        filters: [{ name: t('app.jsonTemplate'), extensions: ['json'] }],
      })
      if (!path || Array.isArray(path)) {
        setTemplateIoStatus('idle')
        return false
      }
      // Finish fallible checks before replacing the Workflow or clearing its Run.
      // A missing-file list is still a successful load with a warning.
      const { loadedDraft, warning, savedSignature } = await prepareLastRunReplacement(
        async () => {
          const loadedDraft = await validatedTemplateCandidate(await invoke<string>('load_workflow_template', { path }))
          const fileErrors = allWorkflowSteps(loadedDraft.workflow.steps).some(step =>
            (step.type === 'tool-action' && step.action === 'send-file' &&
              loadedDraft.tool_instances.some(instance => instance.id === step.target && instance.tool === 'serial')) ||
            (step.type === 'bg-interaction' && step.operation.kind === 'command' && step.operation.command === 'serial-send-file'))
            ? await checkedSerialFileWarnings(loadedDraft)
            : []
          const savedSignature = templateDraftJson(workflowOnlyDraft(loadedDraft), savedChartsToPanels(loadedDraft.output_views?.charts ?? []), !!loadedDraft.output_views)
          const warning = fileErrors.length > 0
            ? uiMessage("app.templateFileWarning", { value1: fileErrors.join('\n') })
            : uiMessage("app.templateLoaded")
          return { loadedDraft, warning, savedSignature }
        },
        runIdRef.current,
        async runId => { await invoke('clear_last_run', { runId }) },
        commitReplacement,
      )
      installTemplate(loadedDraft)
      examples.markTemplate(savedSignature)
      setTemplateIoMessage(warning)
      setTemplateIoStatus('idle')
    } catch (message) {
      setTemplateIoError(String(message))
      setTemplateIoStatus('idle')
      return false
    }
    return true
  }, [installTemplate, examples.markTemplate, t])

  // The caller already owns the Template/Example transaction, including
  // the path picker and any overwrite confirmation provided by it.
  saveTemplateRef.current = async (path, assertCurrent) => {
    if (!workflowDraft) return false
    setTemplateIoStatus('saving')
    setTemplateIoError(null)
    setTemplateIoMessage(null)
    try {
      const submitted = templateDraftJson(workflowDraft, chartPanels, saveChartsWithTemplate)
      const expected = await canonicalTemplateReply(submitted)
      assertCurrent()
      // Save the captured original submission, not the validation response.
      // A valid but stale normalization must never become the disk payload.
      const canonicalJson = await invoke<string>('save_workflow_template', { path, templateJson: submitted })
      if (typeof canonicalJson !== 'string' || !canonicalJson.trim())
        throw Error(t('app.templateSaveUnconfirmed'))
      const value = parseTemplateReply(canonicalJson)
      if (!equalTemplateReply(expected, value)) throw Error(t('app.templateSaveUnconfirmed'))
      const canonicalDraft = workflowOnlyDraft(value)
      const savedSignature = templateDraftJson(canonicalDraft, chartPanels, saveChartsWithTemplate)
      assertCurrent()
      flushSync(() => {
        setWorkflowDraft(canonicalDraft)
        setStepSelection(current => reconcileSelection(canonicalDraft.workflow.steps, current))
        clearValidation()
        if (!hasWavegen(canonicalDraft)) setValidationStatus('valid')
        examples.markTemplate(savedSignature)
        setTemplateIoMessage(uiMessage("app.templateSaved"))
      })
      return true
    } catch (problem) {
      setTemplateIoError(t('app.templateSaveUnconfirmed') + ' ' + String(problem))
      return false
    } finally {
      setTemplateIoStatus('idle')
    }
  }
  const handleSaveTemplate = () => {
    setTemplateIoError(null)
    setTemplateIoMessage(null)
    return examples.saveTemplate()
  }

  const handleBrowseToolExecutable = useCallback(
    async (toolId: string) => {
      if (toolConfigBusy !== null) {
        return
      }

      setToolConfigBusy(toolId)
      setToolConfigError(null)
      try {
        const selected = await open({
          multiple: false,
          directory: false,
          filters: [{ name: t('app.executables'), extensions: ['exe'] }],
        })
        if (!selected || Array.isArray(selected)) {
          return
        }
        // Invalidate at dispatch, even if the write or subsequent refresh loses its reply.
        if (toolId === 'electronicload') setLoadExecutableUnconfirmed(true)
        await invoke('set_tool_executable', { toolId, path: selected })
        await refresh()
      } catch (message) {
        setToolConfigError(String(message))
      } finally {
        setToolConfigBusy(null)
      }
    },
    [refresh, toolConfigBusy, t],
  )

  const handleResetToolExecutable = useCallback(
    async (toolId: string) => {
      if (toolConfigBusy !== null) {
        return
      }

      setToolConfigBusy(toolId)
      setToolConfigError(null)
      try {
        // Invalidate at dispatch, even if the write or subsequent refresh loses its reply.
        if (toolId === 'electronicload') setLoadExecutableUnconfirmed(true)
        await invoke('reset_tool_executable', { toolId })
        await refresh()
      } catch (message) {
        setToolConfigError(String(message))
      } finally {
        setToolConfigBusy(null)
      }
    },
    [refresh, toolConfigBusy],
  )

  const handleResource = useCallback(async (toolId: string, clear: boolean, identifyLoad = false, identifyWavegen = false) => {
    if (toolConfigBusy !== null || (identifyLoad && !clear && !loadExecutableReady)) {
      return
    }
    setToolConfigBusy(toolId)
    setToolConfigError(null)
    setPowersStatuses(current => {
      const next = { ...current }
      delete next[toolId]
      return next
    })
    try {
      if (identifyLoad) {
        // Clear invalidates this binding; Identify can affect every card observing
        // the addressed device, even if the operation fails.
        const peers = !clear && executionMode === 'live'
          ? loadReadbackPeers(savedResources, [resourceDrafts[toolId]]) : []
        invalidateLoadReadbacks([toolId, ...peers])
      }
      if (identifyWavegen && !clear) {
        await invoke('identify_and_save_wavegen_resource', {
          instanceId: toolId, resource: resourceDrafts[toolId] ?? '', backend: backendDrafts[toolId] ?? 'system',
          expectedModelId: resourceIdentityDrafts[toolId]?.model_id ?? null,
        })
      } else if (identifyLoad && !clear) {
        await invoke('identify_and_save_electronicload_resource', {
          instanceId: toolId, resource: resourceDrafts[toolId] ?? '',
          expectedModelId: resourceIdentityDrafts[toolId]?.model_id ?? null,
        })
      } else {
        await invoke(clear ? 'remove_live_resource' : 'set_live_resource', {
          instanceId: toolId, ...(clear ? {} : { resource: resourceDrafts[toolId] ?? '', identity: resourceIdentityDrafts[toolId] ?? null, backend: backendDrafts[toolId] ?? 'system' }),
        })
      }
      const [resources, identities, backends] = await readLiveBindings()
      setSavedResources(resources)
      setResourceIdentities(identities)
      setSavedBackends(backends)
      setResourceDrafts(current => ({ ...current, [toolId]: resources[toolId] ?? '' }))
      setResourceIdentityDrafts(current => ({ ...current, [toolId]: identities[toolId] ?? null }))
      setBackendDrafts(current => ({ ...current, [toolId]: backends[toolId] ?? 'system' }))
    } catch (message) {
      if (identifyLoad || identifyWavegen) {
        if (identifyWavegen) setResourceIdentityDrafts(current => ({ ...current, [toolId]: null }))
        // The write may have succeeded even when its reply or configuration
        // readback failed. Keep the editable draft, not a confirmed binding.
        setSavedResources(current => {
          const next = { ...current }; delete next[toolId]; return next
        })
        setResourceIdentities(current => ({ ...current, [toolId]: null }))
      }
      setToolConfigError(String(message))
    } finally {
      setToolConfigBusy(null)
    }
  }, [resourceDrafts, resourceIdentityDrafts, backendDrafts, toolConfigBusy, invalidateLoadReadbacks, savedResources, executionMode, loadExecutableReady])
  const handleBackendChange = useCallback((instanceId: string, backend: VisaBackend) => {
    if (backend === (backendDrafts[instanceId] ?? 'system')) return
    discoveryRequests.current[instanceId] = (discoveryRequests.current[instanceId] ?? 0) + 1
    setBackendDrafts(current => ({ ...current, [instanceId]: backend }))
    setResourceDrafts(current => ({ ...current, [instanceId]: '' }))
    setResourceIdentityDrafts(current => ({ ...current, [instanceId]: null }))
    setDiscoveredResources(current => ({ ...current, [instanceId]: undefined }))
    setDiscoveryErrors(current => ({ ...current, [instanceId]: null }))
    setPowersStatuses(current => {
      const next = { ...current }; delete next[instanceId]; return next
    })
  }, [backendDrafts])

  const handleResourceDraftChange = useCallback((instanceId: string, resource: string) => {
    setResourceDrafts(current => ({ ...current, [instanceId]: resource }))
    setPowersStatuses(current => {
      const next = { ...current }
      delete next[instanceId]
      return next
    })
    setResourceIdentityDrafts(current => ({ ...current, [instanceId]: null }))
  }, [])

  const handleTcpHostChange = useCallback((instanceId: string, host: string) => {
    setResourceDrafts(current => ({
      ...current, [instanceId]: formatTcpEndpoint(
        host, tcpEndpointParts(current[instanceId] ?? '').port),
    }))
    setResourceIdentityDrafts(current => ({ ...current, [instanceId]: null }))
  }, [])

  const handleTcpPortChange = useCallback((instanceId: string, port: string) => {
    setResourceDrafts(current => ({
      ...current, [instanceId]: formatTcpEndpoint(
        tcpEndpointParts(current[instanceId] ?? '').host, port),
    }))
    setResourceIdentityDrafts(current => ({ ...current, [instanceId]: null }))
  }, [])

  const handleResourceCandidateSelect = useCallback((instanceId: string, resource: string) => {
    if (!resource) return
    const candidate = discoveredResources[instanceId]?.find(item => item.resource === resource)
    setResourceDrafts(current => ({ ...current, [instanceId]: resource }))
    setPowersStatuses(current => {
      const next = { ...current }
      delete next[instanceId]
      return next
    })
    setResourceIdentityDrafts(current => ({ ...current, [instanceId]: candidate ? {
      manufacturer: candidate.manufacturer, model: candidate.model,
      model_id: candidate.model_id,
      serial: candidate.serial, identity: candidate.identity,
    } : null }))
  }, [discoveredResources])

  const refreshPowersStatus = useCallback(async (instanceId: string) => {
    if (powersOperationBusy !== null) return
    const target = workflowDraft?.tool_instances.find(instance => instance.id === instanceId)
    const stillCurrent = () => executionMode !== 'simulate' ||
      (currentSimulationTarget.current.executionMode === executionMode &&
        currentSimulationTarget.current.instances?.find(instance => instance.id === instanceId) === target)
    setPowersOperationBusy(instanceId)
    setPowersStatuses(current => ({
      ...current,
      [instanceId]: { status: null, error: null, operation: 'refresh', clearCompleted: false },
    }))
    try {
      const simulationModelId = executionMode === 'simulate' ? workflowDraft?.tool_instances.find(i => i.id === instanceId)?.simulation_model_id : undefined
      const status = await invoke<PowersProtectionStatus>('refresh_powers_status', { instanceId, executionMode, ...(simulationModelId ? { simulationModelId } : {}) })
      if (!stillCurrent()) return
      setPowersStatuses(current => ({
        ...current,
        [instanceId]: { status, error: null, operation: null, clearCompleted: false },
      }))
    } catch (message) {
      if (!stillCurrent()) return
      setPowersStatuses(current => ({
        ...current,
        [instanceId]: { status: null, error: String(message), operation: null, clearCompleted: false },
      }))
    } finally {
      setPowersOperationBusy(null)
    }
  }, [executionMode, powersOperationBusy, workflowDraft?.tool_instances])

  const clearPowersProtection = useCallback(async (
    instanceId: string,
    channel: PowersProtectionStatus['channels'][number],
  ) => {
    if (powersOperationBusy !== null) return
    const target = workflowDraft?.tool_instances.find(instance => instance.id === instanceId)
    const stillCurrent = () => executionMode !== 'simulate' ||
      (currentSimulationTarget.current.executionMode === executionMode &&
        currentSimulationTarget.current.instances?.find(instance => instance.id === instanceId) === target)
    const approved = executionMode === 'simulate'
      ? await confirm(
          t("app.simulationClearConfirmation", { value1: instanceId, value2: channel.channel }),
          { title: t("app.clearProtection2"), kind: 'info', okLabel: t("app.clearProtection2"), cancelLabel: t("app.cancel") },
        )
      : await confirm(
          t("app.liveClearConfirmation", { value1: instanceId, value2: channel.channel, value3: channel.over_voltage_tripped ? t("app.tripped") : t("app.oK"), value4: channel.over_current_tripped ? t("app.tripped") : t("app.oK") }),
          { title: t("app.clearProtection2"), kind: 'warning', okLabel: t("app.clearProtection2"), cancelLabel: t("app.cancel") },
        )
    if (!approved || !stillCurrent()) return
    setPowersOperationBusy(instanceId)
    setPowersStatuses(current => ({
      ...current,
      [instanceId]: { status: current[instanceId]?.status ?? null, error: null, operation: 'clear', clearCompleted: false },
    }))
    try {
      const result = await invoke<PowersClearResult>('clear_powers_protection', {
        instanceId, channel: channel.channel, executionMode,
        ...(executionMode === 'simulate' && workflowDraft?.tool_instances.find(i => i.id === instanceId)?.simulation_model_id
          ? { simulationModelId: workflowDraft.tool_instances.find(i => i.id === instanceId)?.simulation_model_id } : {}),
      })
      if (!stillCurrent()) return
      setPowersStatuses(current => ({
        ...current,
        [instanceId]: { status: result.status, error: null, operation: null, clearCompleted: true },
      }))
    } catch (message) {
      if (!stillCurrent()) return
      setPowersStatuses(current => ({
        ...current,
        [instanceId]: { status: current[instanceId]?.status ?? null, error: String(message), operation: null, clearCompleted: false },
      }))
    } finally {
      setPowersOperationBusy(null)
    }
  }, [executionMode, powersOperationBusy, t, workflowDraft?.tool_instances])

  const loadResourceReady = useCallback((instanceId: string) => {
    if (!loadExecutableReady) return false
    if (executionMode === 'simulate') return true
    const resource = savedResources[instanceId]
    const model = resourceIdentities[instanceId]?.model_id
    return Boolean(resource?.trim() && model?.trim()) &&
      resourceDrafts[instanceId] === resource && resourceIdentityDrafts[instanceId]?.model_id === model &&
      (savedBackends[instanceId] ?? 'system') === 'system' && (backendDrafts[instanceId] ?? 'system') === 'system'
  }, [executionMode, savedResources, resourceDrafts, resourceIdentities, resourceIdentityDrafts, savedBackends, backendDrafts, loadExecutableReady])

  const handleErrorQueue = useCallback(async (toolId: ErrorQueueTool, instanceId: string, savedResource: string | undefined, savedModelId: string | null, onDispatched: () => void) => {
    if (errorQueueInFlight.current || runInFlightRef.current || stepEditingBusyRef.current || toolConfigBusy !== null ||
      (toolId === 'electronicload' && !loadResourceReady(instanceId))) return null
    errorQueueInFlight.current = true
    setErrorQueueBusy(true)
    try {
      if (executionMode === 'live') {
        if (!savedResource?.trim()) return null
        const approved = await confirm(t('app.errorQueueLiveConfirm', { instance: instanceId, resource: savedResource }), {
          title: t('app.readAndDrainErrors'), kind: 'warning', okLabel: t('app.readAndDrainErrors'), cancelLabel: t('app.cancel'),
        })
        if (!approved || runInFlightRef.current) return null
      }
      if ((toolId === 'electronicload' || toolId === 'wavegen') && executionMode === 'live') {
        // Draining consumes a shared device queue, even if the reply is lost.
        // Invalidate peers separately; the requester keeps its component to receive the reply.
        invalidateLoadReadbacks(loadReadbackPeers(savedResources, [savedResource])
          .filter(id => id !== instanceId), 'queue')
      }
      if (toolId === 'electronicload' || toolId === 'wavegen') onDispatched()
      return await invoke<ErrorQueueResult>('read_and_drain_errors', {
        toolId, instanceId, executionMode,
        ...(executionMode === 'simulate' && workflowDraft?.tool_instances.find(i => i.id === instanceId)?.simulation_model_id
          ? { simulationModelId: workflowDraft.tool_instances.find(i => i.id === instanceId)?.simulation_model_id } : {}),
        ...(toolId === 'wavegen' && executionMode === 'live' ? { confirmedBackend: savedBackends[instanceId] ?? 'system', confirmedSerial: resourceIdentities[instanceId]?.serial ?? null } : {}),
        ...((toolId === 'electronicload' || toolId === 'wavegen') && executionMode === 'live'
          ? { confirmedResource: savedResource, confirmedModelId: savedModelId } : {}),
      })
    } finally {
      errorQueueInFlight.current = false
      setErrorQueueBusy(false)
    }
  }, [executionMode, toolConfigBusy, t, loadResourceReady, savedResources, resourceIdentities, savedBackends, invalidateLoadReadbacks, workflowDraft?.tool_instances])

  const handleLoadSettingOperation = useCallback(async (instanceId: string, command: LoadSettingOperation, onDispatched: () => void) => {
    if (errorQueueInFlight.current || runInFlightRef.current || stepEditingBusyRef.current || toolConfigBusy !== null) return
    if (!loadExecutableReady) throw new Error(t('load.executableNotReady'))
    if (!loadResourceReady(instanceId)) throw new Error(t('load.identifyFirst'))
    const confirmedResource = executionMode === 'live' ? savedResources[instanceId] : null
    const confirmedModelId = executionMode === 'live' ? resourceIdentities[instanceId]?.model_id ?? null : null
    setToolConfigBusy(instanceId)
    try {
      const destructive = command === 'protection-clear'
      const message = executionMode === 'live'
        ? t('load.clearLiveConfirm', { instance: instanceId, resource: confirmedResource ?? '' })
        : t('load.clearConfirm')
      if (destructive && !await confirm(message, {
        title: t('load.protection-clear'), kind: 'warning', okLabel: t('load.protection-clear'), cancelLabel: t('app.cancel'),
      })) return
      if (runInFlightRef.current) return
      if (destructive && confirmedResource) {
        // Keep this card mounted to receive its result; only peer protection
        // evidence is superseded, not their Average/VON readings.
        invalidateLoadReadbacks(loadReadbackPeers(savedResources, [confirmedResource])
          .filter(id => id !== instanceId), 'protection')
      }
      if (destructive) onDispatched()
      return await invoke('electronicload_settings_operation', {
        instanceId, executionMode, command, confirm: destructive, confirmedResource, confirmedModelId,
      })
    } finally {
      setToolConfigBusy(null)
    }
  }, [executionMode, t, toolConfigBusy, loadExecutableReady, loadResourceReady, savedResources, resourceIdentities, invalidateLoadReadbacks])

  const handleListResources = useCallback(async (instance: ToolInstance) => {
    if (toolConfigBusy !== null || (instance.tool === 'electronicload' && !loadExecutableReady)) return
    const id = instance.id
    const backend = backendDrafts[id] ?? 'system'
    const request = (discoveryRequests.current[id] ?? 0) + 1
    discoveryRequests.current[id] = request
    setToolConfigBusy(id)
    setDiscoveryErrors(current => ({ ...current, [id]: null }))
    setDiscoveredResources(current => ({ ...current, [id]: undefined }))
    try {
      let resources: LiveResourceCandidate[]
      if (instance.tool === 'electronicload') {
        const reply = await invoke<{ resources: LiveResourceCandidate[]; probe_errors: { resource: string; code: string }[] }>(
          'discover_electronicload_resources',
        )
        resources = reply.resources
        if (reply.probe_errors.length && discoveryRequests.current[id] === request) {
          const incomplete = reply.probe_errors.some(error => error.code === 'discovery_budget_exhausted')
          const diagnostics = reply.probe_errors.map(error => `${error.resource} (${error.code})`).join(' · ')
          const notice = incomplete ? 'load.discoveryIncomplete'
            : resources.length === 0 ? 'load.identificationFailed' : null
          setDiscoveryErrors(current => ({ ...current, [id]: { notice, diagnostics } }))
        }
      } else {
        resources = await invoke<LiveResourceCandidate[]>('list_live_resources', { toolId: instance.tool, backend })
      }
      if (discoveryRequests.current[id] === request) setDiscoveredResources(current => ({ ...current, [id]: resources }))
    } catch (message) {
      if (discoveryRequests.current[id] === request) setDiscoveryErrors(current => ({ ...current, [id]: String(message) }))
    } finally {
      setToolConfigBusy(null)
    }
  }, [toolConfigBusy, backendDrafts, loadExecutableReady])

  useEffect(() => {
    for (const id of Object.keys(discoveryRequests.current)) discoveryRequests.current[id]++
    setDiscoveredResources({})
    setDiscoveryErrors({})
  }, [templateUiGeneration])

  useEffect(() => {
    if (loadExecutableReady) return
    // Discovery results belong to the confirmed executable. Discard only
    // Electronic Load evidence and invalidate any outstanding requests.
    const ids = workflowDraft?.tool_instances.filter(instance => instance.tool === 'electronicload').map(instance => instance.id) ?? []
    if (!ids.length) return
    for (const id of ids) discoveryRequests.current[id] = (discoveryRequests.current[id] ?? 0) + 1
    setDiscoveredResources(current => {
      const next = { ...current }
      for (const id of ids) delete next[id]
      return next
    })
    setDiscoveryErrors(current => {
      const next = { ...current }
      for (const id of ids) delete next[id]
      return next
    })
  }, [loadExecutableReady, workflowDraft?.tool_instances])

  useEffect(() => () => {
    if (progressChannelRef.current) progressChannelRef.current.onmessage = () => {}
  }, [])

  const receiveRunProgress = useCallback((event: DesktopRunEvent, generation = runGenerationRef.current) => {
    if (!isCurrentRunGeneration(generation, runGenerationRef.current)) return
    if (event.type === 'csv-stream') {
      setCsvStreamStatus(event.status)
      return
    }
    if (runIdRef.current !== null && event.run.run_id !== runIdRef.current) return
    runIdRef.current = event.run.run_id
    if (event.run.status === 'running') void sendWorkflowStop()
    setRunMetadata(event.run)
    setStopRequest(current => current && event.completed_step_ids.includes(current.loopId) ? null : current)
  }, [sendWorkflowStop])

  const runLive = useCallback(async () => {
    if (!workflowDraft || examples.isBusy() || !claimRunGate(runInFlightRef)) {
      return
    }
    setLiveConfirmationPending(true)
    clearRunFeedback()
    const validationGeneration = validationGenerationRef.current + 1
    let started = false
    let generation: number | null = null
    let onProgress: Channel<DesktopRunEvent> | undefined
    try {
      if (livePreflight.blocked) return
      try {
        await validateTemplate(JSON.stringify(workflowDraft))
        if (validationGeneration !== validationGenerationRef.current) return
      } catch {
        // validateTemplate presents this error; finally still releases the run gate.
        return
      }
      // Validate before any Last Run state is replaced, so an invalid threshold cannot
      // discard the previous run.
      const chartSampling = chartSamplingOptions.enabled
        ? chartSamplingSnapshot(chartSamplingOptions) : null
      const fitData = chartFitData
      const statuses = await invoke<ToolStatus[]>('get_tool_status')
      setTools(statuses)
      const [bindings, persistedIdentities, persistedBackends] = await readLiveBindings()
      const referenced = workflowDraft.tool_instances.filter(instance =>
        workflowDraft.backgrounds?.some(background => background.tool_instance_id === instance.id) ||
        allWorkflowSteps(workflowDraft.workflow.steps).some(step => step.type === 'tool-action' && step.target === instance.id))
      const confirmedResources: Record<string, string> = {}
      const confirmedBackends: Record<string, VisaBackend> = {}
      const resources = referenced.map(instance => {
        const draftResource = resourceDrafts[instance.id]
        const persistedResource = bindings[instance.id]
        if ((draftResource ?? '') !== (persistedResource ?? '') ||
          (backendDrafts[instance.id] ?? 'system') !== (persistedBackends[instance.id] ?? 'system')) {
          throw new Error(`${instance.id} has unsaved Live Resource or backend changes. Save Resource before running Live.`)
        }
        const resource = bindings[instance.id]
        if (!resource?.trim()) throw new Error(`${instance.id} (${instance.tool}) live resource is not configured.`)
        confirmedResources[instance.id] = resource
        const backend = persistedBackends[instance.id] ?? 'system'
        confirmedBackends[instance.id] = backend
        return formatLiveResourceConfirmation(instance, resource, backend, persistedIdentities[instance.id], t)
      })
      const confirmation = [...resources, t("app.thisWorkflowWillRunExternalToolsInLiveMode")]
      if (allWorkflowSteps(workflowDraft.workflow.steps).some(step => step.type === 'tool-action'
        && ['output-on', 'sync-on'].includes(step.action)
        && referenced.some(instance => instance.id === step.target && instance.tool === 'wavegen'))) {
        confirmation.push(t('wave.liveOnConfirm'))
      }
      if (allWorkflowSteps(workflowDraft.workflow.steps).some(step => step.type === 'tool-action' && step.action === 'input-on'
        && referenced.some(instance => instance.id === step.target && instance.tool === 'electronicload'))) {
        confirmation.push(t('load.liveOnConfirm'))
      }
      for (const instance of referenced) {
        if (instance.tool === 'meters' && instance.setup.measurement === 'current-dc' && instance.setup.current_terminal === 10) {
          confirmation.push(t("app.currentTerminalWarning", { value1: instance.id }))
        }
      }
      const approved = await confirm(
        confirmation.join('\n\n'),
        { title: t("app.liveExecution"), kind: 'warning', okLabel: t("app.runLive"), cancelLabel: t("app.cancel") },
      )
      if (!approved || validationGeneration !== validationGenerationRef.current) {
        return
      }
      const streamOptions = streamingOptions(
        streamCsv && hasWorkflowOutputs, streamOutputFolder, streamingPage, streamAllPages,
      )
      generation = ++runGenerationRef.current
      const acceptRun = () => {
        if (started) return
        runIdRef.current = null
        const snapshotPages = outputPages(workflowDraft.workflow.steps)
        setRunWorkflowSnapshot(workflowDraft)
        setLastRunExecutionMode('live')
        setRunChartSampling(chartSampling)
        setRunChartFitData(fitData)
        setWorkflowChangedSinceRun(false)
        setSelectedRunPage(snapshotPages[0]?.name ?? 'Results')
        started = true
        setLiveConfirmationPending(false)
        setStopRequest(null)
        resetWorkflowStop()
        setCsvStreamStatus(null)
        setExecutionOffset(0)
        setRunStatus('running')
        setRunMetadata(null)
        clearRunWindows()
        setRunError(null)
        setShowLastRunError(true)
        setClearLastRunError(null)
      }
      onProgress = new Channel<DesktopRunEvent>(event => {
        if (!isCurrentRunGeneration(generation, runGenerationRef.current)) return
        acceptRun()
        receiveRunProgress(event, generation!)
      })
      progressChannelRef.current = onProgress
      // After approval, Run setup/actions may change the device even when IPC or Run fails.
      // Include other cards observing the same device, even if they were not
      // referenced by this Workflow. Use the confirmed addresses for dispatch.
      const loadIds = referenced.filter(instance => instance.tool === 'electronicload').map(instance => instance.id)
      invalidateLoadReadbacks([...loadIds, ...loadReadbackPeers(savedResources, loadIds.map(id => confirmedResources[id]))])
      const results = await invoke<RunMetadataDto>('run_workflow_live', {
        templateJson: JSON.stringify(workflowDraft),
        ...(examples.runVersion ? { exampleVersion: examples.runVersion } : {}),
        onProgress,
        streamCsv: streamOptions,
        scopesOutputFolder,
        backgroundCsv: backgroundCsvOptions(backgroundCsvEnabled, Boolean(workflowDraft.backgrounds?.length), backgroundCsvFolder, backgroundCsvTarget, backgroundCsvMode, serialCsvMode),
        confirmedResources,
        confirmedBackends,
      })
      if (isCurrentRunGeneration(generation, runGenerationRef.current)) {
        acceptRun()
        runIdRef.current = results.run_id
        setRunMetadata(results)
      }
    } catch (message) {
      if (generation === null ? validationGeneration === validationGenerationRef.current : isCurrentRunGeneration(generation, runGenerationRef.current)) {
        if (started) setRunError(String(message))
        else if (String(message).startsWith('Live Preflight failed:')) livePreflight.reject(String(message))
        else setLiveStartError(String(message))
      }
    } finally {
      if (onProgress) {
        onProgress.onmessage = () => {}
        if (progressChannelRef.current === onProgress) progressChannelRef.current = null
      }
      if (started && isCurrentRunGeneration(generation, runGenerationRef.current)) {
        setStopRequest(null)
        resetWorkflowStop()
        setRunStatus('idle')
      }
      releaseRunGate(runInFlightRef)
      setLiveConfirmationPending(false)
    }
  }, [examples.runVersion, examples.isBusy, resetWorkflowStop, validateTemplate, clearRunFeedback, livePreflight, scopesOutputFolder, resourceDrafts, backendDrafts, workflowDraft, chartSamplingOptions, chartFitData, receiveRunProgress, streamCsv, hasWorkflowOutputs, streamOutputFolder, streamingPage, streamAllPages, backgroundCsvEnabled, backgroundCsvTarget, backgroundCsvFolder, backgroundCsvMode, serialCsvMode, t, invalidateLoadReadbacks, savedResources])

  const runSimulation = useCallback(async () => {
    if (!workflowDraft || examples.isBusy() || !claimRunGate(runInFlightRef)) {
      return
    }

    clearRunFeedback()
    const validationGeneration = validationGenerationRef.current + 1
    let started = false
    let generation: number | null = null
    let onProgress: Channel<DesktopRunEvent> | undefined
    try {
      try {
        await validateTemplate(JSON.stringify(workflowDraft), hasWavegen(workflowDraft))
        if (validationGeneration !== validationGenerationRef.current) return
      } catch {
        // validateTemplate presents this error; finally still releases the run gate.
        return
      }
      // Validate before any Last Run state is replaced, matching the Live path.
      const chartSampling = chartSamplingOptions.enabled
        ? chartSamplingSnapshot(chartSamplingOptions) : null
      const fitData = chartFitData
      const streamOptions = streamingOptions(
        streamCsv && hasWorkflowOutputs, streamOutputFolder, streamingPage, streamAllPages,
      )
      runIdRef.current = null
      generation = ++runGenerationRef.current
      onProgress = new Channel<DesktopRunEvent>(event => receiveRunProgress(event, generation!))
      progressChannelRef.current = onProgress
      const snapshotPages = outputPages(workflowDraft.workflow.steps)
      setRunWorkflowSnapshot(workflowDraft)
      setLastRunExecutionMode('simulate')
      setRunChartSampling(chartSampling)
      setRunChartFitData(fitData)
      setWorkflowChangedSinceRun(false)
      setSelectedRunPage(snapshotPages[0]?.name ?? 'Results')
      started = true
      setStopRequest(null)
      resetWorkflowStop()
      setCsvStreamStatus(null)
      setExecutionOffset(0)
      setRunStatus('running')
      setRunMetadata(null)
      clearRunWindows()
      setRunError(null)
      setShowLastRunError(true)
      setClearLastRunError(null)
      const results = await invoke<RunMetadataDto>('run_workflow_simulation', {
        templateJson: JSON.stringify(workflowDraft),
        ...(examples.runVersion ? { exampleVersion: examples.runVersion } : {}),
        onProgress,
        streamCsv: streamOptions,
        scopesOutputFolder,
        backgroundCsv: backgroundCsvOptions(backgroundCsvEnabled, Boolean(workflowDraft.backgrounds?.length), backgroundCsvFolder, backgroundCsvTarget, backgroundCsvMode, serialCsvMode),
      })
      if (isCurrentRunGeneration(generation, runGenerationRef.current)) {
        runIdRef.current = results.run_id
        setRunMetadata(results)
      }
    } catch (message) {
      if (generation === null ? validationGeneration === validationGenerationRef.current : isCurrentRunGeneration(generation, runGenerationRef.current)) setRunError(String(message))
    } finally {
      if (onProgress) {
        onProgress.onmessage = () => {}
        if (progressChannelRef.current === onProgress) progressChannelRef.current = null
      }
      if (started && isCurrentRunGeneration(generation, runGenerationRef.current)) {
        setStopRequest(null)
        resetWorkflowStop()
        setRunStatus('idle')
      }
      releaseRunGate(runInFlightRef)
    }
  }, [examples.runVersion, examples.isBusy, resetWorkflowStop, validateTemplate, clearRunFeedback, workflowDraft, chartSamplingOptions, chartFitData, receiveRunProgress, streamCsv, hasWorkflowOutputs, streamOutputFolder, streamingPage, streamAllPages, backgroundCsvEnabled, backgroundCsvTarget, backgroundCsvFolder, backgroundCsvMode, serialCsvMode, scopesOutputFolder])

  const loadRunConfigUnconfirmed = loadExecutableUnconfirmed && Boolean(workflowDraft?.tool_instances.some(instance =>
    instance.tool === 'electronicload' && allWorkflowSteps(workflowDraft?.workflow.steps ?? [])
      .some(step => step.type === 'tool-action' && step.target === instance.id)))
  const runSelectedMode = useCallback(() => {
    if (loadRunConfigUnconfirmed) return
    const command = workflowRunCommand(executionMode)
    return command === 'run_workflow_live' ? runLive() : runSimulation()
  }, [executionMode, runLive, runSimulation, loadRunConfigUnconfirmed])

  // Uses the same parser as both run paths, so the button gate and the run-time
  // rejection can never disagree.
  const chartThresholdInvalid = chartSamplingOptions.enabled &&
    Number.isNaN(parseChartThresholdPercent(chartSamplingOptions.threshold))

  // Do not permit edits before the main-window close protection and
  // authoritative Example snapshot are ready.
  const operationBusy = examples.busy || draftLoading ||
    choosingStreamOutputFolder || chartSaving || liveConfirmationPending || validationStatus === 'validating' || templateIoStatus !== 'idle' || runStatus === 'running' || powersOperationBusy !== null || errorQueueBusy || exporting
  templateOperationBusyRef.current = operationBusy
  const templateOperationBusy = !examples.ready || operationBusy
  const workflowBusy = templateOperationBusy || examples.detachedTemplate
  stepEditingBusyRef.current = workflowBusy

  const handleClearLastRun = useCallback(async () => {
    if (!runWorkflowSnapshot || workflowBusy) return
    const approved = await confirm(
      t("app.clearRunConfirmation"),
      { title: t("app.clearLastRun"), kind: 'warning', okLabel: t("app.clear"), cancelLabel: t("app.cancel") },
    )
    if (!approved) return

    setClearLastRunError(null)
    try {
      const runId = runMetadata?.run_id ?? runIdRef.current
      if (runId !== null) await invoke('clear_last_run', { runId })
      runGenerationRef.current += 1
      runIdRef.current = null
      setRunWorkflowSnapshot(null)
      if (!saveChartsWithTemplate) setChartPanels([])
      setRunChartSampling(null)
      setRunChartFitData(false)
      setRunMetadata(null)
      setLastRunExecutionMode(null)
      clearRunWindows()
      setExecutionOffset(0)
      clearRunFeedback()
      setStopRequest(null)
      resetWorkflowStop()
      setCsvStreamStatus(null)
      setExportError(null)
      setExportMessage(null)
      setWorkflowChangedSinceRun(false)
    } catch (message) {
      setClearLastRunError(uiMessage("app.clearRunFailed", { error: String(message) }))
    }
  }, [runWorkflowSnapshot, runMetadata, workflowBusy, saveChartsWithTemplate, clearRunFeedback, t])

  const csvStreamFeedback = csvStreamStatus && (
    <div className="csv-stream-feedback" role="status">
      <strong>{t("app.streamingCSV")}</strong>
      <p>{csvStreamStatus.path}</p>
      {csvStreamStatus.error ? <p className="error">{t("app.cSVStreamingFailed")}{csvStreamStatus.error}</p>
        : csvStreamStatus.finished && <p className={csvStreamStatus.workflow_succeeded ? 'validation-success' : 'feedback-warning'}>{csvStreamStatus.workflow_succeeded
          ? t("app.cSVStreamedSuccessfully")
          : csvStreamStatus.rows > 0
            ? t("app.streamedCSVContainsCommittedRowsFromThisPartialRun", { value1: runMetadata?.status === 'stopped' ? t("app.workflowStopped") : t("app.workflowDidNotComplete") })
            : t("app.noRowsWereStreamed", { value1: runMetadata?.status === 'stopped' ? t("app.workflowStopped") : t("app.workflowDidNotComplete") })}</p>}
    </div>
  )

  async function selectScopesOutputFolder() {
    setScopesOutputError(null)
    try {
      const folder = await open({ directory: true, multiple: false, title: t("app.selectScopesOutputFolder") })
      if (typeof folder === 'string') setScopesOutputFolder(folder)
    } catch (message) {
      setScopesOutputError(uiMessage("app.couldNotSelectScopesOutputFolderDiagnostic", { error: String(message) }))
    }
  }

  async function selectOutputFolder() {
    setStreamOutputFolderError(null)
    setChoosingStreamOutputFolder(true)
    try {
      const folder = await open({ directory: true, multiple: false, title: t("app.selectCSVOutputFolder") })
      if (typeof folder === 'string') setStreamOutputFolder(folder)
    } catch (message) {
      setStreamOutputFolderError(uiMessage("app.couldNotSelectCSVOutputFolderDiagnostic", { error: String(message) }))
    } finally {
      setChoosingStreamOutputFolder(false)
    }
  }

  const handleExport = useCallback(async () => {
    if (!runMetadata || !hasRunOutputs || !runExportable || !hasExportableOutputRows || workflowBusy) {
      return
    }

    setExporting(true)
    setExportError(null)
    setExportMessage(null)
    try {
      const selectedPath = exportAllPages && exportFormat === 'csv'
        ? await open({ directory: true, multiple: false, title: t("app.exportAllPagesAsCSV") })
        : await save({ filters: [{ name: exportFormat.toUpperCase(), extensions: [exportFormat] }] })
      if (typeof selectedPath !== 'string') {
        return
      }
      await invoke('export_last_run_pages', {
        runId: runMetadata.run_id,
        destinationPath: selectedPath,
        page: exportAllPages ? null : runPage?.name,
        format: exportFormat,
      })
      setExportMessage(partialRun ? uiMessage("app.partialResultsExportedSuccessfully") : uiMessage("app.pagesExportedSuccessfully"))
    } catch (message) {
      setExportError(String(message))
    } finally {
      setExporting(false)
    }
  }, [runMetadata, hasRunOutputs, runExportable, hasExportableOutputRows, workflowBusy, exportAllPages, exportFormat, runPage?.name, partialRun, t])

  const insertionContainer = selectedForInsertion?.type === 'if'
    ? { parentId: selectedForInsertion.id,
        branch: preferredIfBranch.id === selectedForInsertion.id ? preferredIfBranch.branch : 'then' as StepBranch }
    : selectedForInsertion?.type === 'for' || selectedForInsertion?.type === 'while'
      ? { parentId: selectedForInsertion.id, branch: null }
      : selectedStepId ? stepContainer(workflowDraft?.workflow.steps ?? [], selectedStepId) : null
  const addingToParent = insertionContainer?.parentId
    ? allWorkflowSteps(workflowDraft?.workflow.steps ?? []).find(step => step.id === insertionContainer.parentId)
    : null
  const insertionTargetId = addingToParent
    ? addingToParent.id.match(new RegExp(`^${addingToParent.type}-(\\d+)$`))?.[1] ?? addingToParent.id
    : null
  const insertionTargetLabel = addingToParent
    ? `${addingToParent.type.toUpperCase()} ${insertionTargetId}${addingToParent.type === 'if'
      ? ` → ${insertionContainer?.branch === 'else' ? 'ELSE' : 'THEN'}` : ''}`
    : t("app.rootWorkflow")
  const selectedPalettePreset = STEP_PRESETS.find(preset => preset.value === selectedPaletteStep)
  const selectedPaletteLocked = selectedPalettePreset?.category === 'Background Workflow'
    ? !workflowDraft?.backgrounds?.length
    : selectedPalettePreset?.category === 'FG/BG Interaction'
      ? !workflowDraft?.backgrounds?.length || !workflowDraft?.workflow.interaction.enabled ||
        (selectedPalettePreset.value.startsWith('bg-get-buffer-') && !workflowDraft?.workflow.interaction.buffer.enabled)
      : selectedPalettePreset?.tool
      ? !workflowDraft?.tool_instances.some(instance => instance.tool === selectedPalettePreset.tool)
      : false
  const selectedPaletteTooDeep = !canPlaceControl(workflowDraft?.workflow.steps ?? [], addingToParent?.id ?? null) && (selectedPaletteStep === 'for' ||
    selectedPaletteStep === 'while' || selectedPaletteStep === 'if')
  const paletteCategories = STEP_CATEGORIES.map(({ category, tool }) => ({
    category,
    locked: category === 'Background Workflow' ? !workflowDraft?.backgrounds?.length
      : category === 'FG/BG Interaction'
        ? !workflowDraft?.backgrounds?.length || !workflowDraft?.workflow.interaction.enabled
        : tool !== null && !workflowDraft?.tool_instances.some(instance => instance.tool === tool),
  }))
  const availablePaletteCategories = paletteCategories.filter(item => !item.locked)
  const unavailablePaletteCategories = paletteCategories.filter(item => item.locked)

  function renderPaletteCategories(categories: typeof paletteCategories) {
    return categories.map(({ category, locked }) => {
      const presets = STEP_PRESETS.filter(preset => preset.category === category)
      const expanded = !locked && expandedStepCategories[category]
      return (
        <section key={category}>
          <h4>
            <button type="button" className="step-category-header"
              disabled={locked}
              aria-expanded={expanded}
              aria-describedby={locked ? `step-category-${category}-hint` : undefined}
              onClick={() => setExpandedStepCategories(current => ({
                ...current, [category]: !current[category],
              }))}>
              {t(STEP_CATEGORY_KEYS[category])}
              <span aria-hidden="true">{locked ? '🔒' : expanded ? '−' : '+'}</span>
            </button>
          </h4>
          {locked && <p className="step-category-hint" id={`step-category-${category}-hint`}>
            {category === 'Background Workflow'
               ? t("app.noBackgroundBindingEnableABackgroundInToolSetup")
               : category === 'FG/BG Interaction'
                 ? !workflowDraft?.backgrounds?.length
                   ? t("app.noBackgroundBindingEnableBackgroundStreamingInSetup")
                   : t("app.enableFGBGInteractionInTheWorkflowSidebar")
                 : t("app.noToolInstanceAddOneInSetup", { value1: category })}
          </p>}
          {expanded && <div className="step-palette-items">
            {presets.map((preset) => (
              <button
                key={preset.value}
                className="action-button step-palette-button"
                type="button"
                title={`${preset.fullLabel ?? preset.label}\n${t(`steps.hint.${preset.value}`)}`}
                aria-pressed={selectedPaletteStep === preset.value}
                onPointerDown={event => {
                  if (workflowBusy || event.button !== 0 || paletteDragRef.current) return
                  suppressPaletteClickRef.current = null
                  event.currentTarget.setPointerCapture(event.pointerId)
                  paletteDragRef.current = {
                    preset: preset.value, pointerId: event.pointerId, handle: event.currentTarget,
                    startX: event.clientX, startY: event.clientY, started: false,
                  }
                }}
                onPointerMove={event => {
                  const drag = paletteDragRef.current
                  if (!drag || drag.pointerId !== event.pointerId || workflowBusy) return
                  if (!drag.started && Math.hypot(event.clientX - drag.startX, event.clientY - drag.startY) >= 5) {
                    drag.started = true
                  }
                  if (drag.started) sequenceEditorRef.current?.updatePaletteDrop(event.clientX, event.clientY,
                    drag.preset === 'for' || drag.preset === 'while' || drag.preset === 'if')
                }}
                onPointerUp={event => {
                  const drag = paletteDragRef.current
                  if (!drag || drag.pointerId !== event.pointerId) return
                  const location = drag.started && !workflowBusy
                    ? sequenceEditorRef.current?.finishPaletteDrop(event.clientX, event.clientY,
                        drag.preset === 'for' || drag.preset === 'while' || drag.preset === 'if') : null
                  if (drag.started) suppressPaletteClickRef.current = drag.preset
                  finishPaletteDrag()
                  if (location) insertStepAt(preset, location)
                }}
                onPointerCancel={finishPaletteDrag}
                onLostPointerCapture={finishPaletteDrag}
                onClick={event => {
                  if (event?.detail === 0 || suppressPaletteClickRef.current !== preset.value) {
                    setSelectedPaletteStep(preset.value)
                  }
                  suppressPaletteClickRef.current = null
                }}
                disabled={workflowBusy || (preset.value.startsWith('bg-get-buffer-') && !workflowDraft?.workflow.interaction.buffer.enabled)}
              >
                {preset.label}
              </button>
            ))}
          </div>}
        </section>
      )

    })
  }

  return (
    <main className="app" style={examples.style}>
      {examples.dock}
      <header className="app-header">
        <div className="app-brand">
          <h1>{t("app.orchestratorTool")}</h1>
          {applicationVersion && (
            <p className="app-version">{t("app.v")}{applicationVersion}</p>
          )}
        </div>
        <div className="appearance-control" role="group" aria-label={t("app.interfacePreferences")}>
          <div className="header-control">
            <span>{t("app.appearance")}</span>
            <button className="action-button" type="button"
              aria-label={t("app.switchThemeTo", { value1: nextThemeLabel })} title={t("app.switchThemeTo", { value1: nextThemeLabel })}
              onClick={() => setThemePreference(nextThemePreference)}>
              ◐ {themeLabel(themePreference)}
            </button>
          </div>
          <div className="header-control">
            <span>{t("app.language")}</span>
            <button className="action-button locale-button" type="button" data-locale-switch
              aria-label={t('preferences.switchLanguage')} title={t('preferences.switchLanguage')}
              onClick={() => setLocale(locale === 'en' ? 'zh-TW' : 'en')}>
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
                <circle cx="12" cy="12" r="9" /><ellipse cx="12" cy="12" rx="4" ry="9" /><path d="M3 12h18" />
              </svg>
              {locale === 'en' ? 'English' : '繁體中文'}
            </button>
          </div>
          <div className="header-control">
            <span>{t("app.helpSection")}</span>
            <button className="action-button" type="button" onClick={() => void handleOpenHelp()}>
              {t("app.help")}
            </button>
          </div>
          {examples.header}
        </div>
      </header>

      <div className="template-toolbar" role="group" aria-label={t("app.applicationActions")}>
        <div className="template-actions" role="group" aria-label={t("app.templateActions")}>
          <span className="toolbar-group-label">{t("app.templateActions")}{examples.templateDirty ? ' *' : ''}</span>
          <div className="template-action-buttons">
            <button
              className="action-button"
              type="button"
              onClick={() => void examples.replaceTemplate('new', createDraft)}
              disabled={templateOperationBusy}
            >
              {t("app.newTemplate")}</button>
            <button
              className="action-button"
              type="button"
              onClick={() => void examples.replaceTemplate('open', handleLoadTemplate)}
              disabled={templateOperationBusy}
            >
              {t("app.openTemplate")}</button>
            <button
              className="action-button"
              type="button"
              onClick={() => void handleSaveTemplate()}
              disabled={!workflowDraft || workflowBusy}
            >
              {t("app.saveTemplate")}</button>
          </div>
        </div>
        <div className="execution-mode-control" aria-label={t("app.desktopExecutionMode")}>
          <span>{t("app.executionMode")}</span>
          <div className="execution-mode-options" role="group" aria-label={t("app.executionMode")}>
            {(['simulate', 'live'] as const).map(mode => (
              <button
                key={mode}
                className={`execution-mode-button execution-mode-${mode} ${executionMode === mode ? 'execution-mode-selected' : ''}`}
                type="button"
                aria-pressed={executionMode === mode}
                disabled={workflowBusy}
                onClick={() => {
                  if (mode !== executionMode) {
                    if (workflowDraft && hasWavegen(workflowDraft)) clearValidation()
                    else validationGenerationRef.current++
                  }
                  setExecutionMode(mode)
                  setPowersStatuses({})
                }}
              >
                {mode === 'simulate' ? t("app.simulation") : t("app.live")}
              </button>
            ))}
          </div>
        </div>
      </div>

      <p className={`execution-mode-banner execution-mode-${executionMode}`} role="status">
        {executionModeLabel(executionMode, t)}
      </p>

      {helpError && <p className="error" role="alert">{t("app.failedToOpenHelp")}{helpError}</p>}

      {templateIoStatus === 'saving' && <p role="status">{t("app.saving")}</p>}
      {templateIoStatus === 'loading' && <p role="status">{t("app.loading")}</p>}

      {examples.status(workflowBusy || draftLoading || chartDialogOwner !== null)}
      {templateIoMessage && templateIoStatus === 'idle' && (
        <p className="validation-success" role="status">
          {templateIoMessage}
        </p>
      )}

      {templateIoError && (
        <p className="error" role="alert">
          {t("app.templateIOFailed")}{templateIoError}
        </p>
      )}

      {draftLoading && <p>{t("app.creatingTemplateDraft")}</p>}

      {draftCreationError && (
        <p className="error" role="alert">
          {t("app.failedToCreateTemplateDraft")}{draftCreationError}
        </p>
      )}

      <nav className="tabs" role="tablist" aria-label={t("app.desktopSections")}>
        <button
          id="tools-tab"
          className={`tab ${activeTab === 'tools' ? 'tab-active' : ''}`}
          type="button"
          role="tab"
          aria-selected={activeTab === 'tools'}
          aria-controls="tools-panel"
          disabled={chartSaving || chartDialogOwner !== null}
          onClick={() => { setExampleLocation(null); setActiveTab('tools') }}
        >
          {t("app.tools")}</button>
        <button
          id="setup-tab"
          className={`tab ${activeTab === 'setup' ? 'tab-active' : ''}`}
          type="button"
          role="tab"
          aria-selected={activeTab === 'setup'}
          aria-controls="setup-panel"
          disabled={chartSaving || chartDialogOwner !== null}
          onClick={() => { setExampleLocation(null); setDeferSetup(false); setActiveTab('setup') }}
        >
          {t("app.setup")}</button>
        <button
          id="workflow-tab"
          className={`tab ${activeTab === 'workflow' ? 'tab-active' : ''}`}
          type="button"
          role="tab"
          aria-selected={activeTab === 'workflow'}
          aria-controls="workflow-panel"
          disabled={chartSaving || chartDialogOwner !== null}
          onClick={() => { setExampleLocation(null); setActiveTab('workflow') }}
        >
          {t("app.workflow")}</button>
        <button
          id="output-tab"
          className={`tab ${activeTab === 'output' ? 'tab-active' : ''}`}
          type="button"
          role="tab"
          aria-selected={activeTab === 'output'}
          aria-controls="output-panel"
          disabled={chartSaving || chartDialogOwner !== null}
          onClick={() => { setExampleLocation(null); setActiveTab('output') }}
        >
          {t("app.output")}</button>
      </nav>

      {activeTab === 'tools' && (
        <section id="tools-panel" role="tabpanel" aria-labelledby="tools-tab">
          <div className="section-header">
            <h2>{t("app.externalTools")}</h2>
            <div className="tool-actions">
              <div className="tool-action-choice">
              <label className="step-property-label" htmlFor="tool-to-add">{t("app.toolToAdd")}</label>
              <select id="tool-to-add" value={selectedToolToAdd}
                onChange={event => setToolToAdd(event.target.value)}
                disabled={loading || toolConfigBusy !== null || workflowBusy || unconfiguredTools.length === 0}>
                {unconfiguredTools.length === 0 && <option value="">{t("app.noToolsToAdd")}</option>}
                {unconfiguredTools.map(tool => <option key={tool.tool_id} value={tool.tool_id}>{toolTypeLabel(tool.tool_id)}</option>)}
              </select>
              </div>
              <button className="action-button" type="button"
                disabled={loading || toolConfigBusy !== null || workflowBusy || !selectedToolToAdd}
                onClick={() => { if (selectedToolToAdd) void handleBrowseToolExecutable(selectedToolToAdd) }}>
                {t("app.add")}</button>
              <button
                className="action-button"
                type="button"
                onClick={() => void refresh()}
                disabled={loading || toolConfigBusy !== null}
              >
                {t("app.refresh")}</button>
            </div>
          </div>

          {error && (
            <p className="error" role="alert">
              {t("app.failedToLoadToolStatus")}{error}
            </p>
          )}

          {toolConfigError && (
            <p className="error" role="alert">
              {t("app.failedToUpdateToolConfiguration")}{toolConfigError}
            </p>
          )}

          {loading && tools.length === 0 && !error && <p>{t("app.loadingToolStatus")}</p>}

          {!error && !loading && configuredTools.length === 0 && <p>{t("app.noExternalToolsConfigured")}</p>}

          {!error && configuredTools.length > 0 && (
            <ul className="tool-list">
              {configuredTools.map((tool) => (
                <li key={tool.tool_id} className="tool-card">
                  <div className="tool-title">
                    <span>
                      <button type="button" className="action-button tool-setup-toggle"
                        aria-expanded={expandedToolIds.includes(tool.tool_id)}
                        aria-label={t("app.details", { value1: expandedToolIds.includes(tool.tool_id) ? t("app.collapse") : t("app.expand"), value2: tool.tool_id })}
                        onClick={() => setExpandedToolIds(current => current.includes(tool.tool_id)
                          ? current.filter(id => id !== tool.tool_id) : [...current, tool.tool_id])}>
                        {expandedToolIds.includes(tool.tool_id) ? '−' : '+'}
                      </button><span className="tool-id">{tool.tool_id}</span>
                    </span>
                    <span className={`status status-${tool.executable_status}`}>
                      {EXECUTABLE_LABELS[tool.executable_status] ?? tool.executable_status}
                    </span>
                  </div>
                  <div hidden={!expandedToolIds.includes(tool.tool_id)}>
                  <dl className="tool-details">
                    <div className="detail-row">
                      <dt className="detail-label">{t("app.executable")}</dt>
                      <dd className="detail-value">
                        {EXECUTABLE_LABELS[tool.executable_status] ?? tool.executable_status}
                      </dd>
                    </div>
                    <div className="detail-row">
                      <dt className="detail-label">{t("app.compatibility")}</dt>
                      <dd className={`detail-value compatibility-${tool.compatibility}`}>
                        {COMPATIBILITY_LABELS[tool.compatibility] ?? tool.compatibility}
                      </dd>
                    </div>
                    <div className="detail-row">
                      <dt className="detail-label">{t("app.version")}</dt>
                      <dd className="detail-value">{tool.tool_version ?? '—'}</dd>
                    </div>
                    <div className="detail-row">
                      <dt className="detail-label">{t("app.workerSchema")}</dt>
                      <dd className="detail-value">
                        {formatWorkerSchemas(tool.worker_schema_versions)}
                      </dd>
                    </div>
                    <div className="detail-row">
                      <dt className="detail-label">{t("app.source")}</dt>
                      <dd className="detail-value">
                        {tool.source ? (SOURCE_LABELS[tool.source] ?? tool.source) : '—'}
                      </dd>
                    </div>
                    <div className="detail-row">
                      <dt className="detail-label">{t("app.path")}</dt>
                      <dd className="detail-value tool-path">{tool.path ?? '—'}</dd>
                    </div>
                    {tool.reason && (
                      <div className="detail-row">
                        <dt className="detail-label">{t("app.reason")}</dt>
                        <dd className="detail-value tool-reason">{tool.reason}</dd>
                      </div>
                    )}
                  </dl>
                  <div className="tool-actions">
                    <button
                      className="action-button"
                      type="button"
                      onClick={() => void handleBrowseToolExecutable(tool.tool_id)}
                      disabled={toolConfigBusy !== null || workflowBusy || loading}
                    >
                      {t("app.changePath")}</button>
                    <button
                      className="action-button"
                      type="button"
                      onClick={() => void handleResetToolExecutable(tool.tool_id)}
                      disabled={toolConfigBusy !== null || workflowBusy || loading}
                    >
                      {t("app.removeTool")}</button>
                  </div>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </section>
      )}

        <section id="setup-panel" role="tabpanel" aria-labelledby="setup-tab" hidden={activeTab !== 'setup'}>
          <div className="section-header">
            <h2>{t("app.setup")}</h2>
          </div>
          {error && <p className="error" role="alert">{t("app.failedToLoadToolConfiguration")}{error}</p>}
          {workflowDraft && !deferSetup && (
            <>
              {toolConfigError && <p className="error" role="alert">{t("app.failedToUpdateToolConfiguration2")}{toolConfigError}</p>}
              <ToolSetupEditor
                key={templateUiGeneration}
                locate={exampleLocation?.kind === 'tool' ? exampleLocation : null}
                onLocated={finishExampleLocation}
                onFollowTool={examples.active ? id => examples.followTarget('tool', id) : undefined}
                value={workflowDraft.tool_instances}
                backgrounds={workflowDraft.backgrounds}
                onBackgroundsChange={backgrounds => {
                  setWorkflowDraft(current => current ? {
                    ...current,
                    backgrounds,
                    workflow: current.backgrounds?.length && !backgrounds.length
                      ? { ...current.workflow, interaction: { ...current.workflow.interaction, enabled: false, buffer: { ...current.workflow.interaction.buffer, enabled: false } } }
                      : current.workflow,
                  } : current)
                  setWorkflowChangedSinceRun(true)
                  clearRunFeedback()
                  clearValidation()
                }}
                configuredToolTypes={configuredToolTypes}
                executionMode={executionMode}
                resourceIdentities={resourceIdentityDrafts}
                savedResources={savedResources}
                metersExecutableKey={metersExecutableKey}
                powersExecutableKey={powersExecutableKey}
                scopesExecutableKey={scopesExecutableKey}
                wavegenExecutableKey={wavegenExecutableKey} loadExecutableKey={loadExecutableKey} loadReadbackRevisions={loadReadbackRevisions} loadSettingsBusy={toolConfigBusy !== null || errorQueueBusy}
                loadExecutableReady={loadExecutableReady} loadResourceReady={loadResourceReady} onLoadSettingOperation={handleLoadSettingOperation}
                steps={allWorkflowSteps(workflowDraft.workflow.steps).filter(step => (step.type !== 'for' && step.type !== 'while' && step.type !== 'if'))}
                renderPowersDeviceStatus={instance => {
                  const deviceStatus = powersStatuses[instance.id]
                  const savedResource = savedResources[instance.id]
                  const draftResource = resourceDrafts[instance.id]
                  const resourceReady = !manualOperationRequiresSavedResource(executionMode) ||
                    (Boolean(savedResource?.trim()) && draftResource === savedResource &&
                      (backendDrafts[instance.id] ?? 'system') === (savedBackends[instance.id] ?? 'system'))
                  const operationBusy = powersOperationBusy !== null
                  const capabilityModel = executionMode === 'simulate' ? instance.simulation_model_id ?? 'simulator' : resourceIdentityDrafts[instance.id]?.model_id
                  const capabilityResult = powersCapabilityChannels?.key === powersCapabilityKey && capabilityModel
                    ? powersCapabilityChannels.models[capabilityModel] : undefined
                  const capabilityChannels = capabilityResult?.status === 'ready' ? capabilityResult.channels : []
                  const statusChannels = protectionChannelNumbers(
                    capabilityChannels, instance.setup.protection?.channels ?? [], deviceStatus?.status?.channels ?? [],
                  )
                  return <PowersDeviceStatus
                    instance={instance}
                    deviceStatus={deviceStatus}
                    executionMode={executionMode}
                    resourceReady={resourceReady && (executionMode !== 'simulate' || !instance.simulation_model_id || capabilityResult?.status === 'ready')}
                    workflowBusy={workflowBusy}
                    operationBusy={operationBusy}
                    toolConfigBusy={toolConfigBusy}
                    capabilityChannels={capabilityChannels}
                    commandSupport={executionMode === 'simulate' && capabilityResult?.status === 'ready' ? capabilityResult.command_support : undefined}
                    statusChannels={statusChannels}
                    onRefresh={refreshPowersStatus}
                    onClear={clearPowersProtection}
                  />
                }}
                renderResource={instance => {
                  const { id, tool } = instance
                  const savedResource = savedResources[id]
                  const identity = resourceIdentities[id]
                  const savedModelId = tool === 'meters'
                    ? identity?.model_id?.trim() || identity?.model?.trim() || null
                    : identity?.model_id ?? null
                  const externalTool = tools.find(status => status.tool_id === tool)
                  const executableKey = JSON.stringify([externalTool?.source, externalTool?.path, externalTool?.tool_version])
                  const loadTargetReady = tool === 'electronicload' ? loadResourceReady(id) : undefined
                  const discoveryAvailable = tool !== 'electronicload' || loadExecutableReady
                  const discoveryError = discoveryErrors[id]
                  const discoveryMessage = discoveryError && typeof discoveryError !== 'string'
                    ? [discoveryError.notice ? t(discoveryError.notice) : '', discoveryError.diagnostics].filter(Boolean).join(' ')
                    : discoveryError
                  const errorQueue = tool === 'serial' ? undefined : {
                    tool, instanceId: id, executionMode, savedResource, savedModelId, simulationModelId: instance.simulation_model_id, executableKey,
                    toolRefreshRevision,
                    bindingKey: JSON.stringify([executionMode, executableKey,
                      ...(executionMode === 'live' ? [savedResource, savedBackends[id], savedModelId] : [instance.simulation_model_id]),
                      ...(tool === 'wavegen' ? [wavegenExecutableKey, resourceDrafts[id], backendDrafts[id], identity?.serial, loadReadbackRevisions[id]?.queue ?? 0] : []),
                      ...(tool === 'electronicload' ? [loadExecutableKey, loadTargetReady, loadReadbackRevisions[id]?.all ?? 0, loadReadbackRevisions[id]?.queue ?? 0] : [])]),
                    available: tool === 'electronicload' ? loadExecutableReady : externalTool?.executable_status === 'available',
                    targetReady: tool === 'wavegen'
                      ? Boolean(savedModelId && resourceDrafts[id] === savedResource && resourceIdentityDrafts[id]?.model_id === savedModelId
                        && resourceIdentityDrafts[id]?.serial === identity?.serial
                        && (backendDrafts[id] ?? 'system') === (savedBackends[id] ?? 'system'))
                      : loadTargetReady,
                    disabled: workflowBusy || loading || toolConfigBusy !== null,
                    onRead: (onDispatched: () => void) => handleErrorQueue(tool, id, savedResource, savedModelId, onDispatched),
                  }
                  return <LiveDeviceSetup
                    instance={instance}
                    executionMode={executionMode}
                    resourceIdentity={resourceIdentityDrafts[id]}
                    resourceDraft={resourceDrafts[id]}
                    backendDraft={backendDrafts[id]}
                    discoveredResources={discoveryAvailable ? discoveredResources[id] : undefined}
                    discoveryError={discoveryAvailable ? discoveryMessage : undefined}
                    loading={loading}
                    workflowBusy={workflowBusy}
                    toolConfigBusy={toolConfigBusy}
                    powersOperationBusy={powersOperationBusy}
                    errorQueue={errorQueue}
                    loadExecutableReady={loadExecutableReady}
                    onBackendChange={handleBackendChange}
                    onTcpHostChange={handleTcpHostChange}
                    onTcpPortChange={handleTcpPortChange}
                    onResourceDraftChange={handleResourceDraftChange}
                    onListResources={handleListResources}
                    onSaveResource={(id, clear) => handleResource(id, clear, tool === 'electronicload', tool === 'wavegen')}
                    onResourceCandidateSelect={(instanceId, resource) => {
                      if (discoveryAvailable) handleResourceCandidateSelect(instanceId, resource)
                    }}
                  />
                }}
                onChange={updateToolInstances}
                disabled={workflowBusy}
              />

            </>
          )}
        </section>

      {activeTab === 'workflow' && (
        <section id="workflow-panel" role="tabpanel" aria-labelledby="workflow-tab" tabIndex={0} onKeyDown={handleStepClipboard}>
          <div className="section-header">
            <h2>{t("app.workflow")}</h2>
          </div>

          {workflowDraft && (
            <div className="workflow-summary">
              {loadRunConfigUnconfirmed && (error || toolConfigError) && <p className="error" role="alert">
                {t('app.failedToLoadToolStatus')}{error ?? toolConfigError}</p>}
              <WorkflowRunSummary
                workflowDraft={workflowDraft} workflowBusy={workflowBusy}
                toolConfigBusy={toolConfigBusy} loading={loading || loadRunConfigUnconfirmed} chartThresholdInvalid={chartThresholdInvalid}
                executionMode={executionMode} validationStatus={validationStatus} validationError={rawValidationIssue?.wavegen_channel && validationError === rawValidationIssue.message ? validationIssue?.message ?? validationError : validationError}
                runStatus={runStatus} runningText={runningText} runError={runError}
                displayedRun={displayedRun} showLastRunError={showLastRunError} livePreflight={livePreflight} liveStartError={liveStartError}
                validateDraft={validateDraft} runSelectedMode={runSelectedMode}
                stopControls={stopControls} stopFeedback={stopFeedback}
              />

              <div className="workflow-builder">
                <aside className="workflow-sidebar">
                  <section className="step-palette" aria-labelledby="step-palette-title">
                    <h3 id="step-palette-title">
                      <button type="button" className="collapsible-header"
                        aria-expanded={stepsExpanded}
                        onClick={() => setStepsExpanded(current => !current)}>
                        {t("app.steps")}<span aria-hidden="true">{stepsExpanded ? '−' : '+'}</span>
                      </button>
                    </h3>
                    {stepsExpanded && <>
                    <div className="step-insertion-target" role="status" aria-label={t("app.stepInsertionTarget")}>
                      <span className="step-insertion-target-label">{t("app.aDDINGSTEPTO")}</span>
                      <strong className="step-insertion-target-value">{insertionTargetLabel}</strong>
                    </div>
                    {addingToParent && <button className="action-button step-insertion-root-button" type="button" disabled={workflowBusy}
                      onClick={() => setSelectedStepId(null)}>{t("app.setTargetToRoot")}</button>}
                    <p className="step-palette-selected">{t("app.selectedStep")}<strong>{selectedPalettePreset?.label ?? t("app.none")}</strong></p>
                    <button className="action-button action-button-primary step-palette-add" type="button"
                      disabled={!selectedPalettePreset || workflowBusy || selectedPaletteLocked || selectedPaletteTooDeep}
                      onClick={() => { if (selectedPalettePreset) addStep(selectedPalettePreset) }}>
                      {t("app.addStep")}</button>
                    <div className="step-palette-items step-palette-scroll" role="region" aria-label={t("app.stepCategories")} tabIndex={0}>
                      {renderPaletteCategories(availablePaletteCategories)}
                      {unavailablePaletteCategories.length > 0 && (
                        <section className="step-category-unavailable">
                          <h4>
                            <button type="button" className="step-category-header"
                              aria-expanded={unavailableCategoriesExpanded}
                              onClick={() => setUnavailableCategoriesExpanded(current => !current)}>
                              {t('steps.category.unavailable', { value1: unavailablePaletteCategories.length })}
                              <span aria-hidden="true">{unavailableCategoriesExpanded ? '−' : '+'}</span>
                            </button>
                          </h4>
                          {unavailableCategoriesExpanded && <div className="step-palette-items">
                            {renderPaletteCategories(unavailablePaletteCategories)}
                          </div>}
                        </section>
                      )}
                    </div>
                    </>}
                  </section>
                  <section className="streaming-panel" aria-labelledby="scopes-output-title">
                    <h3 id="scopes-output-title"><button className="collapsible-header" type="button"
                      disabled={scopesOutputLocked}
                      aria-expanded={scopesOutputVisible}
                      aria-describedby={scopesOutputLocked ? 'scopes-output-hint' : undefined}
                      onClick={() => setScopesOutputExpanded(value => !value)}>
                      {t("app.scopesFileOutput")}<span aria-hidden="true">{scopesOutputLocked ? '🔒' : scopesOutputVisible ? '−' : '+'}</span>
                    </button></h3>
                    {scopesOutputLocked && <p className="step-category-hint" id="scopes-output-hint">
                      {t("app.noScopesToolInstanceAddOneInSetup")}</p>}
                    {scopesOutputVisible && <>
                      <p className="tool-setup-hint">{t("app.captureCSVMetadataAndScreenshotsUseThisFolderEach")}</p>
                      <span className="streaming-destination">{scopesOutputFolder ?? t("app.defaultOrchestratorApplicationFolderData")}</span>
                      <button className="action-button" type="button" disabled={workflowBusy} onClick={() => void selectScopesOutputFolder()}>{t("app.selectFolder")}</button>
                      <button className="action-button" type="button" disabled={workflowBusy || scopesOutputFolder === null}
                        onClick={() => { setScopesOutputFolder(null); setScopesOutputError(null) }}>{t("app.useDefault")}</button>
                      {scopesOutputError && <p role="alert">{scopesOutputError}</p>}
                    </>}
                  </section>
                  <section className="streaming-panel" aria-labelledby="streaming-panel-title">
                    <h3 id="streaming-panel-title">
                      <button type="button" className="collapsible-header"
                        aria-expanded={streamingExpanded}
                        onClick={() => setStreamingExpanded(current => !current)}>
                        {t("app.cSVExport")}<span aria-hidden="true">{streamingExpanded ? '−' : '+'}</span>
                      </button>
                    </h3>
                    {streamingExpanded && <>
                    <label><input type="checkbox" checked={backgroundCsvEnabled} disabled={workflowBusy || !workflowDraft.backgrounds?.length}
                      onChange={event => setBackgroundCsvEnabled(event.target.checked)} /> {t("app.streamBackgroundCSVDuringCapture")}</label>
                    <p className="value-source-help">{t('app.workflowHelp.backgroundCsv')}</p>
                    {backgroundCsvEnabled && <>
                      <select aria-label={t("app.backgroundCSVSelection")} value={backgroundCsvTarget} disabled={workflowBusy} onChange={event => setBackgroundCsvTarget(event.target.value)}>
                        <option value="all">{t("app.allBackgrounds")}</option>{workflowDraft.backgrounds?.map(background => <option key={background.id} value={background.id}>{background.id}</option>)}
                      </select>
                      <p className="value-source-help">{t(backgroundCsvTarget === 'all' ? 'app.workflowHelp.backgroundCsvAll' : 'app.workflowHelp.backgroundCsvOne')}</p>
                      <label>{t("app.scopesCSVColumns")}<select aria-label={t("app.scopesStreamingCSVColumns")} value={backgroundCsvMode}
                        disabled={workflowBusy} onChange={event => setBackgroundCsvMode(event.target.value as 'values-only' | 'values-quality')}>
                        <option value="values-only">{t("app.valuesUnits")}</option>
                        <option value="values-quality">{t("app.valuesUnitsValidityReason")}</option>
                      </select></label>
                      <p className="value-source-help">{t(`app.workflowHelp.scopeCsv.${backgroundCsvMode}`)}</p>
                        <label>{t("app.serialStreamingCSVData")}<select aria-label={t("app.serialStreamingCSVData")}
                          value={serialCsvMode} disabled={workflowBusy}
                          onChange={event => setSerialCsvMode(event.target.value as 'hex' | 'text')}>
                          <option value="hex">{t("app.hex")}</option><option value="text">{t("app.textUTF8")}</option>
                        </select></label>
                      <p className="value-source-help">{t(`app.workflowHelp.serialCsv.${serialCsvMode}`)}</p>
                      <p>{backgroundCsvFolder ?? t("app.defaultApplicationFolderData")}</p>
                      <button type="button" className="action-button" disabled={workflowBusy} onClick={() => void (async () => {
                        setChoosingStreamOutputFolder(true)
                        try { const folder = await open({ directory: true, multiple: false, title: t("app.backgroundCSVFolder") }); if (typeof folder === 'string') setBackgroundCsvFolder(folder); setBackgroundCsvError(null) }
                        catch (reason) { setBackgroundCsvError(String(reason)) }
                        finally { setChoosingStreamOutputFolder(false) }
                      })()}>{t("app.selectBackgroundFolder")}</button>
                      <button type="button" disabled={workflowBusy} onClick={() => setBackgroundCsvFolder(null)}>{t("app.useDefaultBackgroundFolder")}</button>
                      {backgroundCsvError && <p role="alert">{backgroundCsvError}</p>}
                    </>}
                    <label className="streaming-toggle">
                      <input type="checkbox" checked={streamCsv && hasWorkflowOutputs}
                        disabled={workflowBusy || !hasWorkflowOutputs}
                        onChange={event => setStreamCsv(event.target.checked)} />
                      {t("app.streamCSVDuringRun")}</label>
                    <p className="value-source-help">{t('app.workflowHelp.foregroundCsv')}</p>
                    {!hasWorkflowOutputs && <p>{t("app.streamingCSVRequiresAtLeastOneOutput")}</p>}
                    {streamCsv && hasWorkflowOutputs && <div className="streaming-fields">
                      <select aria-label={t("app.cSVStreamingMode")} disabled={workflowBusy} value={streamAllPages ? 'all' : 'selected'}
                        onChange={event => setStreamAllPages(event.target.value === 'all')}>
                        <option value="selected">{t("app.selectedPage")}</option><option value="all">{t("app.allPages")}</option>
                      </select>
                      {!streamAllPages && <select aria-label={t("app.streamingPage")} value={streamingPage} disabled={workflowBusy}
                        onChange={event => setStreamPage(event.target.value)}>{pages.map(page => <option key={page.name}>{page.name}</option>)}</select>}
                      <span className="streaming-destination">{streamOutputFolder ?? t("app.defaultApplicationFolderData2")}</span>
                      <button className="action-button" type="button" disabled={workflowBusy} onClick={() => void selectOutputFolder()}>{t("app.selectFolder")}</button>
                      {streamOutputFolder !== null && <button className="action-button" type="button" disabled={workflowBusy} onClick={() => {
                        setStreamOutputFolder(null)
                        setStreamOutputFolderError(null)
                      }}>{t("app.useDefault")}</button>}
                    </div>}
                    {streamCsv && hasWorkflowOutputs && streamOutputFolderError && (
                      <p className="error" role="alert">{streamOutputFolderError}</p>
                    )}
                    {csvStreamFeedback}
                    </>}
                  </section>
                  <section className="chart-options" aria-labelledby="chart-options-title">
                    <h3 id="chart-options-title">
                      <button type="button" className="collapsible-header"
                        aria-expanded={chartOptionsExpanded}
                        onClick={() => setChartOptionsExpanded(current => !current)}>
                        {t("app.chartOptions")}<span aria-hidden="true">{chartOptionsExpanded ? '−' : '+'}</span>
                      </button>
                    </h3>
                    {chartOptionsExpanded && <div className="chart-options-sections">
                      <section className="chart-option-section">
                        <h4>
                          <button type="button" className="step-category-header"
                            aria-expanded={chartSamplingExpanded}
                            onClick={() => setChartSamplingExpanded(current => !current)}>
                            {t("app.sampling")}<span aria-hidden="true">{chartSamplingExpanded ? '−' : '+'}</span>
                          </button>
                        </h4>
                        {chartSamplingExpanded && <fieldset className="chart-sampling-fields" disabled={workflowBusy}>
                          <label><input type="checkbox" checked={chartSamplingOptions.enabled}
                            onChange={event => setChartSamplingOptions(current => ({ ...current, enabled: event.target.checked }))} />
                            {t("app.preserveSignificantChanges")}</label>
                          <p className="value-source-help">{t('app.workflowHelp.sampling')}</p>
                          <label className="chart-sampling-threshold">{t("app.changeThreshold")}<input aria-label={t("app.changeThreshold")} type="number" min="0" step="any"
                              aria-describedby={chartThresholdInvalid ? 'chart-threshold-help chart-threshold-error' : 'chart-threshold-help'}
                              aria-invalid={chartThresholdInvalid || undefined}
                              disabled={!chartSamplingOptions.enabled} value={chartSamplingOptions.threshold}
                              onChange={event => setChartSamplingOptions(current => ({ ...current, threshold: event.target.value }))} />
                          </label>
                          <p id="chart-threshold-help" className="value-source-help">{t('app.workflowHelp.threshold')}</p>
                          {chartThresholdInvalid && <p id="chart-threshold-error" className="step-property-error" role="alert">
                            {t("app.changeThresholdMustBeAFiniteNumberGreaterThan")}</p>}
                          <label><input type="checkbox" checked={chartSamplingOptions.showMarkers}
                            disabled={!chartSamplingOptions.enabled}
                            onChange={event => setChartSamplingOptions(current => ({ ...current, showMarkers: event.target.checked }))} />
                            {t("app.showSignificantChangeMarkers")}</label>
                          <p className="tool-setup-hint">{t("app.simulationAmpLiveLineChartsMarkersHighlightOnlyQualifying")}</p>
                        </fieldset>}
                      </section>
                      <section className="chart-option-section">
                        <h4>
                          <button type="button" className="step-category-header"
                            aria-expanded={chartYAxisExpanded}
                            onClick={() => setChartYAxisExpanded(current => !current)}>
                            {t("app.yAxis")}<span aria-hidden="true">{chartYAxisExpanded ? '−' : '+'}</span>
                          </button>
                        </h4>
                        {chartYAxisExpanded && <fieldset className="chart-y-axis-fields" disabled={workflowBusy}>
                          <label><input type="checkbox" checked={chartFitData}
                            onChange={event => setChartFitData(event.target.checked)} />
                            {t("app.fitData")}</label>
                          <p className="tool-setup-hint">{t("app.simulationAmpLiveLineChartsAutoYAxisFollows")}</p>
                        </fieldset>}
                      </section>
                    </div>}
                  </section>
                  <InteractionSettingsEditor key={templateUiGeneration}
                    value={workflowDraft.workflow.interaction}
                    hasBackground={Boolean(workflowDraft.backgrounds?.length)}
                    disabled={workflowBusy} onChange={interaction => {
                      setWorkflowDraft(current => current ? { ...current, workflow: { ...current.workflow, interaction } } : current)
                      setWorkflowChangedSinceRun(true); clearRunFeedback(); setTemplateIoMessage(null)
                    }} />
                </aside>

                <SequenceEditor
                  paletteDropRef={sequenceEditorRef}
                  workflowRevision={workflowDraft}
                  canLocatePaste={() => !stepEditingBusyRef.current && !runInFlightRef.current && stepClipboardRef.current.length > 0}
                  steps={workflowDraft.workflow.steps}
                  selectedStepIds={selectedStepIds}
                  onSelectStep={(id, modifiers, options) => {
                    const next = selectStep(workflowDraft.workflow.steps, selection, id, modifiers)
                    setStepSelection(next)
                    if (options?.follow !== false) examples.followTarget('step', next.active)
                  }}
                  onReorderSteps={reorderStep}
                  validationIssue={validationIssue}
                  stepLabel={step => stepLabel(step, workflowDraft.tool_instances)}
                  instances={workflowDraft.tool_instances}
                  backgrounds={workflowDraft.backgrounds ?? []}
                  runResults={runWorkflowSnapshot && !workflowChangedSinceRun ? displayedRun?.step_summaries ?? null : null}
                  formatMeasurement={formatMeasurement}
                  workflowBusy={workflowBusy}
                  onMoveStep={moveStep}
                  onDeleteStep={deleteStep}
                  onClearWorkflow={() => void clearWorkflow()}
                  density={stepDensity}
                  onDensityChange={setStepDensity}
                  collapsedStepIds={collapsedStepIds}
                  collapsedBranches={collapsedBranches}
                  onToggleContainer={toggleSequenceContainer}
                  onToggleBranch={toggleSequenceBranch}
                  onSetAllExpanded={setAllSequenceExpanded}
                />

                <StepPropertiesEditor
                  workflowDraft={workflowDraft} workflowBusy={workflowBusy}
                  selectedStepId={selectedStepId} selectedStepIds={selectedStepIds}
                  validationIssue={validationIssue}
                  editingStepId={editingStepId} stepIdDraft={stepIdDraft} stepIdEditError={stepIdEditError}
                  setEditingStepId={setEditingStepId} setStepIdDraft={setStepIdDraft}
                  setStepIdEditError={setStepIdEditError} saveEditedStepId={saveEditedStepId}
                  updateStep={updateStep} updateToolArgument={updateToolArgument} updateSetpointValue={updateSetpointValue}
                  preferredIfBranch={preferredIfBranch} setPreferredIfBranch={setPreferredIfBranch}
                  templateUiGeneration={templateUiGeneration} interactionCommandDrafts={interactionCommandDrafts}
                  setInteractionCommandDrafts={setInteractionCommandDrafts}
                  resourceIdentityDrafts={resourceIdentityDrafts} executionMode={executionMode}
                  scopesExecutableKey={scopesExecutableKey} wavegenExecutableKey={wavegenExecutableKey} loadExecutableKey={loadExecutableKey} powersCapabilityChannels={powersCapabilityChannels}
                  powersCapabilityKey={powersCapabilityKey} outputSteps={outputSteps} pages={pages}
                  stepPresets={STEP_PRESETS}
                />
              </div>

              {displayedRun && (
                <section className="run-messages" aria-labelledby="run-messages-title">
                  <h3 id="run-messages-title">
                    <button type="button" className="collapsible-header"
                      aria-expanded={messagesExpanded}
                      onClick={() => setMessagesExpanded(current => !current)}>
                      {t("app.messages")}<span aria-hidden="true">{messagesExpanded ? '−' : '+'}</span>
                    </button>
                  </h3>
                  <p className="run-result-count">
                    {t(messageVisibleTotal === 1 ? 'app.messageCountOne' : 'app.messageCountMany', { count: messageVisibleTotal.toLocaleString(locale) })} {t("app.oldestFirst")}{messagesExpanded && messageVisibleTotal > MESSAGE_WINDOW_SIZE && messages.retained > 0 && t("app.showingTheMostRecent", { value1: messages.retained.toLocaleString(locale) })}
                  </p>
                  {messagesExpanded && <>
                    <div className="last-run-page-tabs" role="tablist" aria-label={t("app.messages")}>
                      {MESSAGE_TARGETS.map((target, index) => (
                        <button key={target} type="button" role="tab"
                          id={`message-tab-${index}`} aria-controls="run-messages-body"
                          aria-selected={target === messageTarget}
                          tabIndex={target === messageTarget ? 0 : -1}
                          onClick={() => setMessageTarget(target)}>
                          {t(`messages.${target}`)}
                        </button>
                      ))}
                    </div>
                    <div id="run-messages-body" role="tabpanel" aria-labelledby={`message-tab-${MESSAGE_TARGETS.indexOf(messageTarget)}`}>
                      {currentMessageRead && <p role={currentMessageRead.error ? 'alert' : 'status'}>{currentMessageRead.error
                        ? <>{t('app.resultReadFailed')}{currentMessageRead.error} <button type="button" onClick={() => setMessageRetry(v => v + 1)}>{t('app.resultReadRetry')}</button></>
                        : t('app.resultReadLoading')}</p>}
                      {messages.items.length === 0
                        ? currentMessageRead?.error ? null : <p className="step-properties-empty">
                            {messages.total > 0 ? t("app.loadingMessages") : t("app.noMessagesWereProducedByThisRun")}
                          </p>
                        : <ol className="run-message-list" aria-label={t("app.messages2", { value1: t(`messages.${messageTarget}`) })}>
                            {messages.items.map((text, index) => (
                              <li className="run-message" key={`${messageTarget}:${index}`}>
                                <pre>{text}</pre>
                              </li>
                            ))}
                          </ol>}
                    </div>
                  </>}
                </section>
              )}

              {displayedRun && (
                <section className="run-results" aria-labelledby="run-results-title">
                  <h3 id="run-results-title">
                    <button type="button" className="collapsible-header"
                      aria-expanded={executionsExpanded}
                      onClick={() => setExecutionsExpanded(current => !current)}>
                      {t("app.lastRunExecutionResults")}{lastRunExecutionMode && <span className={`execution-mode-badge execution-mode-${lastRunExecutionMode}`}>{executionModeLabel(lastRunExecutionMode, t)}</span>}
                      <span aria-hidden="true">{executionsExpanded ? '−' : '+'}</span>
                    </button>
                  </h3>
                  <p className="run-result-count">
                    {t(executions.total === 1 ? 'app.executionCountOne' : 'app.executionCountMany', { count: executions.total.toLocaleString(locale) })} {t("app.latestFirst")}</p>
                  {executionsExpanded && <>
                  {executionReadCurrent && <p role={executionReadCurrent.error ? 'alert' : 'status'}>{executionReadCurrent.error
                    ? <>{t('app.resultReadFailed')}{executionReadCurrent.error} <button type="button" onClick={() => setExecutionRetry(v => v + 1)}>{t('app.resultReadRetry')}</button></>
                    : t('app.resultReadLoading')}</p>}
                  {executions.total > EXECUTION_WINDOW_SIZE && <div className="section-header">
                    <p aria-live="polite">
                      {t("app.showing")}{executions.start.toLocaleString(locale)}{t("app.ndash")}{executions.end.toLocaleString(locale)} {t("app.of")}{executions.total.toLocaleString(locale)}
                    </p>
                    <div className="result-chart-panel-actions">
                      <button className="action-button" type="button" disabled={!executions.hasNewer}
                        onClick={() => setExecutionOffset(Math.max(0, executionOffset - EXECUTION_WINDOW_SIZE))}>{t("app.newer")}</button>
                      <button className="action-button" type="button" disabled={!executions.hasOlder}
                        onClick={() => setExecutionOffset(executionOffset + EXECUTION_WINDOW_SIZE)}>{t("app.older")}</button>
                    </div>
                  </div>}
                  <ol key={executions.offset} className="run-result-list" aria-label={t("app.lastRunExecutionResults2")} tabIndex={0}>
                    {executions.items.map((result, executionIndex) => {
                      const resultStep = runStepsById.get(result.step_id)
                      const isOutput = resultStep?.type === 'output'
                      const formattedMeasurement = formatMeasurement(result.output)
                      const measurement = result.status !== 'succeeded'
                        ? null
                        : isOutput
                          ? result.output_omitted && result.output === null
                            ? t("app.previewOmitted")
                            : `${JSON.stringify(result.output)}${result.output_omitted ? ' …' : ''}`
                          : formattedMeasurement
                            ? `${formattedMeasurement}${result.output_omitted ? ' …' : ''}`
                            : result.output_omitted
                              ? t("app.previewOmitted")
                              : null
                      const statusLabel =
                        result.status === 'succeeded'
                          ? t("app.success")
                          : result.status === 'failed'
                            ? t("app.failed")
                            : t("app.cancelled")
                      const statusMark =
                        result.status === 'succeeded'
                          ? '✓'
                          : result.status === 'failed'
                            ? '✕'
                            : '—'

                      return (
                        <li key={`${executionIndex}:${occurrenceKey(result)}`} className="run-result-card">
                          <span
                            className={`run-result-mark run-result-${result.status}`}
                            aria-hidden="true"
                          >
                            {statusMark}
                          </span>
                          <div className="run-result-content">
                            <div className="run-result-summary">
                              <code className="workflow-step-id">{result.step_id}</code>
                              {result.for_iteration && <span>{t("app.for")}{result.for_iteration.for_step_id} {t("app.iteration")}{result.for_iteration.iteration_index + 1}</span>}
                              {result.while_iteration && <span>{t("app.while")}{result.while_iteration.while_step_id} {t("app.iteration")}{result.while_iteration.iteration_index + 1}</span>}
                              <span className={`run-result-status run-result-${result.status}`}>
                                {statusLabel}
                              </span>
                              {measurement && (
                                <span className="run-result-measurement">{measurement}</span>
                              )}
                            </div>
                            {result.status === 'failed' && result.message && (
                              <FailureDetails message={result.message} step={resultStep} />
                            )}
                          </div>
                        </li>
                      )
                    })}
                  </ol>
                  </>}
                </section>
              )}
            </div>
          )}
        </section>
      )}
      {activeTab === 'output' && (
        <ChartDialogsContext.Provider value={chartDialogs}>
        <section id="output-panel" role="tabpanel" aria-labelledby="output-tab">
          <div className="section-header">
            <h2>{t("app.output")}</h2>
          </div>
          {stopControls}
          {stopFeedback}
          {csvStreamFeedback}
          {!hasWorkflowOutputs && !workflowDraft?.backgrounds?.length && (
            <>
              <p>{t("app.noWorkflowOutputsDefined")}</p>
              <p>{t("app.addOutputStepsToTheWorkflowToPublishFinal")}</p>
            </>
          )}
          {!runWorkspace.visible ? (
            <>
              <p>{t("app.noRunResultsYet")}</p>
              <p>{t("app.runTheWorkflowToViewItsOutputs")}</p>
            </>
          ) : (
            <section aria-labelledby="last-run-title">
              <div className="section-header">
                <h3 id="last-run-title">{t("app.lastRun")}{lastRunExecutionMode && <span className={`execution-mode-badge execution-mode-${lastRunExecutionMode}`}>{executionModeLabel(lastRunExecutionMode, t)}</span>}</h3>
                {runWorkflowSnapshot && <button className="action-button action-button-danger" type="button"
                  disabled={workflowBusy} onClick={() => void handleClearLastRun()}>{t("app.clearLastRun")}</button>}
              </div>
              {clearLastRunError && <p className="error" role="alert">{clearLastRunError}</p>}
              {runStatus === 'running' && <p role="status">{runningText}</p>}
              {displayedRun?.status === 'stopped' && <p role="status">{t("app.runStopped")}</p>}
              {runWorkflowSnapshot && <OutputCharts key={`charts-${displayedRun?.run_id ?? 'starting'}`} runId={displayedRun?.run_id ?? null}
                pages={runPages} metadata={displayedRun?.pages ?? []} backgrounds={runWorkflowSnapshot.backgrounds ?? []}
                currentDraftBackgrounds={exampleChartDraft && saveChartsWithTemplate
                  ? (exampleChartDraft.backgrounds ?? []).filter(background => exampleChartDraft.tool_instances.some(tool => tool.id === background.tool_instance_id && tool.tool !== 'serial'))
                  : workflowDraft?.backgrounds ?? null}
                draftPages={chartDraft ? outputPages(chartDraft.workflow.steps) : undefined} exampleActive={examples.active}
                toolKinds={Object.fromEntries(runWorkflowSnapshot.tool_instances.map(instance => [instance.id, instance.tool]))}
                panels={chartPanels} onPanelsChange={setChartPanels} chartData={chartData} running={runStatus === 'running'}
                onSavingChange={handleChartSavingChange} changeSettings={runChartSampling} fitData={runChartFitData}
                saveChartsWithTemplate={saveChartsWithTemplate} onSaveChartsWithTemplateChange={setSaveChartsWithTemplate}
                locate={exampleLocation?.kind === 'chart' ? exampleLocation : null} onLocated={finishExampleLocation}
                onFollowChart={examples.active ? id => examples.followTarget('chart', id) : undefined}
                selections={backgroundChartSelections} isEditingLocked={examples.isBusy} />}
              {runWorkflowSnapshot && <LiveMonitors key={`monitors-${displayedRun?.run_id ?? 'starting'}`}
                runId={displayedRun?.run_id ?? null} backgrounds={runWorkflowSnapshot.backgrounds ?? []}
                toolKinds={Object.fromEntries(runWorkflowSnapshot.tool_instances.map(instance => [instance.id, instance.tool]))}
                running={runStatus === 'running'} />}
              <Collapsible title={t("app.foregroundOutput")} framed>
              {runPage && <div className="output-source-card">
                <h4>{t("app.source")}</h4>
                <label>{t("app.outputPage")}<select value={runPage.name} disabled={chartSaving}
                    onChange={event => setSelectedRunPage(event.target.value)}>
                    {runPages.map(page => <option key={page.name} value={page.name}>{page.name}</option>)}
                  </select>
                </label>
                <p className="output-source-meta">{t("app.page")}{runPages.indexOf(runPage) + 1} {t("app.of")}{runPages.length}</p>
                <p className="output-source-help">{t("app.selectAnOutputPageFromThisRunToView")}</p>
              </div>}
              <div id="last-run-workspace" role="region" aria-label={t("app.outputPageResults")}>
                {!hasRunOutputs && <p>{t("app.noWorkflowOutputsWereDefinedForThisRun")}</p>}
                {partialRun && <p className="feedback-warning" role="status">{runMetadata.pages.some(page => page.row_count > 0)
                  ? t("app.runDidNotFullyCompleteCommittedRowsArePartial")
                  : t("app.runDidNotFullyCompleteNoCommittedOutputRows")}</p>}
                {displayedRun?.status === 'failed' && displayedRun.error && (
                  <div className="error" role="alert">
                    <p className="failure-run-title">{t("app.runFailed")}</p>
                    <FailureDetails message={displayedRun.error} />
                  </div>
                )}
                {(runPageMetadata?.row_count ?? 0) === 0 && <p>{t("app.noCommittedOutputRows")}</p>}
                {runPageMetadata && runPageMetadata.row_count > 0 && <div className="numeric-display-settings">
                  <label>{t("app.numberDisplay")}<select value={numericFormat.mode} onChange={event => setNumericFormat(current => ({
                      ...current, mode: event.target.value as NumericDisplayFormat['mode'],
                    }))}>
                      <option value="auto">{t("app.auto")}</option><option value="fixed">{t("app.fixed")}</option><option value="raw">{t("app.raw")}</option>
                    </select>
                  </label>
                  {numericFormat.mode === 'fixed' && <label>{t("app.decimalPlaces")}<select value={numericFormat.decimalPlaces} onChange={event => setNumericFormat(current => ({
                      ...current, decimalPlaces: Number(event.target.value),
                    }))}>
                      {Array.from({ length: 13 }, (_, places) => <option key={places} value={places}>{places}</option>)}
                    </select>
                  </label>}
                </div>}
                {runPageMetadata && runPageMetadata.row_count > 0 && <PageResultSummary summaries={runPageMetadata.summaries} outputs={runOutputs} numericFormat={numericFormat} />}
                {displayedRun && runPage && runPageMetadata && runPageMetadata.row_count > 0 && (
                  <Collapsible className="output-data" title={t("app.outputData")}>
                    <p className="output-row-count">
                      {t(runPageMetadata.row_count === 1 ? "app.outputRowCountOne" : "app.outputRowCountOther", { count: runPageMetadata.row_count })}{t("app.latestFirst")}</p>
                    <VirtualizedOutputTable key={`${displayedRun.run_id}:${runPage.name}`} runId={displayedRun.run_id} page={runPage.name}
                      rowCount={runPageMetadata.row_count} revision={runPageMetadata.revision}
                      outputs={runOutputs} iterationRows={runPageMetadata.iteration_rows} numericFormat={numericFormat} />
                  </Collapsible>
                )}
              </div>

          <div className="output-export-settings">
            <h4>{t("app.exportSettings")}</h4>
            <div className="output-export-controls">
              <label>{t("app.pages")}<select aria-label={t("app.exportPages")} disabled={workflowBusy} value={exportAllPages ? 'all' : 'current'}
                  onChange={event => setExportAllPages(event.target.value === 'all')}>
                  <option value="current">{t("app.runPage")}</option><option value="all">{t("app.allRunPages")}</option>
                </select>
              </label>
              <label>{t("app.format")}<select aria-label={t("app.exportFormat")} disabled={workflowBusy} value={exportFormat}
                  onChange={event => setExportFormat(event.target.value as 'csv' | 'xlsx')}>
                  <option value="csv">{t("app.cSV")}</option><option value="xlsx">{t("app.xLSX")}</option>
                </select>
              </label>
              <button className="action-button" type="button" onClick={() => void handleExport()}
                disabled={!hasRunOutputs || !runExportable || !hasExportableOutputRows || workflowBusy}>
                {exporting ? t("app.exporting") : t("app.export", { value1: partialRun ? t("app.partial") : '', value2: exportFormat.toUpperCase() })}
              </button>
            </div>
            <p className="output-export-help">{exportAllPages && exportFormat === 'csv'
              ? t("app.exportAllOutputPagesAsSeparateCSVFilesChoose")
              : exportAllPages
                ? t("app.exportAllOutputPagesInOneXLSXFileChoose")
                : t("app.exportTheSelectedOutputPageChooseAFileName")}</p>
            {exportMessage && <p className="validation-success" role="status">{exportMessage}</p>}
            {exportError && <p className="error" role="alert">{t("app.exportFailed")}{exportError}</p>}
          </div>
              </Collapsible>
              {!!runWorkflowSnapshot?.backgrounds?.length && displayedRun && <BackgroundOutput key={`background-${displayedRun.run_id}`}
                runId={displayedRun.run_id} backgrounds={runWorkflowSnapshot.backgrounds} running={runStatus === 'running'}
                onExportingChange={setExporting} numericFormat={numericFormat} onNumericFormatChange={setNumericFormat} />}
            </section>
          )}

        </section>
        </ChartDialogsContext.Provider>
      )}
    </main>
  )
}

export default App
