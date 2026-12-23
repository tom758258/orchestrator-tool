import { useEffect, useId, useState, type ReactNode } from 'react'
import { useI18n } from '../i18n/I18nProvider'
import { executionModeLabel, type ExecutionMode } from '../executionMode'
import {
  protectionLimits, useLoadCapabilities, type ElectronicLoadSetup, type LoadCapabilities, type LoadSettingOperation,
  type Limits, type LoadSettingReadbacks, type LoadReadbackRevision,
} from '../electronicload'
import type { SetupWarningProps } from './types'

type Props = SetupWarningProps & {
  value: ElectronicLoadSetup
  executionMode: ExecutionMode
  modelId?: string | null
  liveResource?: string
  executableKey: string
  executableReady?: boolean
  readbackRevision?: LoadReadbackRevision
  disabled: boolean
  resourceReady: boolean
  onChange: (setup: ElectronicLoadSetup) => void
  onOperate: (command: LoadSettingOperation, onDispatched: () => void) => Promise<unknown>
}

type Readbacks = {
  [Command in LoadSettingOperation]?: { value?: LoadSettingReadbacks[Command]; error?: string }
}

const readableProtectionFlags = ['OC', 'OP', 'OT', 'OV']

function SetupSection({ title, children }: { title: string; children: ReactNode }) {
  const { t } = useI18n()
  const [expanded, setExpanded] = useState(false)
  const panelId = useId()
  return <>
    <h4 className="powers-section-heading">
      <button type="button" className="action-button tool-setup-toggle"
        aria-expanded={expanded} aria-controls={panelId}
        aria-label={t('load.toggleSection', { action: t(expanded ? 'toolSetupEditor.collapse' : 'toolSetupEditor.expand'), title })}
        onClick={() => setExpanded(current => !current)}>{expanded ? '−' : '+'}</button>
      {title}
    </h4>
    <div id={panelId} hidden={!expanded}>{children}</div>
  </>
}

function Readback({ title, mode, rows, errors, message }: {
  title: string
  mode: ExecutionMode
  rows: { label: string; value?: string | number }[]
  errors?: (string | undefined)[]
  message?: string
}) {
  const { t } = useI18n()
  const titleId = useId()
  return <section className="load-readback" aria-labelledby={titleId}>
    <h5 id={titleId}>{title}</h5>
    <span className={`execution-mode-badge execution-mode-${mode}`}>{executionModeLabel(mode, t)}</span>
    <p className="tool-setup-hint">{t('load.readbackHint')}</p>
    {errors?.map((error, index) => error && <p className="error" role="alert" key={index}>{error}</p>)}
    <div role="status">
      {message && <p className="validation-success">{message}</p>}
      <dl>
        {rows.map(({ label, value }) => <div key={label}>
          <dt>{label}</dt><dd>{value ?? '—'}</dd>
        </div>)}
      </dl>
    </div>
  </section>
}

function useReadbacks(onOperate: Props['onOperate']) {
  const [readbacks, setReadbacks] = useState<Readbacks>({})
  const [clearPending, setClearPending] = useState(false)
  function record<Command extends LoadSettingOperation>(
    command: Command, result: { value?: LoadSettingReadbacks[Command]; error?: string },
  ) {
    setReadbacks(current => ({
      ...current,
      // Only the latest protection operation can describe the device. A failed
      // attempt also supersedes older evidence; a cancelled operation does not record a result.
      ...(command === 'protection-clear' && { 'protection-status': undefined }),
      ...(command === 'protection-status' && { 'protection-clear': undefined }),
      [command]: result,
    }))
  }
  async function operate<Command extends LoadSettingOperation>(command: Command) {
    try {
      const reply = await onOperate(command, () => {
        if (command !== 'protection-clear') return
        // Clear can change the device before its reply arrives. Do not present
        // either old protection result as current while waiting for that reply.
        setReadbacks(current => ({ ...current, 'protection-status': undefined, 'protection-clear': undefined }))
        setClearPending(true)
      })
      if (reply !== undefined) record(command, { value: reply as LoadSettingReadbacks[Command] })
    } catch (error) {
      record(command, { error: String(error) })
    } finally {
      if (command === 'protection-clear') setClearPending(false)
    }
  }
  return { readbacks, operate, clearPending }
}

type FieldsProps = Pick<Props, 'value' | 'executionMode' | 'disabled' | 'resourceReady' | 'onChange' | 'onOperate'> & {
  caps: LoadCapabilities | undefined
}

