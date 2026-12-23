import { Fragment, useEffect, useState, type ReactNode } from 'react'
import { useI18n } from '../i18n/I18nProvider'
import {
  canUncheckOutputSetting, outputDefaults, selectedOutputKeys, useWavegenCapabilities,
  type WavegenSetup, type WavegenTarget,
} from '../wavegen'
import type { SetupWarningProps } from './types'

const unit = (key: string) => key === 'load' ? 'Ω' : key.startsWith('voltage_limit_') ? 'V' : undefined

function outputAlertState(args: Record<string, unknown>, bound?: Record<string, unknown>) {
  const selected = (key: string) => selectedOutputKeys(args, bound).includes(key)
  return {
    bounds: selected('voltage_limit_low') !== selected('voltage_limit_high')
      || (args.voltage_limits_enabled === true && !selected('voltage_limit_low')),
    limitState: selected('load') && selected('voltage_limit_low')
      && selected('voltage_limit_high') && !selected('voltage_limits_enabled'),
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
  numeric?: (key: string) => ReactNode
  change: (key: string, value?: unknown) => void
}

// Step presentation, aligned with Powers Set Output: the checkbox stays
// visible, the editor appears only while checked, and the last selected
// setting cannot be unchecked.
export function OutputFields({ args, bound, numeric, disabled, change }: OutputProps) {
  const { t } = useI18n()
  const selected = (key: string) => selectedOutputKeys(args, bound).includes(key)
  return <>
    {Object.entries(outputDefaults).map(([key, initial]) => <div key={key} className="step-properties-fields">
      <label className="step-property-field step-property-checkbox">
        <input type="checkbox" disabled={disabled || (selected(key) && !canUncheckOutputSetting(args, bound, key))}
          checked={selected(key)}
          onChange={e => {
            if (!e.target.checked && !canUncheckOutputSetting(args, bound, key)) return
            change(key, e.target.checked ? initial : undefined)
          }} />
        <span className="step-property-label">{t('wave.' + key)}</span>
      </label>
      {selected(key) && (key === 'polarity' || typeof initial === 'boolean'
        ? <label className="step-property-field">
            <span className="step-property-label">{t('wave.' + key)}</span>
            <select aria-label={t('wave.' + key)} disabled={disabled} value={String(args[key])}
              onChange={e => change(key, key === 'polarity' ? e.target.value : e.target.value === 'true')}>
              {(key === 'polarity' ? ['normal', 'inverted'] : ['true', 'false']).map(value =>
                <option key={value} value={value}>{t('wave.' + value)}</option>)}
            </select>
          </label>
        : key === 'load' ? <>
            <label className="step-property-field step-property-checkbox">
              <input type="checkbox" disabled={disabled} checked={args.load === 'high-z'}
                onChange={e => change(key, e.target.checked ? 'high-z' : 50)} />
              <span className="step-property-label">High-Z</span>
            </label>
            {args.load !== 'high-z' && numeric?.(key)}
          </> : numeric?.(key))}
    </div>)}
    <OutputAlerts args={args} bound={bound} />
  </>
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
    key: string, setting?: unknown) => {
    const next = channels.filter(item => item.channel !== channel)
    const updated: Record<string, unknown> & { channel: number } = { ...existing, channel }
    if (setting === undefined) delete updated[key]
    else updated[key] = setting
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
      {rows.length > 0 && <div className="powers-table-scroll">
        <table className="powers-protection-table wavegen-output-table">
          <thead><tr>
            <th scope="col">{t('wave.channel')}</th>
            {Object.keys(outputDefaults).map(key => <th key={key} scope="col">
              {t('wave.' + key)}{unit(key) ? ` (${unit(key)})` : ''}
            </th>)}
          </tr></thead>
          <tbody>{rows.map(({ channel, existing }) => {
            const args: Record<string, unknown> = existing ?? { channel }
            const applyDisabled = disabled || !count
            return <tr key={channel}>
              <th scope="row">CH{channel}</th>
              {Object.entries(outputDefaults).map(([key, initial]) => {
                const checked = Object.hasOwn(args, key)
                const editorDisabled = applyDisabled || !checked
                const label = t('wave.channelSetting', { value1: channel, value2: t('wave.' + key) })
                  + (unit(key) ? ` (${unit(key)})` : '')
                const editor = key === 'polarity' || typeof initial === 'boolean'
                  ? <select aria-label={label} disabled={editorDisabled}
                      value={String(checked ? args[key] : initial)}
                      onChange={e => update(channel, existing, key,
                        key === 'polarity' ? e.target.value : e.target.value === 'true')}>
                      {(key === 'polarity' ? ['normal', 'inverted'] : ['true', 'false']).map(option =>
                        <option key={option} value={option}>{t('wave.' + option)}</option>)}
                    </select>
                  : key === 'load' ? <span className="wavegen-output-load">
                      <label className="wavegen-output-highz">
                        <input type="checkbox" disabled={editorDisabled} checked={args.load === 'high-z'}
                          aria-label={t('wave.channelSetting', { value1: channel, value2: 'High-Z' })}
                          onChange={e => update(channel, existing, key, e.target.checked ? 'high-z' : 50)} />
                        High-Z
                      </label>
                      <input type="number" step="any" aria-label={label}
                        disabled={editorDisabled || args.load === 'high-z'}
                        value={String(checked && args.load !== 'high-z' ? args.load ?? '' : 50)}
                        onChange={e => update(channel, existing, key,
                          e.target.value === '' ? null : e.target.valueAsNumber)} />
                    </span>
                  : <input type="number" step="any" aria-label={label} disabled={editorDisabled}
                      value={String(checked ? args[key] ?? '' : initial)}
                      onChange={e => update(channel, existing, key,
                        e.target.value === '' ? null : e.target.valueAsNumber)} />
                return <td key={key}><span className="wavegen-output-cell">
                  <input type="checkbox" disabled={applyDisabled} checked={checked}
                    aria-label={t('wave.applyChannelSetting', { value1: channel, value2: t('wave.' + key) })}
                    onChange={e => update(channel, existing, key, e.target.checked ? initial : undefined)} />
                  <span className="wavegen-output-editor">{editor}</span>
                </span></td>
              })}
            </tr>
          })}</tbody>
        </table>
      </div>}
    </div>
  </div>
}
