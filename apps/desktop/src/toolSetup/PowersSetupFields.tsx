import { useI18n } from '../i18n/I18nProvider'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { ExecutionMode } from '../executionMode'
import { protectionChannelNumbers, updatePowersProtectionSetting } from '../powersProtectionSetup'
import type { PowersProtectionChannel, PowersSetup, SetupWarningProps } from './types'

type PowersCapabilities = {
  model_id: string
  model_name: string
  channels: number[]
  protection_features: {
    ovp_voltage: boolean
    ocp: boolean
    ocp_delay: boolean
    ocp_delay_triggers: string[]
  }
}

export default function PowersSetupFields({ value, onChange, modelId, executionMode, powersExecutableKey, children, onWarningChange }: {
  value: PowersSetup
  onChange: (value: PowersSetup) => void
  modelId: string | null | undefined
  executionMode: ExecutionMode
  powersExecutableKey: string
  children?: ReactNode
} & SetupWarningProps) {
  const { t } = useI18n()
  const [enabledEmptySetup, setEnabledEmptySetup] = useState<PowersSetup | null>(null)
  const protectionEnabled = value.protection !== undefined || enabledEmptySetup === value
  const changeSetting = (setup: PowersSetup) => {
    setEnabledEmptySetup(null)
    onChange(setup)
  }
  const [loaded, setLoaded] = useState<{ request: object; value: PowersCapabilities | null } | null>(null)
  const capabilityModelId = modelId ?? null
  const key = JSON.stringify([executionMode, capabilityModelId, powersExecutableKey])
  const request = useMemo(() => ({}), [key])
  useEffect(() => {
    if (executionMode === 'live' && !capabilityModelId) return
    let cancelled = false
    invoke<PowersCapabilities>('get_powers_capabilities', { modelId: capabilityModelId, executionMode }).then(
      value => { if (!cancelled) setLoaded({ request, value }) },
      () => { if (!cancelled) setLoaded({ request, value: null }) },
    )
    return () => { cancelled = true }
  }, [capabilityModelId, executionMode, request])
  const capabilities = loaded?.request === request ? loaded.value : null
  const channels = value.protection?.channels ?? []
  const features = capabilities?.protection_features
  const hasConfigurableProtection = Boolean(features && (
    features.ovp_voltage || features.ocp || features.ocp_delay || features.ocp_delay_triggers.length > 0
  ))
  const displayChannels = protectionChannelNumbers(capabilities?.channels ?? [], channels)
  const [expanded, setExpanded] = useState(false)
  const capabilityFailed = (executionMode === 'simulate' || Boolean(modelId))
    && loaded?.request === request && !capabilities
  const configuredChannels = channels.filter(record => Object.keys(record).length > 1)
  const protectionUnavailable = Boolean(capabilities && !hasConfigurableProtection
    && configuredChannels.length > 0)
  const unsupportedChannels = capabilities
    ? configuredChannels.filter(record => !capabilities.channels.includes(record.channel))
    : []
  const featureLabels = {
    ovp_voltage: t("toolSetupEditor.oVPVoltageV"), ocp: t("toolSetupEditor.oCP"),
    ocp_delay: t("toolSetupEditor.oCPDelayS"), ocp_delay_trigger: t("toolSetupEditor.oCPDelayTrigger"),
  } as const
  const unsupportedFeatureLines = capabilities && features && !protectionUnavailable
    ? configuredChannels
      .filter(record => capabilities.channels.includes(record.channel))
      .flatMap(record => {
        const unsupported = (Object.keys(featureLabels) as (keyof typeof featureLabels)[])
          .filter(field => record[field] !== undefined && (field === 'ocp_delay_trigger'
            ? !features.ocp_delay_triggers.includes(record.ocp_delay_trigger as string)
            : !features[field]))
        return unsupported.length ? [t("toolSetupEditor.unsupportedSettings", {
          value1: record.channel, value2: unsupported.map(field => featureLabels[field]).join(', '),
        })] : []
      })
    : []
  const warnings = [
    ...(capabilityFailed ? [t("toolSetupEditor.capabilityUnavailableCheckTheConfiguredPowersTool")] : []),
    ...(protectionUnavailable ? [t("toolSetupEditor.protectionConfigurationIsUnavailableForTheCurrentModel")] : []),
    ...(unsupportedChannels.length ? [t("toolSetupEditor.unsupportedChannels", {
      value1: [...unsupportedChannels].sort((a, b) => a.channel - b.channel)
        .map(record => `CH${record.channel}`).join(', '),
    })] : []),
    ...unsupportedFeatureLines,
  ]
  const hasWarning = warnings.length > 0
  useEffect(() => { onWarningChange?.(hasWarning) }, [hasWarning, onWarningChange])
  return <div className="powers-protection-fields">
    <h4 className="powers-section-heading">
      <button type="button" className="action-button tool-setup-toggle" aria-expanded={expanded}
        aria-label={t("toolSetupEditor.protectionSetup", { value1: expanded ? t("toolSetupEditor.collapse") : t("toolSetupEditor.expand") })} onClick={() => setExpanded(!expanded)}>
        {expanded ? '−' : '+'}
      </button>{t("toolSetupEditor.protectionSetup2")}</h4>
    {!expanded && warnings.map(warning =>
      <p key={warning} className="tool-setup-hint" role="alert">{warning}</p>)}
    <div hidden={!expanded}>
    <label className="powers-protection-toggle">
      <input type="checkbox" checked={protectionEnabled} onChange={event => {
        setEnabledEmptySetup(event.target.checked ? value : null)
        if (!event.target.checked) onChange({})
      }} />
      <span>{t("toolSetupEditor.useProtectionSetup")}</span>
    </label>
    <p className="tool-setup-hint">{t("toolSetupEditor.onlyChangedValuesAreStoredUnchangedLeavesTheInstrument")}</p>
    {executionMode === 'live' && !modelId && <p className="tool-setup-hint">{t("toolSetupEditor.capabilityUnavailableSelectOrRefreshASupportedLiveResource")}</p>}
    {(executionMode === 'simulate' || modelId) && loaded?.request !== request && <p className="tool-setup-hint">{t("toolSetupEditor.loadingOfflineProtectionCapabilities")}</p>}
    {(executionMode === 'simulate' || modelId) && loaded?.request === request && !capabilities && <p className="tool-setup-hint">{t("toolSetupEditor.capabilityUnavailableCheckTheConfiguredPowersTool")}</p>}
    {capabilities && !hasConfigurableProtection && <p className="tool-setup-hint">{t("toolSetupEditor.protectionConfigurationIsUnavailableForTheCurrentModel")}</p>}
    <div className="powers-table-scroll">
      <table className="powers-protection-table">
        <thead><tr>
          <th scope="col">{t("toolSetupEditor.channel")}</th><th scope="col">{t("toolSetupEditor.oVPVoltageV")}</th><th scope="col">{t("toolSetupEditor.oCP")}</th>
          <th scope="col">{t("toolSetupEditor.oCPDelayS")}</th><th scope="col">{t("toolSetupEditor.oCPDelayTrigger")}</th>
        </tr></thead>
        <tbody>{displayChannels.map(channel => {
          const record = channels.find(item => item.channel === channel) ?? { channel }
          const supported = (field: 'ovp_voltage' | 'ocp' | 'ocp_delay') =>
            capabilities?.channels.includes(channel) === true && features?.[field] === true
          const triggers = (['setting-change', 'cc-transition'] as const).filter(trigger =>
            capabilities?.channels.includes(channel) && features?.ocp_delay_triggers.includes(trigger))
          const unsupportedTrigger = record.ocp_delay_trigger !== undefined && !triggers.includes(record.ocp_delay_trigger)
          return <tr key={channel}>
            <th scope="row">{channel}
              {capabilities && !capabilities.channels.includes(channel) &&
                <span className="tool-setup-hint">{t("toolSetupEditor.unavailableExistingSettingsPreserved")}</span>}
            </th>
            <td>
              <input aria-label={t("toolSetupEditor.channelOVPVoltageV", { value1: channel })} type="number" min={0} step="any" placeholder={t("toolSetupEditor.unchanged")}
                value={record.ovp_voltage ?? ''} disabled={!protectionEnabled || !supported('ovp_voltage')} onChange={event => {
                  if (event.target.value === '' || Number.isFinite(Number(event.target.value))) {
                    changeSetting(updatePowersProtectionSetting(value, channel, 'ovp_voltage',
                      event.target.value === '' ? undefined : Number(event.target.value)))
                  }
                }} />
              {capabilities && record.ovp_voltage !== undefined && !supported('ovp_voltage') &&
                <span className="tool-setup-hint">{t("toolSetupEditor.unsupportedByTheCurrentModelExistingValuePreserved")}</span>}
            </td>
            <td>
              <select aria-label={t("toolSetupEditor.channelOCP", { value1: channel })} value={record.ocp ?? ''} disabled={!protectionEnabled || !supported('ocp')}
                onChange={event => changeSetting(updatePowersProtectionSetting(value, channel, 'ocp',
                  (event.target.value || undefined) as PowersProtectionChannel['ocp']))}>
                <option value="">{t("toolSetupEditor.unchanged")}</option><option value="on">{t("toolSetupEditor.on")}</option><option value="off">{t("toolSetupEditor.off")}</option>
              </select>
              {capabilities && record.ocp !== undefined && !supported('ocp') &&
                <span className="tool-setup-hint">{t("toolSetupEditor.unsupportedByTheCurrentModelExistingValuePreserved")}</span>}
            </td>
            <td>
              <input aria-label={t("toolSetupEditor.channelOCPDelayS", { value1: channel })} type="number" min={0} step="any" placeholder={t("toolSetupEditor.unchanged")}
                value={record.ocp_delay ?? ''} disabled={!protectionEnabled || !supported('ocp_delay')} onChange={event => {
                  if (event.target.value === '' || Number.isFinite(Number(event.target.value))) {
                    changeSetting(updatePowersProtectionSetting(value, channel, 'ocp_delay',
                      event.target.value === '' ? undefined : Number(event.target.value)))
                  }
                }} />
              {capabilities && record.ocp_delay !== undefined && !supported('ocp_delay') &&
                <span className="tool-setup-hint">{t("toolSetupEditor.unsupportedByTheCurrentModelExistingValuePreserved")}</span>}
            </td>
            <td>
              <select aria-label={t("toolSetupEditor.channelOCPDelayTrigger", { value1: channel })} value={record.ocp_delay_trigger ?? ''}
                disabled={!protectionEnabled || triggers.length === 0 || unsupportedTrigger}
                onChange={event => changeSetting(updatePowersProtectionSetting(value, channel, 'ocp_delay_trigger',
                  (event.target.value || undefined) as PowersProtectionChannel['ocp_delay_trigger']))}>
                <option value="">{t("toolSetupEditor.unchanged")}</option>
                {(['setting-change', 'cc-transition'] as const).map(trigger =>
                  <option key={trigger} value={trigger} disabled={!triggers.includes(trigger)}>
                    {trigger === 'setting-change' ? t("toolSetupEditor.settingChange") : t("toolSetupEditor.cCTransition")}
                  </option>)}
              </select>
              {capabilities && unsupportedTrigger &&
                <span className="tool-setup-hint">{t("toolSetupEditor.unsupportedByTheCurrentModelExistingValuePreserved")}</span>}
            </td>
          </tr>
        })}</tbody>
      </table>
    </div>
    {value.protection && <p className="tool-setup-hint">{t("toolSetupEditor.protectionSettingsAreConfiguredForThisPowerInstanceAdd")}</p>}
    {children}
    </div>
  </div>
}

