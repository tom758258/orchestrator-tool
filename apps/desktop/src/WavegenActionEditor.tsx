import InputValueEditor, { ProcessOperandEditor } from './InputValueEditor'
import type { InputValueWire } from './inputValue'
import { useI18n } from './i18n/I18nProvider'
import { OutputFields } from './toolSetup/WavegenSetupFields'
import type { ToolInstance } from './toolSetup/types'
import { canUncheckOutputSetting, type OutputGroup, triggerDefaults, useWavegenCapabilities, waveformDefaults, waveforms, waveModes, type WavegenTarget } from './wavegen'
import type { BackgroundConfig, ToolActionStep, WorkflowStep } from './workflow'

type Props = WavegenTarget & {
  step: ToolActionStep
  instances: ToolInstance[]
  earlierSteps: WorkflowStep[]
  backgrounds: BackgroundConfig[]
  earlierVariables: string[]
  stepLabel: (step: WorkflowStep) => string
  disabled: boolean
  onChange: (step: ToolActionStep) => void
}

export default function WavegenActionEditor({ step, onChange, executionMode, modelId, executableKey, ...refs }: Props) {
  const { t } = useI18n()
  const query = useWavegenCapabilities({ executionMode, modelId, executableKey })
  const count = query?.caps?.capabilities.channel_count
  const meta = query?.caps?.settings_metadata
  const { action, bindings } = step
  const args = step.arguments ?? {}
  const { disabled } = refs
  const wave = String(args.waveform ?? 'sine')
  const mode = String(args.advanced_mode ?? 'cw')
  const trigger = String(args.trigger_source ?? 'immediate')
  const has = (key: string) => Object.hasOwn(args, key) || Object.hasOwn(bindings ?? {}, key)

  function edit(values: Record<string, unknown>, clear: string[] = [], binding?: [string, InputValueWire]) {
    const next = { ...args, ...values }
    const bound = { ...bindings }
    for (const key of clear) delete next[key]
    for (const key of [...Object.keys(values), ...clear]) delete bound[key]
    if (binding) bound[binding[0]] = binding[1]
    onChange({ ...step, arguments: next, bindings: Object.keys(bound).length ? bound : undefined })
  }
  const set = (key: string, value?: unknown) => {
    if (value === undefined) edit({}, [key])
    else edit({ [key]: value })
  }
  function editOutput(values: Record<string, unknown>, clear: string[] = [], group?: OutputGroup) {
    if (disabled || (group && !canUncheckOutputSetting(args, bindings, group))) return
    edit(values, clear)
  }
  function outputNumeric(key: string, label: string, value: unknown, locked: boolean, highZ = false) {
    const source: InputValueWire = (highZ ? undefined : bindings?.[key]) ?? { source: 'literal', value: value === '50' ? 50 : value }
    const literalValue = source.source === 'literal' ? source.value : undefined
    // Retain native number editing prefixes, just like the Setup output fields.
    const literal = <label className="step-property-field wavegen-output-field">
      <span className="step-property-label">{label}</span>
      <input type="number" step="any" disabled={locked} placeholder={highZ ? '—' : undefined}
        min={key === 'load' ? 1 : undefined} max={key === 'load' ? 10000 : undefined} value={typeof literalValue === 'number' ? literalValue : String(literalValue ?? '')}
        onChange={event => {
          if (!locked) set(key, event.target.value === '' ? null : event.target.valueAsNumber)
        }} />
    </label>
    return <div className="wavegen-output-numeric">
      <InputValueEditor {...refs} disabled={locked} allowTimestamp={false} numericCalculation literalLabel={label}
        sourceLabel={t('inputValueEditor.namedSource', { label })} literalEditor={literal}
        value={source} onChange={input => { if (!locked) bind(key, input) }} />
    </div>
  }
  function bind(key: string, input: InputValueWire) {
    if (input.source === 'literal') set(key, input.value)
    else edit({}, [key], [key, input])
  }
  function select(key: string, options: (number | string)[], change = (value: string | number) => set(key, value), fallback = options[0]) {
    // A malformed old Set Output step may lack arguments entirely.
    // Do not display a phantom CH1 that cannot be explicitly selected.
    const missingChannel = action === 'set-output' && key === 'channel' && args.channel == null
    const selected = missingChannel ? '' : args[key] ?? fallback
    if (!count) options = missingChannel ? [] : [selected as string | number]
    const unsupported = !missingChannel && !options.includes(selected as string | number)
    return <label className="step-property-field" key={key}>
      <span className="step-property-label">{t('wave.' + key)}</span>
      <select value={String(selected)} disabled={disabled || !count}
        onChange={e => {
          const value = options.find(option => String(option) === e.target.value)
          if (value !== undefined && count) change(value)
        }}>
        {missingChannel && <option value="" disabled>{t('wave.selectChannel')}</option>}
        {unsupported && <option disabled>{String(selected)}</option>}
        {options.map(value => <option key={value} value={value}>{typeof value === 'number' ? 'CH' + value
          : value.startsWith('PN') ? value : t('wave.' + value)}</option>)}
      </select>
      {unsupported && <span role="alert">{t('wave.unsupported')}</span>}
    </label>
  }
  function numeric(key: string, fallback?: unknown) {
    const unit = key === 'load' ? 'Ω' : meta?.parameter_units[key]
    const label = t('wave.' + key) + (unit ? ' (' + unit + ')' : '')
    const value = Object.hasOwn(args, key) ? args[key] : fallback
    return <div className="step-property-field" key={key}>
      <span className="step-property-label">{label}</span>
      <InputValueEditor {...refs} allowTimestamp={false} numericCalculation literalLabel={label}
        value={bindings?.[key] ?? { source: 'literal', value: value === '50' ? 50 : value }}
        onChange={input => bind(key, input)} />
    </div>
  }
  function list() {
    const key = 'frequencies_hz'
    const values = Array.isArray(args[key]) ? args[key] : []
    const source = bindings?.[key]
    const label = t('wave.frequencies_hz') + ' (Hz)'
    return <ProcessOperandEditor key={key} {...refs} label={label} literalDefault={0} help={t('wave.listHelp')}
      value={source?.source === 'variable' || source?.source === 'step-output' ? source : { source: 'literal', value: values }}
      onChange={input => input.source === 'literal' ? set(key, [100, 500, 1000]) : bind(key, input)}
      literalEditor={<>
        {values.map((value, i) => <div key={i}>
          <input type="number" aria-label={label + ' ' + (i + 1)} step="any" disabled={disabled} value={value ?? ''}
            onChange={e => set(key, values.map((v, j) => i === j ? e.target.value === '' ? null : e.target.valueAsNumber : v))} />
          <button type="button" className="action-button" disabled={disabled || values.length <= 1}
            onClick={() => set(key, values.filter((_, j) => i !== j))}>{t('wave.removePoint')}</button>
        </div>)}
        <button type="button" className="action-button" disabled={disabled || values.length >= 128}
          onClick={() => set(key, [...values, 1000])}>{t('wave.addPoint')}</button>
      </>} />
  }

  const channels = count === 1 ? [1] : [1, 2]
  const channel = (allowAll = false) => select('channel', allowAll && count === 2 ? [...channels, 'all'] : channels)
  const polarity = meta?.parameter_choices.polarity ?? ['normal', 'inverted']
  function waveform() {
    const supported = meta?.advanced_modes_by_waveform[wave]
    const modes = waveModes(wave, supported)
    const levels = has('high_level_v') || has('low_level_v')
    const split = has('leading_edge_s') || has('trailing_edge_s')
    function fields(carrier: string, advanced: string, source: string) {
      const defaults = waveformDefaults(carrier, advanced, args.channel)
      if ('trigger_source' in defaults) {
        delete defaults.period_s
        delete defaults.dwell_s
        Object.assign(defaults, triggerDefaults(advanced, source))
      }
      if (levels && carrier !== 'dc') {
        delete defaults.amplitude_vpp
        delete defaults.offset_v
        Object.assign(defaults, { high_level_v: 0.5, low_level_v: -0.5 })
      }
      if (split && carrier === 'pulse') {
        delete defaults.edge_time_s
        Object.assign(defaults, { leading_edge_s: 1e-8, trailing_edge_s: 1e-8 })
      }
      if (['counted', 'sweep'].includes(advanced) && has('trigger_delay_s')) defaults.trigger_delay_s = 0
      return defaults
    }
    function switchMode(carrier: string, advanced: string, source: string) {
      const next = fields(carrier, advanced, source)
      const removed = [...Object.keys(args), ...Object.keys(bindings ?? {})].filter(key => !(key in next))
      for (const key of Object.keys(next)) {
        if (!['waveform', 'advanced_mode', 'trigger_source'].includes(key) && has(key)) delete next[key]
      }
      edit(next, removed)
    }
    const defaults = fields(wave, mode, trigger)
    const triggerKey = mode === 'counted' ? 'counted_burst' : mode.replace('-', '_')
    const choices: Record<string, string[]> = {
      pattern: meta?.parameter_choices.prbs_pattern ?? ['PN7', 'PN9', 'PN11', 'PN15', 'PN20', 'PN23'],
      shape: meta?.modulation_shapes ?? ['sine', 'square', 'up-ramp', 'triangle', 'down-ramp'],
      am_type: supported && !supported.includes('am-dssc') ? ['normal'] : ['normal', 'dssc'],
      spacing: ['linear', 'logarithmic'], polarity, trigger_slope: ['positive', 'negative'],
      trigger_source: meta?.trigger_sources[triggerKey] ?? (mode === 'list-sweep'
        ? ['immediate', 'bus'] : ['immediate', 'bus', 'timer', 'external']),
    }
    return <>
      {channel()}
      {select('waveform', waveforms.filter(w => !meta || meta.waveforms.includes(w)), value => switchMode(String(value), 'cw', 'immediate'))}
      {select('advanced_mode', modes, value => switchMode(wave, String(value), 'immediate'))}
      {select('load', meta?.parameter_choices.waveform_load ?? ['50', 'high-z'])}
      <p className="tool-setup-hint">{t('wave.loadHelp')}</p>
      {meta && 'frequency_hz' in meta.limits && ('frequency_hz' in defaults || mode.includes('sweep')) &&
        <p className="tool-setup-hint">{t('wave.frequency_hz')} {meta.limits.frequency_hz[0]}–{['ramp', 'triangle'].includes(wave)
          ? meta.limits.ramp_triangle_max_frequency_hz : meta.limits.frequency_hz[1]} Hz</p>}
      {wave !== 'dc' && <label><input type="checkbox" checked={levels} disabled={disabled}
        onChange={e => e.target.checked ? edit({ high_level_v: 0.5, low_level_v: -0.5 }, ['amplitude_vpp', 'offset_v'])
          : edit({ amplitude_vpp: 1, offset_v: 0 }, ['high_level_v', 'low_level_v'])} /> {t('wave.levels')}</label>}
      {wave === 'pulse' && <label><input type="checkbox" checked={split} disabled={disabled}
        onChange={e => e.target.checked ? edit({ leading_edge_s: 1e-8, trailing_edge_s: 1e-8 }, ['edge_time_s'])
          : edit({ edge_time_s: 1e-8 }, ['leading_edge_s', 'trailing_edge_s'])} /> {t('wave.splitEdges')}</label>}
      {Object.entries(defaults).map(([key, value]) => {
        if (['channel', 'waveform', 'advanced_mode', 'load', 'trigger_delay_s'].includes(key)) return null
        if (key === 'frequencies_hz') return list()
        if (key === 'trigger_source') return select(key, choices[key], source => switchMode(wave, mode, String(source)))
        return choices[key] ? select(key, choices[key]) : numeric(key, value)
      })}
      {['counted', 'sweep'].includes(mode) && <>
        <label><input type="checkbox" checked={has('trigger_delay_s')} disabled={disabled}
          onChange={e => set('trigger_delay_s', e.target.checked ? 0 : undefined)} /> {t('wave.trigger_delay_s')}</label>
        {has('trigger_delay_s') && numeric('trigger_delay_s')}
      </>}
      {mode !== 'cw' && <p className="tool-setup-hint">{t('wave.verified')}</p>}
    </>
  }

  return <>
    {query?.error && <p role="alert">{query.error}</p>}
    {!count && !query?.error && <p className="tool-setup-hint">{t('wave.unavailable')}</p>}
    {action === 'set-waveform' ? waveform()
      : action === 'set-output' ? <>{channel()}<OutputFields args={args} bound={bindings} numeric={outputNumeric} disabled={disabled} keepOne edit={editOutput} /></>
      : action === 'set-sync' ? <>{select('source_channel', channels)}{select('mode', meta?.parameter_choices.sync_mode ?? ['normal', 'carrier'])}{select('polarity', polarity)}</>
      : action === 'readback' ? <>
          {select('kind', ['waveform', 'output', 'advanced', 'sync'], kind => kind === 'sync'
            ? edit({ kind }, ['channel']) : edit({ kind, channel: args.channel ?? 1 }))}
          {args.kind !== 'sync' && channel()}
        </>
      : ['status', 'output-on', 'output-off'].includes(action) ? channel(true)
      : <p className="step-properties-empty">{t('app.noEditableParameters')}</p>}
  </>
}
