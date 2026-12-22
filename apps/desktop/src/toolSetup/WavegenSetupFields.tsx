import type { ReactNode } from 'react'
import { useI18n } from '../i18n/I18nProvider'
import { outputDefaults, useWavegenCapabilities, type WavegenSetup, type WavegenTarget } from '../wavegen'

type OutputProps = {
  args: Record<string, unknown>
  disabled: boolean
  bound?: Record<string, unknown>
  numeric?: (key: string) => ReactNode
  change: (key: string, value?: unknown) => void
}

export function OutputFields({ args, bound, numeric, disabled, change }: OutputProps) {
  const { t } = useI18n()
  const selected = (key: string) => Object.hasOwn(args, key) || Object.hasOwn(bound ?? {}, key)
  const input = (key: string) => numeric ? numeric(key) : <label className="step-property-field">
    <span className="step-property-label">{t('wave.' + key)} ({key === 'load' ? 'Ω' : 'V'})</span>
    <input type="number" step="any" disabled={disabled} value={String(args[key] ?? '')}
      onChange={e => change(key, e.target.value === '' ? null : e.target.valueAsNumber)} />
  </label>
  return <>
    {Object.entries(outputDefaults).map(([key, initial]) => <div key={key} className="step-property-field">
      <label><input type="checkbox" disabled={disabled} checked={selected(key)}
        onChange={e => change(key, e.target.checked ? initial : undefined)} /> {t('wave.' + key)}</label>
      {selected(key) && (key === 'polarity' || typeof initial === 'boolean'
        ? <select aria-label={t('wave.' + key)} disabled={disabled} value={String(args[key])}
            onChange={e => change(key, key === 'polarity' ? e.target.value : e.target.value === 'true')}>
            {(key === 'polarity' ? ['normal', 'inverted'] : ['true', 'false']).map(value =>
              <option key={value} value={value}>{t('wave.' + value)}</option>)}
          </select>
        : key === 'load' ? <>
            <label><input type="checkbox" disabled={disabled} checked={args.load === 'high-z'}
              onChange={e => change(key, e.target.checked ? 'high-z' : 50)} /> High-Z</label>
            {args.load !== 'high-z' && input(key)}
          </> : input(key))}
    </div>)}
    {(selected('voltage_limit_low') !== selected('voltage_limit_high') ||
      (args.voltage_limits_enabled === true && !selected('voltage_limit_low'))) &&
      <p role="alert">{t('wave.bounds')}</p>}
    {selected('load') && selected('voltage_limit_low') && selected('voltage_limit_high') && !selected('voltage_limits_enabled') &&
      <p role="alert">{t('wave.limitState')}</p>}
  </>
}

export default function WavegenSetupFields({ value, disabled, onChange, ...target }: WavegenTarget & {
  value: WavegenSetup; disabled: boolean; onChange: (next: WavegenSetup) => void
}) {
  const { t } = useI18n()
  const query = useWavegenCapabilities(target)
  const channels = value.output?.channels ?? []
  const count = query?.caps?.capabilities.channel_count
  return <>
    <h4>{t('wave.outputSetup')}</h4>
    <p className="tool-setup-hint">{t('wave.optional')}</p>
    {query?.error && <p role="alert">{query.error}</p>}
    {!count && !query?.error && <p className="tool-setup-hint">{t('wave.unavailable')}</p>}
    {[1, 2].map(channel => {
      const existing = channels.find(item => item.channel === channel)
      const unsupported = count === 1 && channel === 2
      if ((!count || unsupported) && !existing) return null
      return <fieldset key={channel}><legend>CH{channel}</legend>
        {unsupported && <p role="alert">{t('wave.unsupported')}</p>}
        <OutputFields args={existing ?? { channel }} disabled={disabled || !count} change={(key, setting) => {
          const next = channels.filter(item => item.channel !== channel)
          const updated: Record<string, unknown> & { channel: number } = { ...existing, channel }
          if (setting === undefined) delete updated[key]
          else updated[key] = setting
          if (Object.keys(updated).length > 1) next.push(updated)
          onChange(next.length ? { output: { channels: next.sort((a, b) => a.channel - b.channel) } } : {})
        }} />
      </fieldset>
    })}
  </>
}
