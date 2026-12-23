import { Fragment, useEffect, useState, type ReactNode } from 'react'
import { useI18n } from '../i18n/I18nProvider'
import {
  canUncheckOutputSetting, outputDefaults, outputGroups, outputGroupKeys, selectedOutputKeys, useWavegenCapabilities,
  type OutputGroup,
  type WavegenSetup, type WavegenTarget,
} from '../wavegen'
import type { SetupWarningProps } from './types'

function outputAlertState(args: Record<string, unknown>, bound?: Record<string, unknown>) {
  const selected = (key: string) => selectedOutputKeys(args, bound).includes(key)
  // A blank input remains selected (null is stored), but does not complete the range.
  const hasBoundValue = (key: string) => bound?.[key] != null || (args[key] != null && args[key] !== '')
  const complete = hasBoundValue('voltage_limit_low') && hasBoundValue('voltage_limit_high')
  const rangeSelected = selected('voltage_limit_low') || selected('voltage_limit_high')
  return {
    bounds: (rangeSelected || args.voltage_limits_enabled === true) && !complete,
    limitState: selected('load') && complete && !selected('voltage_limits_enabled'),
  }
}

function OutputAlerts({ args, bound, prefix = '' }: {
  args: Record<string, unknown>; bound?: Record<string, unknown>; prefix?: string
}) {
  const { t } = useI18n()
  const alerts = outputAlertState(args, bound)
  return <>
    {alerts.bounds && <p role="alert">{prefix}{t('wave.bounds')}</p>}
    {alerts.limitState && <p role="alert">{prefix}{t('wave.limitState')}</p>}
  </>
}

type OutputProps = {
  args: Record<string, unknown>
  disabled: boolean
  bound?: Record<string, unknown>
  channel?: number
  keepOne?: boolean
  numeric?: (key: string, label: string, value: unknown, disabled: boolean, highZ?: boolean) => ReactNode
  edit: (values: Record<string, unknown>, clear?: string[], group?: OutputGroup) => void
}

const groupLabel: Record<OutputGroup, string> = {
  load: 'loadGroup', polarity: 'outputPolarity', voltageRange: 'voltageRange',
  voltageLimits: 'voltageLimits', autorange: 'autorange',
}

// Setup and Steps share one form; each caller owns its own update transaction.
export function OutputFields({ args, bound, numeric, disabled, channel, keepOne = false, edit }: OutputProps) {
  const { t } = useI18n()
  const keys = selectedOutputKeys(args, bound)
  const selected = (group: OutputGroup) => outputGroupKeys(group).some(key => keys.includes(key))
  const fieldDisabled = (group: OutputGroup) => disabled || !selected(group)
  const label = (name: string) => channel === undefined ? name : t('wave.channelSetting', { value1: channel, value2: name })
  const fieldLabel = (key: string) => t('wave.' + key)
  const change = (key: string, value: unknown, group: OutputGroup) => {
    if (!fieldDisabled(group)) edit({ [key]: value })
  }
  const highZ = args.load === 'high-z' && !Object.hasOwn(bound ?? {}, 'load')
  const field = (name: string, control: ReactNode) =>
    <label className="step-property-field wavegen-output-field">
      <span className="step-property-label">{name}</span>{control}
    </label>
  function menu(key: string, group: OutputGroup, title: string, choices: string[]) {
    return field(title, <select aria-label={label(title)} disabled={fieldDisabled(group)}
      value={String(keys.includes(key) ? args[key] : outputDefaults[key])}
      onChange={e => change(key, key === 'polarity' ? e.target.value : e.target.value === 'true', group)}>
      {choices.map(option => <option key={option} value={option}>
        {t('wave.' + (key === 'polarity' ? option : option === 'true' ? 'enabled' : 'disabled'))}
      </option>)}
    </select>)
  }
  function number(key: string, group: OutputGroup, title: string) {
    // A selected legacy partial range must display its missing side blank,
    // not a default that the user might mistake for a stored parameter.
    const value = selected(group) ? args[key] : outputDefaults[key]
    const inactiveLoad = key === 'load' && highZ
    if (numeric) return numeric(key, label(title), inactiveLoad ? undefined : value, fieldDisabled(group) || inactiveLoad, inactiveLoad)
    if (inactiveLoad)
      return field(title, <input type="number" aria-label={label(title)} disabled value="" placeholder="—" />)
    // Passing numbers as numbers lets React retain native decimal editing prefixes
    // such as -0 and 50.0, rather than overwriting them with their canonical strings.
    return field(title, <input type="number" aria-label={label(title)} step="any"
      disabled={fieldDisabled(group)} value={typeof value === 'number' ? value : String(value ?? '')}
      min={key === 'load' ? 1 : undefined} max={key === 'load' ? 10000 : undefined}
      onChange={e => change(key, e.target.value === '' ? null : e.target.valueAsNumber, group)} />)
  }
  return <div className="wavegen-output-form">
    <div className="wavegen-output-heading">{t('wave.selectOutputSettings')}</div>
    <div className="wavegen-output-choices" role="group" aria-label={label(t('wave.selectOutputSettings'))}>
      {(Object.keys(outputGroups) as OutputGroup[]).map(group => {
        const name = fieldLabel(groupLabel[group])
        const checked = selected(group)
        const locked = disabled || (checked && keepOne && !canUncheckOutputSetting(args, bound, group))
        return <label key={group} className="wavegen-output-choice">
          <input type="checkbox" disabled={locked} checked={checked}
            aria-label={channel === undefined ? name : t('wave.applyChannelSetting', { value1: channel, value2: name })}
            onChange={e => {
              if (locked) return
              const fields = outputGroupKeys(group)
              if (e.target.checked) edit(Object.fromEntries(fields.map(key => [key, outputDefaults[key]])))
              else edit({}, [...fields], group)
            }} />
          <span>{name}</span>
        </label>
      })}
    </div>
    <p className="tool-setup-hint wavegen-output-hint">{t('wave.checkedOnly')}</p>
    <div className="wavegen-output-grid">
      {field(t('wave.loadType'), <select aria-label={label(t('wave.loadType'))} disabled={fieldDisabled('load')}
        value={highZ ? 'high-z' : 'resistance'}
        onChange={e => change('load', e.target.value === 'high-z' ? 'high-z' : 50, 'load')}>
        <option value="resistance">{t('wave.resistance')}</option>
        <option value="high-z">{t('wave.high-z')}</option>
      </select>)}
      {number('load', 'load', t('wave.resistance') + ' (Ω)')}
      {menu('polarity', 'polarity', t('wave.outputPolarity'), ['normal', 'inverted'])}
      {menu('autorange_enabled', 'autorange', t('wave.autorange'), ['true', 'false'])}
    </div>
    <div className="wavegen-output-heading">{t('wave.voltageSettings')}</div>
    <div className="wavegen-output-grid">
      {number('voltage_limit_low', 'voltageRange', fieldLabel('voltage_limit_low') + ' (V)')}
      {number('voltage_limit_high', 'voltageRange', fieldLabel('voltage_limit_high') + ' (V)')}
      {menu('voltage_limits_enabled', 'voltageLimits', t('wave.voltageLimits'), ['true', 'false'])}
    </div>
    {keepOne && <OutputAlerts args={args} bound={bound} />}
  </div>
}

