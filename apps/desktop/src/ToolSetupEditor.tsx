import { invoke } from "@tauri-apps/api/core"
import { useI18n } from './i18n/I18nProvider'
import { toolInstanceLabel, toolTypeLabel } from './toolInstanceLabel'
import { useCallback, useEffect, useState, useLayoutEffect, useRef } from 'react'
import type { ReactNode } from 'react'
import { executionModeLabel, type ExecutionMode } from './executionMode'
import BackgroundSetup from './BackgroundSetup'
import type { BackgroundConfig, WorkflowStep } from './workflow'
import WavegenSetupFields from './toolSetup/WavegenSetupFields'
import ElectronicLoadSetupFields from './toolSetup/ElectronicLoadSetupFields'
import type { LoadReadbackRevision, LoadSettingOperation } from './electronicload'
import MetersSetupFields from './toolSetup/MetersSetupFields'
import PowersSetupFields from './toolSetup/PowersSetupFields'
import { ScopesCapabilityProvider } from './toolSetup/scopesCapabilities'
import ScopesSetupFields from './toolSetup/ScopesSetupFields'
import SerialSetupFields from './toolSetup/SerialSetupFields'
import type { ToolInstance } from './toolSetup/types'

export default function ToolSetupEditor({ value, configuredToolTypes, steps, onChange, disabled, renderResource, renderPowersDeviceStatus, resourceIdentities, savedResources, executionMode, metersExecutableKey, powersExecutableKey, scopesExecutableKey, wavegenExecutableKey, loadExecutableKey, loadReadbackRevisions, loadSettingsBusy, loadExecutableReady, loadResourceReady, onLoadSettingOperation, backgrounds = [], onBackgroundsChange, locate, onLocated, onFollowTool }: {
  locate?: { id: string; sequence: number } | null
  onLocated?: (sequence: number) => void; onFollowTool?: (instanceId: string) => void
  value: ToolInstance[]; steps: WorkflowStep[]; onChange: (value: ToolInstance[]) => void; disabled: boolean
  configuredToolTypes: ToolInstance['tool'][]
  resourceIdentities: Record<string, { model: string | null; model_id?: string | null } | null>
  savedResources?: Record<string, string>
  executionMode: ExecutionMode
  metersExecutableKey: string
  powersExecutableKey: string
  scopesExecutableKey: string
  wavegenExecutableKey?: string
  loadExecutableKey?: string
  loadReadbackRevisions?: Record<string, LoadReadbackRevision>
  loadSettingsBusy?: boolean
  loadExecutableReady?: boolean
  loadResourceReady?: (instanceId: string) => boolean
  onLoadSettingOperation?: (instanceId: string, command: LoadSettingOperation, onDispatched: () => void) => Promise<unknown>
  renderResource: (instance: ToolInstance) => ReactNode
  renderPowersDeviceStatus: (instance: Extract<ToolInstance, { tool: 'powers' }>) => ReactNode
  backgrounds?: BackgroundConfig[]
  onBackgroundsChange?: (value: BackgroundConfig[]) => void
}) {
  const { t } = useI18n()
  const [models, setModels] = useState<{ tool: string; id: string; name: string }[] | null>(null)
  const [modelError, setModelError] = useState(false)
  useEffect(() => {
    let active = true
    void Promise.resolve().then(() => invoke<{ tool: string; id: string; name: string }[]>('simulation_models')).then(
      result => { if (active) { if (Array.isArray(result)) setModels(result); else setModelError(true) } },
      () => { if (active) setModelError(true) },
    )
    return () => { active = false }
  }, [])
  const modelOptions = (instance: ToolInstance) => models?.filter(model => model.tool === instance.tool) ?? []
  const selectedModel = (instance: ToolInstance) => instance.simulation_model_id ?? modelOptions(instance)[0]?.id

  function setupSummary(instance: ToolInstance, background?: BackgroundConfig): string {
    const modelName = modelOptions(instance).find(model => model.id === selectedModel(instance))?.name
    const type = [toolTypeLabel(instance.tool), executionMode === 'simulate' ? modelName : undefined].filter(Boolean).join(' · ')
    if (instance.tool === 'wavegen') {
      const channels = instance.setup.output?.channels.map(item => 'CH' + item.channel)
      return [type, channels?.length ? t('wave.outputSetup') + ' ' + channels.join(', ') : t('wave.unchanged')].join(' · ')
    }
    if (instance.tool === 'electronicload') {
      const { protection, average, von } = instance.setup
      const protectionSummary = Object.values(protection ?? {}).some(value => value !== undefined)
        ? t('load.protectionConfigured') : t('toolSetupEditor.noProtectionSettingsConfigured')
      const averageSummary = t('load.averageSummary', { value: average ?? t('load.unchanged') })
      const vonSummary = t('load.vonSummary', {
        value: von ? t('load.vonConfigured', { voltage: von.voltage, latch: von.latch.toUpperCase() }) : t('load.unchanged'),
      })
      return `${type} · ${protectionSummary} · ${averageSummary} · ${vonSummary}`
    }
    if (instance.tool === 'serial') return instance.setup.transport === 'tcp'
      ? t("toolSetupEditor.tcpSummary", { value1: instance.setup.io_timeout_ms ?? 1000 })
      : t("toolSetupEditor.serialSummary", { value1: instance.setup.baud, value2: instance.setup.data_bits })
    if (instance.tool === 'powers') return `${type} · ${instance.setup.protection ? t("toolSetupEditor.protectionSetup2") : t("toolSetupEditor.noProtectionSettingsConfigured")}`
    if (instance.tool === 'scopes') return t("toolSetupEditor.scopeSummary", { type, acquisition: instance.setup.acquisition ? t("toolSetupEditor.acquisitionSetup2") : t("toolSetupEditor.acquisitionUnchanged"), count: instance.setup.channels?.length ?? 0 })
    if (instance.tool !== 'meters') return `${type} · ${t("toolSetupEditor.noAdditionalSetup")}`
    const meters = instance.setup
    const voltage = meters.measurement === 'voltage-dc'
    const range = meters.range_mode === 'auto' ? t("toolSetupEditor.autoRange")
      : meters.manual_range !== null && Number.isFinite(meters.manual_range)
        ? t("toolSetupEditor.manualRangeSummary", { value1: meters.manual_range, value2: voltage ? 'V' : 'A' }) : t("toolSetupEditor.manualRange2")
    const trigger = ({ software: background ? t("toolSetupEditor.software") : t("toolSetupEditor.single"), immediate: t("toolSetupEditor.immediate"), external: t("toolSetupEditor.external"), 'software-custom': t("toolSetupEditor.softwareCustom"), 'immediate-custom': t("toolSetupEditor.immediateCustom"), 'external-custom': t("toolSetupEditor.externalCustom") } as const)[meters.trigger_mode ?? 'software']
    return `${type} · ${trigger} · ${voltage ? t("toolSetupEditor.dCVoltage") : t("toolSetupEditor.dCCurrent")} · ${range} · NPLC ${meters.nplc}`
  }

  const [collapsedIds, setCollapsedIds] = useState<string[]>([])
  const [warningIds, setWarningIds] = useState<string[]>([])
  const valueRef = useRef(value)
  valueRef.current = value
  // Stable per-instance reporters: reporting the same state returns the
  // previous state, and a removed instance can never be re-added by a
  // late report.
  const reportWarning = useCallback((key: string, hasWarning: boolean) => {
    if (hasWarning && !valueRef.current.some(instance => (`${instance.tool}:${instance.id}` === key || `${instance.tool}:${instance.id}:background` === key))) return
    setWarningIds(current => hasWarning === current.includes(key) ? current
      : hasWarning ? [...current, key] : current.filter(item => item !== key))
  }, [])
  const warningReporters = useRef(new Map<string, (hasWarning: boolean) => void>())
  const warningReporter = (instance: ToolInstance, background = false) => {
    const key = background ? `${instance.tool}:${instance.id}:background` : `${instance.tool}:${instance.id}`
    let reporter = warningReporters.current.get(key)
    if (!reporter) {
      reporter = hasWarning => reportWarning(key, hasWarning)
      warningReporters.current.set(key, reporter)
    }
    return reporter
  }
  useEffect(() => {
    setCollapsedIds(current => {
      const remaining = current.filter(id => value.some(instance => instance.id === id))
      return remaining.length === current.length ? current : remaining
    })
    setWarningIds(current => {
      const remaining = current.filter(key =>
        value.some(instance => (`${instance.tool}:${instance.id}` === key || `${instance.tool}:${instance.id}:background` === key)))
      return remaining.length === current.length ? current : remaining
    })
    for (const key of warningReporters.current.keys()) {
      if (!value.some(instance => (`${instance.tool}:${instance.id}` === key || `${instance.tool}:${instance.id}:background` === key))) {
        warningReporters.current.delete(key)
      }
    }
  }, [value])
  useEffect(() => {
    if (locate) setCollapsedIds(current => current.filter(id => id !== locate.id))
  }, [locate])
  const located = useRef<number | undefined>(undefined)
  useLayoutEffect(() => {
    if (!locate || located.current === locate.sequence || collapsedIds.includes(locate.id)) return
    const node = Array.from(document.querySelectorAll<HTMLElement>('[data-example-tool]')).find(item => item.dataset.exampleTool === locate.id)
    if (node) {
      located.current = locate.sequence
      node.scrollIntoView?.({ block: 'nearest' })
      onLocated?.(locate.sequence)
    }
  }, [locate, collapsedIds, onLocated])
  const [selectedTool, setTool] = useState<ToolInstance['tool'] | ''>('')
  const tool = configuredToolTypes.includes(selectedTool as ToolInstance['tool'])
    ? selectedTool : configuredToolTypes[0] ?? ''
  const instanceCounts = value.reduce<Partial<Record<ToolInstance['tool'], number>>>((counts, instance) => {
    counts[instance.tool] = (counts[instance.tool] ?? 0) + 1
    return counts
  }, {})
  return <section className="tool-setup" aria-labelledby="tool-setup-title">
    <h3 id="tool-setup-title">{t("toolSetupEditor.toolSetup")}</h3>
    {value.length > 0 && <section className="tool-instance-summary" aria-labelledby="tool-instance-summary-title">
      <h4 id="tool-instance-summary-title">{t("toolSetupEditor.toolInstanceSummary")}</h4>
      <dl className="tool-instance-counts">
        {Object.entries(instanceCounts).map(([type, count]) => <div key={type}>
          <dt>{toolTypeLabel(type)}</dt><dd>{count}</dd>
        </div>)}
      </dl>
    </section>}
    <fieldset disabled={disabled || !tool}>
      <legend>{t("toolSetupEditor.addToolInstance")}</legend>
      <div className="tool-setup-add-controls tool-setup-add-instance-controls">
      <div className="tool-setup-tool-choice">
      <label htmlFor="tool-instance-type" className="step-property-label">{t("toolSetupEditor.selectToolType")}</label>
      <select id="tool-instance-type" aria-label={t("toolSetupEditor.toolType")} value={tool} onChange={event => setTool(event.target.value as ToolInstance['tool'])}>
        {!tool && <option value="">{t("toolSetupEditor.noConfiguredTools")}</option>}
        {configuredToolTypes.map(type => <option key={type} value={type}>{toolTypeLabel(type)}</option>)}
      </select>
      </div>
      <button type="button" className="action-button" onClick={() => {
        if (!tool) return
        let n = 1
        while (value.some(instance => instance.id === `${tool}-${n}`)) n++
        const id = `${tool}-${n}`
        const instance: ToolInstance = tool === 'meters'
          ? { id, tool, setup: { measurement: 'voltage-dc', range_mode: 'auto', manual_range: null,
              nplc: 1, auto_zero: 'on', dcv_input_impedance: null, current_terminal: null,
              vm_comp_slope: null,
              trigger_mode: 'software', sample_count: 1, buffer_drain_size: null,
              allow_buffer_overflow_risk: false } }
          : tool === 'serial'
            ? { id, tool, setup: { transport: 'serial', baud: 115200, data_bits: 8, parity: 'none', stop_bits: 1, flow_control: 'none', timeout_ms: 1000, connect_timeout_ms: 3000, io_timeout_ms: 1000 } }
            : { id, tool, setup: {} }
        setCollapsedIds(current => current.filter(collapsedId => collapsedId !== id))
        setWarningIds(current => current.filter(warningId => warningId !== `${tool}:${id}` && warningId !== `${tool}:${id}:background`))
        const model = selectedModel(instance)
        onChange([...value, model ? { ...instance, simulation_model_id: model } : instance])
      }}>{t("toolSetupEditor.addToolInstance")}</button>
      </div>
    </fieldset>
    {!tool && <p className="tool-setup-hint">{t("toolSetupEditor.configureAnExternalToolInToolsBeforeAddingA")}</p>}
    {value.map(instance => {
      const collapsed = collapsedIds.includes(instance.id)
      const background = backgrounds.find(item => item.tool_instance_id === instance.id)
      const referenced = steps.some(step => step.type === 'tool-action' && step.target === instance.id)
      const card = <fieldset key={instance.id} data-example-tool={instance.id} className="tool-instance-card" disabled={disabled}>
        <legend>
          <button type="button" className="action-button tool-setup-toggle"
            data-scopes-count-disclosure={instance.tool === 'scopes' ? '' : undefined}
            aria-expanded={!collapsed} aria-label={`${collapsed ? t("toolSetupEditor.expand") : t("toolSetupEditor.collapse")} ${instance.id}`}
            onClick={() => {
              // Only a user's own expansion activates follow; collapsing
              // and the programmatic locate expansion above never do.
              if (collapsed) onFollowTool?.(instance.id)
              setCollapsedIds(current => collapsed
                ? current.filter(id => id !== instance.id) : [...current, instance.id])
            }}>
            {collapsed ? '+' : '−'}
          </button>
          {onFollowTool
            ? <button type="button" className="collapsible-title-button" onClick={() => {
                // Title activation also expands a collapsed card, as one
                // activation; it never collapses an expanded card.
                if (collapsed) setCollapsedIds(current => current.filter(id => id !== instance.id))
                onFollowTool(instance.id)
              }}>{toolInstanceLabel(instance, false)}</button>
            : <span>{toolInstanceLabel(instance, false)}</span>}
          <span className={`execution-mode-badge execution-mode-${executionMode}`}>{executionModeLabel(executionMode, t)}</span>
          {collapsed && (warningIds.includes(`${instance.tool}:${instance.id}`) || warningIds.includes(`${instance.tool}:${instance.id}:background`)) &&
            <span className="tool-setup-warning-badge" role="status">⚠ {t("toolSetupEditor.setupWarning")}</span>}
        </legend>
        {instance.display_name?.trim() && <p className="tool-setup-hint">{t("toolSetupEditor.instanceID")}{instance.id}</p>}
        {!configuredToolTypes.includes(instance.tool) && <p className="tool-setup-hint" role="status">
          {toolTypeLabel(instance.tool)} {t("toolSetupEditor.isNotConfiguredInTools")}</p>}
        {collapsed && <p className="tool-setup-hint">{setupSummary(instance, background)}</p>}
        {/* Keep setup fields mounted so collapsing never discards local drafts or reloads capabilities. */}
        <div hidden={collapsed}>
          <label className="step-property-field">
            <span className="step-property-label">{t("toolSetupEditor.displayNameOptional")}</span>
            <input type="text" disabled={disabled} value={instance.display_name ?? ''}
              onChange={event => {
                if (disabled) return
                const display_name = event.target.value || undefined
                onChange(value.map(item => item.id === instance.id ? { ...item, display_name } : item))
              }}
              onBlur={event => {
                if (disabled) return
                const display_name = event.target.value.trim() || undefined
                if (display_name === instance.display_name) return
                onChange(value.map(item => item.id === instance.id ? { ...item, display_name } : item))
              }} />
            <span className="tool-setup-hint">{t("toolSetupEditor.leaveBlankToUseTheDefaultInstanceID")}</span>
          </label>
          <p>{toolTypeLabel(instance.tool)}</p>
          {executionMode === 'simulate' && instance.tool !== 'serial' && <label className="step-property-field">
            <span className="step-property-label">{t("toolSetupEditor.simulationModel")}</span>
            <select value={selectedModel(instance) ?? ''} disabled={disabled || instance.tool === 'electronicload' || !modelOptions(instance).length}
              onChange={event => {
                const id = event.target.value
                if (modelOptions(instance).some(model => model.id === id))
                  onChange(value.map(item => item.id === instance.id ? { ...instance, simulation_model_id: id } : item))
              }}>
              {!modelOptions(instance).length && <option value="">{modelError ? t("toolSetupEditor.simulationModelsUnavailable") : t("toolSetupEditor.simulationModelsLoading")}</option>}
              {modelOptions(instance).map(model => <option key={model.id} value={model.id}>{model.name}</option>)}
            </select>
          </label>}
          {instance.tool === 'meters'
            ? <MetersSetupFields metersExecutableKey={metersExecutableKey}
                onWarningChange={warningReporter(instance)}
                model={executionMode === 'live' ? resourceIdentities[instance.id]?.model : instance.simulation_model_id}
                executionMode={executionMode}
                background={background}
                value={{ meters: instance.setup }}
                onChange={({ meters }) => {
                  onChange(value.map(item => item.id === instance.id ? { ...instance, setup: meters } : item))
                  if (background && meters.trigger_mode !== instance.setup.trigger_mode) {
                    const software = meters.trigger_mode === 'software' || meters.trigger_mode === 'software-custom'
                    onBackgroundsChange?.(backgrounds.map(item => item.id === background.id
                      ? { ...item, timer_interval_ms: software ? item.timer_interval_ms ?? 1000 : undefined } : item))
                  }
                }} />
            : instance.tool === 'powers'
              ? <PowersSetupFields value={instance.setup} onWarningChange={warningReporter(instance)}
                  modelId={executionMode === 'live' ? resourceIdentities[instance.id]?.model_id : instance.simulation_model_id}
                  executionMode={executionMode}
                  powersExecutableKey={powersExecutableKey}
                  onChange={setup => onChange(value.map(item => item.id === instance.id ? { ...instance, setup } : item))}>
                  <div className="powers-device">
                    <h4 className="powers-section-heading">{t("toolSetupEditor.device")}</h4>
                    {renderPowersDeviceStatus(instance)}
                  </div>
                </PowersSetupFields>
              : instance.tool === 'scopes'
                ? <ScopesSetupFields value={instance.setup} onWarningChange={warningReporter(instance)} onChange={setup => onChange(value.map(item => item.id === instance.id ? { ...instance, setup } : item))}
                    modelId={executionMode === 'live' ? resourceIdentities[instance.id]?.model_id : instance.simulation_model_id}
                    executionMode={executionMode} scopesExecutableKey={scopesExecutableKey} />
              : instance.tool === 'electronicload'
                ? <ElectronicLoadSetupFields value={instance.setup} executionMode={executionMode}
                    onWarningChange={warningReporter(instance)}
                    modelId={resourceIdentities[instance.id]?.model_id} liveResource={savedResources?.[instance.id]}
                    executableKey={loadExecutableKey ?? ''}
                    readbackRevision={loadReadbackRevisions?.[instance.id]}
                    executableReady={loadExecutableReady}
                    resourceReady={loadResourceReady?.(instance.id) ?? (executionMode === 'simulate')}
                    disabled={disabled || Boolean(loadSettingsBusy)}
                    onChange={setup => onChange(value.map(item => item.id === instance.id ? { ...instance, setup } : item))}
                    onOperate={(command, onDispatched) => onLoadSettingOperation?.(instance.id, command, onDispatched) ?? Promise.resolve(undefined)} />
              : instance.tool === 'serial'
                ? <SerialSetupFields value={instance.setup} onChange={setup =>
                    onChange(value.map(item => item.id === instance.id ? { ...instance, setup } : item))} />
              : <WavegenSetupFields value={instance.setup} executionMode={executionMode} disabled={disabled}
                  onWarningChange={warningReporter(instance)}
                  modelId={executionMode === 'live' ? resourceIdentities[instance.id]?.model_id : instance.simulation_model_id} executableKey={wavegenExecutableKey ?? ''}
                  onChange={setup => onChange(value.map(item => item.id === instance.id ? { ...instance, setup } : item))} />}
          {onBackgroundsChange && instance.tool !== 'electronicload' && instance.tool !== 'wavegen' && <BackgroundSetup instance={instance} value={backgrounds} steps={steps} onChange={onBackgroundsChange}
            onWarningChange={warningReporter(instance, true)} executionMode={executionMode} modelId={executionMode === 'live' ? resourceIdentities[instance.id]?.model_id : instance.simulation_model_id ?? null}
            scopesExecutableKey={scopesExecutableKey} />}
          {renderResource(instance)}
          <button type="button" className="action-button action-button-danger" disabled={referenced || backgrounds.some(background => background.tool_instance_id === instance.id)}
            onClick={() => onChange(value.filter(item => item.id !== instance.id))}>{t("toolSetupEditor.removeToolInstance")}</button>
          {referenced && <p className="tool-setup-hint">{t("toolSetupEditor.referencedByWorkflowStepsRemoveThoseStepsBeforeRemoving")}</p>}
        </div>
      </fieldset>
      return instance.tool === 'scopes' ? <ScopesCapabilityProvider key={instance.id} input={{
        modelId: executionMode === 'live' ? resourceIdentities[instance.id]?.model_id : instance.simulation_model_id,
        executionMode, scopesExecutableKey,
      }}>{card}</ScopesCapabilityProvider> : card
    })}
  </section>
}