export default function ElectronicLoadSetupFields({
  value, executionMode, modelId, liveResource, executableKey, executableReady = true, readbackRevision, disabled, resourceReady, onChange, onOperate, onWarningChange,
}: Props) {
  const { t } = useI18n()
  const query = useLoadCapabilities(executionMode, modelId, executableKey)
  // Only a capability query failure marks the card; readback and manual
  // operation results stay in their existing sections.
  const hasWarning = Boolean(query?.error)
  useEffect(() => { onWarningChange?.(hasWarning) }, [hasWarning, onWarningChange])
  const caps = query?.caps
  const target = JSON.stringify([executionMode, modelId, liveResource, executableKey, resourceReady, readbackRevision?.all ?? 0])
  const fields = { value, executionMode, disabled, resourceReady, onChange, onOperate, caps }

  return <>
    {query?.error && <p role="alert">{query.error}</p>}
    {!executableReady ? <p className="tool-setup-hint">{t('load.executableNotReady')}</p>
      : executionMode === 'live' && !resourceReady && <p>{t('load.identifyFirst')}</p>}
    {executionMode === 'simulate' && <p className="tool-setup-hint">{t('load.standaloneSimulation')}</p>}
    {caps && <p>{caps.model.canonical_model}</p>}
    <SetupSection title={t('load.protectionSetup')}>
      <ProtectionFields key={JSON.stringify([target, readbackRevision?.protection ?? 0])} {...fields} />
    </SetupSection>
    <SetupSection title={t('load.auxiliarySetup')}>
      <AuxiliaryFields key={target} {...fields} />
    </SetupSection>
  </>
}

function NumberField({ label, value, limits, step, placeholder, disabled, description, onChange }: {
  label: string
  value?: number
  limits?: Limits
  step?: number
  placeholder?: string
  disabled: boolean
  description?: string
  onChange: (value: number | undefined) => void
}) {
  return <label className="step-property-field">
    <span className="step-property-label">{label}{limits?.unit && ` (${limits.unit})`}</span>
    <input type="number" value={value ?? ''} disabled={disabled} placeholder={placeholder} aria-describedby={description}
      min={limits?.minimum} max={limits?.maximum ?? undefined} step={limits?.resolution ?? step ?? 'any'}
      onChange={event => onChange(Number.isFinite(event.target.valueAsNumber) ? event.target.valueAsNumber : undefined)} />
  </label>
}

function OperationButton({ command, caps, executionMode, disabled, resourceReady, operate }: {
  command: LoadSettingOperation
  caps: LoadCapabilities | undefined
  executionMode: ExecutionMode
  disabled: boolean
  resourceReady: boolean
  operate: (command: LoadSettingOperation) => Promise<void>
}) {
  const { t } = useI18n()
  const scope = executionMode === 'live' ? 'product_live' : 'simulate'
  const danger = command === 'protection-clear' && executionMode === 'live'
  return <button type="button" className={`action-button${danger ? ' action-button-danger' : ''}`}
    disabled={disabled || !resourceReady || !caps?.support[command]?.[scope]}
    onClick={() => void operate(command)}>{t('load.' + command)}</button>
}

function ProtectionFields({ value, caps, onChange, onOperate, ...operationProps }: FieldsProps) {
  const { t } = useI18n()
  const { readbacks, operate, clearPending } = useReadbacks(onOperate)
  const status = readbacks['protection-status']
  const clear = readbacks['protection-clear']
  const setting = status?.value?.settings
  const changeProtection = (protection: NonNullable<ElectronicLoadSetup['protection']>) =>
    onChange({ ...value, protection: Object.keys(protection).length ? protection : undefined })
  const conditionLabel = (condition: LoadSettingReadbacks['protection-clear']['condition'] | undefined) => {
    if (!condition) return undefined
    if (condition.flags.length) return condition.flags.map(flag =>
      readableProtectionFlags.includes(flag) ? t('load.flag.' + flag) : t('load.reportedFlag', { flag })).join(', ')
    return condition.raw === 0 ? t('load.noActiveConditions') : t('load.unknownCondition', { code: condition.raw })
  }

  return <>
    <p className="tool-setup-hint">{t('load.leaveBlank')}</p>
    <div className="load-setup-fields">
      <label className="step-property-field">
        <span className="step-property-label">{t('load.software_current_enabled')}</span>
        <select value={String(value.protection?.software_current_enabled ?? '')} disabled={operationProps.disabled}
          onChange={event => {
            const protection = { ...value.protection }
            if (event.target.value === '') delete protection.software_current_enabled
            else protection.software_current_enabled = event.target.value === 'true'
            changeProtection(protection)
          }}>
          <option value="">{t('load.unchanged')}</option>
          <option value="true">ON</option><option value="false">OFF</option>
        </select>
      </label>
      {protectionLimits.map(field => <NumberField key={field} label={t('load.' + field)}
        value={value.protection?.[field]} limits={caps?.protection.parameters[field]} disabled={operationProps.disabled}
        onChange={number => {
          const protection = { ...value.protection }
          if (number === undefined) delete protection[field]
          else protection[field] = number
          changeProtection(protection)
        }} />)}
    </div>
    <div className="tool-actions">
      <OperationButton command="protection-status" caps={caps} operate={operate} {...operationProps} />
      <OperationButton command="protection-clear" caps={caps} operate={operate} {...operationProps} />
    </div>
    {clearPending && <p role="status">{t('load.operationInProgress', { operation: t('load.protection-clear') })}</p>}
    <Readback title={t('load.protection-status')} mode={operationProps.executionMode}
      errors={[status?.error && t('load.operationFailed', { operation: t('load.protection-status'), error: status.error })]}
      rows={[
        { label: t('load.input-state'), value: status?.value?.input_state },
        { label: t('load.condition'), value: conditionLabel(status?.value?.condition) },
        { label: t('load.conditionRaw'), value: status?.value?.condition.raw },
        { label: t('load.software_current_enabled'), value: setting && (setting.software_current_enabled ? 'ON' : 'OFF') },
        ...protectionLimits.map(field => {
          const unit = caps?.protection.parameters[field].unit
          return { label: t('load.' + field), value: setting && `${setting[field]}${unit ? ' ' + unit : ''}` }
        }),
      ]} />
    {clear && <Readback title={t('load.clearResult')} mode={operationProps.executionMode}
      errors={[clear.error && t('load.operationFailed', { operation: t('load.protection-clear'), error: clear.error })]}
      message={clear.value && t('load.clearCompleted')}
      rows={[
        { label: t('load.input-state'), value: clear.value?.input_state },
        { label: t('load.condition'), value: conditionLabel(clear.value?.condition) },
        { label: t('load.conditionRaw'), value: clear.value?.condition.raw },
      ]} />}
  </>
}