export default function WavegenSetupFields({ value, disabled, onChange, onWarningChange, ...target }: WavegenTarget & {
  value: WavegenSetup; disabled: boolean; onChange: (next: WavegenSetup) => void
} & SetupWarningProps) {
  const { t } = useI18n()
  const [expanded, setExpanded] = useState(false)
  const query = useWavegenCapabilities(target)
  const channels = value.output?.channels ?? []
  const count = query?.caps?.capabilities.channel_count
  const rows = [1, 2].flatMap(channel => {
    const existing = channels.find(item => item.channel === channel)
    const unsupported = count === 1 && channel === 2
    return (!count || unsupported) && !existing ? [] : [{ channel, existing, unsupported }]
  })
  const hasWarning = Boolean(query?.error)
    || rows.some(row => row.unsupported)
    || channels.some(channel => {
      const alerts = outputAlertState(channel)
      return alerts.bounds || alerts.limitState
    })
  useEffect(() => { onWarningChange?.(hasWarning) }, [hasWarning, onWarningChange])
  const update = (channel: number, existing: (Record<string, unknown> & { channel: number }) | undefined,
    values: Record<string, unknown>, clear: string[] = []) => {
    if (disabled || !count) return
    const next = channels.filter(item => item.channel !== channel)
    const updated: Record<string, unknown> & { channel: number } = { ...existing, ...values, channel }
    for (const key of clear) delete updated[key]
    if (Object.keys(updated).length > 1) next.push(updated)
    onChange(next.length ? { output: { channels: next.sort((a, b) => a.channel - b.channel) } } : {})
  }
  return <div className="powers-protection-fields">
    <h4 className="powers-section-heading">
      <button type="button" className="action-button tool-setup-toggle" aria-expanded={expanded}
        aria-label={t('wave.outputSetupToggle', { value1: expanded ? t('toolSetupEditor.collapse') : t('toolSetupEditor.expand') })}
        onClick={() => setExpanded(!expanded)}>
        {expanded ? '−' : '+'}
      </button>{t('wave.outputSetup')}</h4>
    {query?.error && <p role="alert">{query.error}</p>}
    {rows.map(({ channel, existing, unsupported }) => <Fragment key={channel}>
      {unsupported && <p role="alert" className="tool-setup-hint">CH{channel}: {t('wave.unsupported')}</p>}
      <OutputAlerts args={existing ?? { channel }} prefix={`CH${channel}: `} />
    </Fragment>)}
    <div hidden={!expanded}>
      <p className="tool-setup-hint">{t('wave.optional')}</p>
      {!count && !query?.error && <p className="tool-setup-hint">{t('wave.unavailable')}</p>}
      {rows.map(({ channel, existing }) => <section className="wavegen-output-channel" key={channel}
        aria-label={'CH' + channel}>
        <h5>CH{channel}</h5>
        <OutputFields args={existing ?? { channel }} channel={channel} disabled={disabled || !count}
          edit={(values, clear) => update(channel, existing, values, clear)} />
      </section>)}
    </div>
  </div>
}
