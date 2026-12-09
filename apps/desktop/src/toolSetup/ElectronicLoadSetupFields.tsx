import { useState } from 'react'
import { useI18n } from '../i18n/I18nProvider'
import type { ExecutionMode } from '../executionMode'
import { protectionLimits, useLoadCapabilities, type ElectronicLoadSetup, type Limits, type LoadSettingOperation } from '../electronicload'

type Props = {
  value: ElectronicLoadSetup
  executionMode: ExecutionMode
  modelId?: string | null
  liveResource?: string
  executableKey: string
  disabled: boolean
  resourceReady: boolean
  onChange: (setup: ElectronicLoadSetup) => void
  onOperate: (command: LoadSettingOperation) => Promise<unknown>
}

export default function ElectronicLoadSetupFields({ value, executionMode, modelId, liveResource, executableKey, disabled, resourceReady, onChange, onOperate }: Props) {
  const { t } = useI18n()
  const query = useLoadCapabilities(executionMode, modelId, executableKey)
  const caps = query?.caps
  const [result, setResult] = useState<{ key: string; command: LoadSettingOperation; value?: unknown; error?: string }>()
  const resultKey = JSON.stringify([executionMode, modelId, liveResource, executableKey])
  const scope = executionMode === 'live' ? 'product_live' : 'simulate'

  async function operate(command: LoadSettingOperation) {
    try {
      const reply = await onOperate(command)
      if (reply !== undefined) setResult({ key: resultKey, command, value: reply })
    } catch (error) {
      setResult({ key: resultKey, command, error: String(error) })
    }
  }

  function numberField(field: string, number: number | undefined, limit: Limits | undefined, change: (value: number | undefined) => void) {
    return <label key={field} className="step-property-field">
      <span className="step-property-label">{t('load.' + field)} {limit?.unit && `(${limit.unit})`}</span>
      <input type="number" value={number ?? ''} disabled={disabled}
        min={limit?.minimum} max={limit?.maximum ?? undefined} step={limit?.resolution ?? 'any'}
        onChange={event => change(Number.isFinite(event.target.valueAsNumber) ? event.target.valueAsNumber : undefined)} />
    </label>
  }

  function operation(command: LoadSettingOperation) {
    return <button type="button" className="action-button" disabled={disabled || !resourceReady || !caps?.support[command]?.[scope]}
      onClick={() => void operate(command)}>{t('load.' + command)}</button>
  }

  return <>
    {query?.error && <p role="alert">{query.error}</p>}
    {executionMode === 'live' && !resourceReady && <p>{t('load.identifyFirst')}</p>}
    {executionMode === 'simulate' && <p className="tool-setup-hint">{t('load.standaloneSimulation')}</p>}
    {caps && <p>{caps.model.canonical_model}</p>}
    <details>
      <summary>{t('load.protectionSetup')}</summary>
      <p className="tool-setup-hint">{t('load.leaveBlank')}</p>
      <label className="step-property-field">
        <span className="step-property-label">{t('load.software_current_enabled')}</span>
        <select value={String(value.protection?.software_current_enabled ?? '')} disabled={disabled}
          onChange={event => {
            const protection = { ...value.protection }
            if (event.target.value === '') delete protection.software_current_enabled
            else protection.software_current_enabled = event.target.value === 'true'
            onChange({ ...value, protection: Object.keys(protection).length ? protection : undefined })
          }}>
          <option value="">{t('load.unchanged')}</option>
          <option value="true">ON</option><option value="false">OFF</option>
        </select>
      </label>
      {protectionLimits.map(field => numberField(field, value.protection?.[field], caps?.protection.parameters[field], number => {
        const protection = { ...value.protection }
        if (number === undefined) delete protection[field]
        else protection[field] = number
        onChange({ ...value, protection: Object.keys(protection).length ? protection : undefined })
      }))}
      <div className="tool-actions">{operation('protection-status')}{operation('protection-clear')}</div>
    </details>
    <details>
      <summary>{t('load.auxiliarySetup')}</summary>
      {numberField('average_count', value.average, caps?.average.count, average => onChange({ ...value, average }))}
      <label>
        <input type="checkbox" checked={value.von !== undefined} disabled={disabled}
          onChange={event => onChange({ ...value, von: event.target.checked ? { voltage: caps?.von.voltage.minimum ?? 0, latch: 'off' } : undefined })} />
        {t('load.applyVon')}
      </label>
      {value.von && <>
        {numberField('vonVoltage', value.von.voltage, caps ? { ...caps.von.voltage, unit: 'V' } : undefined, voltage => {
          if (voltage !== undefined && value.von) onChange({ ...value, von: { ...value.von, voltage } })
        })}
        <label className="step-property-field">
          <span className="step-property-label">{t('load.vonLatch')}</span>
          <select value={value.von.latch} disabled={disabled} onChange={event => {
            if (value.von) onChange({ ...value, von: { ...value.von, latch: event.target.value === 'on' ? 'on' : 'off' } })
          }}><option value="off">OFF</option><option value="on">ON</option></select>
        </label>
      </>}
      <p className="tool-setup-hint">{t('load.vonPrecondition')}</p>
      <div className="tool-actions">{operation('average-status')}{operation('von-status')}</div>
    </details>
    {resourceReady && result?.key === resultKey && <div>
      <h5>{t('load.' + result.command)}</h5>
      {result.error ? <p role="alert">{result.error}</p> : <pre role="status">{JSON.stringify(result.value, null, 2)}</pre>}
    </div>}
  </>
}
