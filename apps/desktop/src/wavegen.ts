import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'
import { useI18n } from './i18n/I18nProvider'
import type { ExecutionMode } from './executionMode'

export const WAVE_ACTIONS = ['set-waveform', 'set-output', 'output-on', 'output-off', 'status', 'readback',
  'set-sync', 'sync-on', 'sync-off', 'trigger', 'phase-sync'] as const
export type WaveAction = typeof WAVE_ACTIONS[number]
export type WavegenSetup = { output?: { channels: (Record<string, unknown> & { channel: number })[] } }
export type WavegenTarget = { executionMode: ExecutionMode; modelId?: string | null; executableKey: string }
export const waveforms = ['sine', 'square', 'ramp', 'triangle', 'pulse', 'dc', 'noise', 'prbs']
export const outputDefaults: Record<string, number | boolean | string> = {
  load: 50, polarity: 'normal', voltage_limit_low: -5, voltage_limit_high: 5,
  voltage_limits_enabled: false, autorange_enabled: true,
}
export const outputGroups = {
  load: ['load'],
  polarity: ['polarity'],
  voltageRange: ['voltage_limit_low', 'voltage_limit_high'],
  voltageLimits: ['voltage_limits_enabled'],
  autorange: ['autorange_enabled'],
} as const
export type OutputGroup = keyof typeof outputGroups
const outputKeys = Object.keys(outputDefaults)

export function outputGroupKeys(group: OutputGroup): readonly string[] {
  return outputGroups[group]
}

// A setting counts as selected when its key exists in arguments or bindings,
// whatever the value (0, false, 'high-z' and binding-only all count).
export function selectedOutputKeys(args: Record<string, unknown>, bound?: Record<string, unknown>): string[] {
  return outputKeys.filter(key => Object.hasOwn(args, key) || Object.hasOwn(bound ?? {}, key))
}

export function canUncheckOutputSetting(
  args: Record<string, unknown>, bound: Record<string, unknown> | undefined, group: OutputGroup,
): boolean {
  const selected = selectedOutputKeys(args, bound)
  const groups = (Object.keys(outputGroups) as OutputGroup[]).filter(g =>
    outputGroupKeys(g).some(key => selected.includes(key)))
  return !groups.includes(group) || groups.length > 1
}
type Capabilities = {
  capabilities: { channel_count: number }
  settings_metadata: {
    waveforms: string[]
    advanced_modes_by_waveform: Record<string, string[]>
    modulation_shapes: string[]
    parameter_units: Record<string, string>
    parameter_choices: Record<string, string[]>
    trigger_sources: Record<string, string[]>
    limits: { frequency_hz: number[]; ramp_triangle_max_frequency_hz: number }
  }
}

export function useWavegenCapabilities({ executionMode, modelId, executableKey }: WavegenTarget) {
  const { t } = useI18n()
  const model = modelId ?? null
  const key = JSON.stringify([executionMode, model, executableKey])
  const [query, setQuery] = useState<{ key: string; caps?: Capabilities; error?: string; invalid?: boolean }>()
  useEffect(() => {
    if (executionMode === 'live' && !model) return
    let current = true
    void Promise.resolve(invoke<Capabilities>('get_wavegen_capabilities', { executionMode, modelId: model })).then(
      caps => {
        if (!current) return
        const meta = caps?.settings_metadata
        const menus = meta && [meta.waveforms, meta.modulation_shapes,
          ...Object.values(meta.advanced_modes_by_waveform ?? {}), ...Object.values(meta.trigger_sources ?? {}),
          ...['waveform_load', 'polarity', 'prbs_pattern', 'sync_mode'].map(k => meta.parameter_choices?.[k])]
        const invalid = ![1, 2].includes(caps?.capabilities?.channel_count)
          || (meta !== undefined && (!meta?.waveforms || !meta.parameter_choices || !meta.advanced_modes_by_waveform
            || !meta.trigger_sources || !meta.parameter_units || !meta.limits))
          || menus?.some(items => items !== undefined &&
            (!Array.isArray(items) || items.some(item => typeof item !== 'string' || !item.trim())))
        setQuery(invalid ? { key, invalid } : { key, caps })
      },
      error => { if (current) setQuery({ key, error: String(error) }) },
    )
    return () => { current = false }
  }, [executionMode, model, key])
  if (query?.key !== key) return undefined
  return query.invalid ? { ...query, error: t('wave.invalidCapabilities') } : query
}