function AuxiliaryFields({ value, caps, onChange, onOperate, ...operationProps }: FieldsProps) {
  const { t } = useI18n()
  const { readbacks, operate } = useReadbacks(onOperate)
  const average = readbacks['average-status']
  const von = readbacks['von-status']
  const averageLimit = caps?.average.count
  const averageHelp = useId()
  return <>
    <div className="load-setup-fields">
      <NumberField label={t('load.average_count')} value={value.average} limits={averageLimit} step={1}
        disabled={operationProps.disabled} placeholder={t('load.unchanged')} description={averageHelp}
        onChange={average => onChange({ ...value, average })} />
    </div>
    <p id={averageHelp} className="tool-setup-hint">
      {t('load.averageHelp')}{' '}
      {averageLimit
        ? (averageLimit.maximum === null
          ? t('load.averageMinimum', { min: averageLimit.minimum })
          : t('load.averageRange', { min: averageLimit.minimum, max: averageLimit.maximum }))
        : t('load.averageRangeUnknown')}
    </p>
    <label className="step-property-checkbox">
      <input type="checkbox" checked={value.von !== undefined} disabled={operationProps.disabled}
        onChange={event => onChange({ ...value, von: event.target.checked ? { voltage: caps?.von.voltage.minimum ?? 0, latch: 'off' } : undefined })} />
      {t('load.applyVon')}
    </label>
    {value.von && <div className="load-setup-fields">
      <NumberField label={t('load.vonVoltage')} value={value.von.voltage} disabled={operationProps.disabled}
        limits={caps && { ...caps.von.voltage, unit: 'V' }}
        onChange={voltage => {
          if (voltage !== undefined && value.von) onChange({ ...value, von: { ...value.von, voltage } })
        }} />
      <label className="step-property-field">
        <span className="step-property-label">{t('load.vonLatch')}</span>
        <select value={value.von.latch} disabled={operationProps.disabled} onChange={event => {
          if (value.von) onChange({ ...value, von: { ...value.von, latch: event.target.value === 'on' ? 'on' : 'off' } })
        }}><option value="off">OFF</option><option value="on">ON</option></select>
      </label>
    </div>}
    <p className="tool-setup-hint">{t('load.vonPrecondition')}</p>
    <div className="tool-actions">
      <OperationButton command="average-status" caps={caps} operate={operate} {...operationProps} />
      <OperationButton command="von-status" caps={caps} operate={operate} {...operationProps} />
    </div>
    <Readback title={t('load.auxiliaryReadback')} mode={operationProps.executionMode}
      errors={[
        average?.error && t('load.operationFailed', { operation: t('load.average-status'), error: average.error }),
        von?.error && t('load.operationFailed', { operation: t('load.von-status'), error: von.error }),
      ]}
      rows={[
        { label: t('load.currentAverage'), value: average?.value?.average_count },
        { label: t('load.vonVoltage'), value: von?.value && `${von.value.threshold_v} V` },
        { label: t('load.vonLatch'), value: von?.value?.latch.toUpperCase() },
      ]} />
  </>
}
