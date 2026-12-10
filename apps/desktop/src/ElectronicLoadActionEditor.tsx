import InputValueEditor from './InputValueEditor'
import { loadArguments, loadParameters, useLoadCapabilities, type LoadMode } from './electronicload'
import type { ExecutionMode } from './executionMode'
import { useI18n } from './i18n/I18nProvider'
import type { ToolInstance } from './toolSetup/types'
import type { BackgroundConfig, ToolActionStep, WorkflowStep } from './workflow'

type Props = {
  step: ToolActionStep
  instances: ToolInstance[]
  earlierSteps: WorkflowStep[]
  backgrounds: BackgroundConfig[]
  earlierVariables: string[]
  stepLabel: (step: WorkflowStep) => string
  executionMode: ExecutionMode
  modelId?: string | null
  executableKey: string
  disabled: boolean
  onChange: (step: ToolActionStep) => void
}

export default function ElectronicLoadActionEditor({ step, instances, earlierSteps, backgrounds, earlierVariables, stepLabel,
  executionMode, modelId, executableKey, disabled, onChange }: Props) {
  const { t } = useI18n()
  const caps = useLoadCapabilities(executionMode, modelId, executableKey)
  if (step.action !== 'set-load') return <p className="step-properties-empty">{t('app.noEditableParameters')}</p>
  const rawMode = step.arguments.mode
  const mode = typeof rawMode === 'string' && Object.hasOwn(loadParameters, rawMode) ? rawMode as LoadMode : 'CC'
  const modeCaps = caps?.caps?.fixed_modes[mode]
  const range = typeof step.arguments.range === 'string' ? step.arguments.range : ''
  const slew = Object.hasOwn(step.arguments, 'rise_slew') || Object.hasOwn(step.bindings ?? {}, 'rise_slew')
  const fields: [string, string | undefined][] = [[loadParameters[mode], modeCaps?.unit]]
  if (mode === 'CR-LED') fields.push(['vdrop', modeCaps?.vdrop?.unit])
  if (mode === 'CC' && slew) fields.push(['rise_slew', modeCaps?.slew?.unit], ['fall_slew', modeCaps?.slew?.unit])

  return <>
    {caps?.error && <p role="alert">{caps.error}</p>}
    <label className="step-property-field">
      <span className="step-property-label">{t('load.mode')}</span>
      <select value={mode} disabled={disabled} onChange={event => {
        const next = event.target.value as LoadMode
        onChange({ ...step, arguments: loadArguments(next), bindings: undefined })
      }}>
        {Object.keys(loadParameters).map(value => <option key={value}>{value}</option>)}
      </select>
    </label>
    {mode !== 'CW' && <label className="step-property-field">
      <span className="step-property-label">{t('load.range')}</span>
      <select value={range} disabled={disabled} onChange={event => onChange({ ...step, arguments: { ...step.arguments, range: event.target.value } })}>
        {(modeCaps?.range_options ?? ['auto', 'low', 'high']).map(option => <option key={option} value={option}>{t('load.range.' + option)}</option>)}
      </select>
    </label>}
    {mode === 'CC' && <label>
      <input type="checkbox" checked={slew} disabled={disabled} onChange={event => {
        const args = { ...step.arguments }
        const bindings = { ...step.bindings }
        for (const name of ['rise_slew', 'fall_slew']) {
          if (event.target.checked) args[name] = null
          else { delete args[name]; delete bindings[name] }
        }
        onChange({ ...step, arguments: args, bindings: Object.keys(bindings).length ? bindings : undefined })
      }} />
      {t('load.pairedSlew')}
    </label>}
    {fields.map(([field, unit]) => <div className="step-property-field" key={field}>
      <span className="step-property-label">{t('load.' + field)} {unit && `(${unit})`}</span>
      <InputValueEditor value={step.bindings?.[field] ?? { source: 'literal', value: typeof step.arguments[field] === 'number' ? step.arguments[field] as number : null }}
        earlierSteps={earlierSteps} earlierVariables={earlierVariables} backgrounds={backgrounds} instances={instances}
        stepLabel={stepLabel} disabled={disabled} allowTimestamp={false} numericCalculation onChange={value => {
          const args = { ...step.arguments }
          const bindings = { ...step.bindings }
          if (value.source === 'literal') { args[field] = value.value; delete bindings[field] }
          else { delete args[field]; bindings[field] = value }
          onChange({ ...step, arguments: args, bindings: Object.keys(bindings).length ? bindings : undefined })
        }} />
    </div>)}
    {modeCaps && <p className="tool-setup-hint">{(modeCaps.limits ? [['', modeCaps.limits] as const] : Object.entries(modeCaps.ranges ?? {}))
      .map(([name, limits]) => `${name ? t('load.range.' + name) + ' ' : ''}${limits.minimum}–${limits.maximum} ${modeCaps.unit}`).join(' · ')}</p>}
    <p className="tool-setup-hint">{t('load.fixedGuards')}</p>
    {mode === 'CR-LED' && <p className="tool-setup-hint">{t('load.ledGuard')}</p>}
  </>
}