export function waveModes(wave: string, supported?: string[]) {
  const modes = ['cw']
  if (['sine', 'square', 'ramp', 'triangle'].includes(wave))
    modes.push('am', 'fm', 'pm', 'fsk', 'bpsk', 'sum', 'counted', 'gated', 'sweep', 'list-sweep')
  if (wave === 'pulse') modes.push('am', 'pwm', 'sum', 'counted', 'gated')
  if (wave === 'prbs') modes.push('counted', 'gated')
  return modes.filter(mode => mode === 'cw' || !supported || supported.includes(['counted', 'gated'].includes(mode) ? 'burst' : mode))
}

export function triggerDefaults(mode: string, trigger_source: string) {
  const fields: Record<string, unknown> = { trigger_source }
  if (trigger_source === 'timer') fields.trigger_timer_s = 1
  if (trigger_source === 'external') fields.trigger_slope = 'positive'
  if (trigger_source === 'immediate' && mode === 'counted') fields.period_s = 0.1
  if (trigger_source === 'immediate' && mode === 'list-sweep') fields.dwell_s = 0.1
  return fields
}

export function waveformDefaults(waveform: string, mode: string, channel: unknown = 1): Record<string, unknown> {
  const fields: Record<string, unknown> = { channel, waveform, advanced_mode: mode, load: '50' }
  if (waveform === 'dc') return { ...fields, voltage_v: 0 }
  Object.assign(fields, { amplitude_vpp: 1, offset_v: 0 })
  if (waveform === 'noise') return { ...fields, bandwidth_hz: 1000000 }
  if (waveform === 'prbs') Object.assign(fields, { bit_rate_bps: 1000, pattern: 'PN7', edge_time_s: 8.4e-9 })
  else {
    if (!['sweep', 'list-sweep'].includes(mode)) fields.frequency_hz = 1000
    if (!['counted', 'gated'].includes(mode)) fields.phase_deg = 0
  }
  if (waveform === 'pulse') Object.assign(fields, { pulse_width_s: 0.0002, edge_time_s: 1e-8 })
  if (waveform === 'square') fields.duty_cycle_percent = 50
  if (waveform === 'ramp') fields.symmetry_percent = 100
  if (['am', 'fm', 'pm', 'pwm', 'sum'].includes(mode)) Object.assign(fields, { modulation_frequency_hz: 10, shape: 'sine' })
  const advanced: Record<string, Record<string, unknown>> = {
    am: { depth_percent: 50, am_type: 'normal' }, fm: { deviation_hz: 100 }, pm: { deviation_deg: 45 },
    pwm: { deviation_s: 0.00001 }, sum: { amplitude_percent: 20 }, fsk: { hop_frequency_hz: 2000, rate_hz: 10 },
    bpsk: { phase_shift_deg: 90, rate_hz: 10 }, counted: { count: 5, start_phase_deg: 0 },
    gated: { polarity: 'normal', start_phase_deg: 0 },
    sweep: { start_frequency_hz: 100, stop_frequency_hz: 1000, spacing: 'linear', sweep_time_s: 1, hold_time_s: 0, return_time_s: 0 },
    'list-sweep': { frequencies_hz: [100, 500, 1000] },
  }
  Object.assign(fields, advanced[mode])
  if (['sweep', 'list-sweep', 'counted'].includes(mode)) Object.assign(fields, triggerDefaults(mode, 'immediate'))
  return fields
}

export function waveArguments(action: string): Record<string, unknown> {
  switch (action) {
    case 'set-waveform': return waveformDefaults('sine', 'cw')
    case 'set-output': return { channel: 1, load: outputDefaults.load }
    case 'set-sync': return { source_channel: 1, mode: 'normal', polarity: 'normal' }
    case 'output-on': case 'output-off': case 'status': return { channel: 1 }
    case 'readback': return { channel: 1, kind: 'waveform' }
    default: return {}
  }
}
