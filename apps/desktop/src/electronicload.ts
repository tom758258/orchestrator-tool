import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'
import type { ExecutionMode } from './executionMode'

export const LOAD_ACTIONS = ['set-load', 'input-on', 'input-off', 'measure', 'input-state', 'readback', 'protection-status'] as const
export type LoadAction = typeof LOAD_ACTIONS[number]
export const loadParameters = { CC: 'current', CV: 'voltage', CR: 'resistance', CW: 'power', 'CR-LED': 'resistance' } as const
export type LoadMode = keyof typeof loadParameters

export type ElectronicLoadSetup = {
  protection?: Partial<Record<ProtectionLimit, number>> & { software_current_enabled?: boolean }
  average?: number
  von?: { voltage: number; latch: 'on' | 'off' }
}
export const protectionLimits = ['software_current_limit', 'software_current_delay', 'software_power_limit',
  'software_power_delay', 'hardware_power_limit'] as const
type ProtectionLimit = typeof protectionLimits[number]
// Cache identity only: recognize the same explicit ASRL/USB/TCPIP INSTR spellings
// as Core's ownership check. Never change the VISA address or safety gate.
function loadReadbackResourceKey(resource: string): string {
  const value = resource.trim()
  const asrl = /^ASRL([0-9]+)::INSTR$/i.exec(value)
  if (asrl && Number(asrl[1]) <= 0xffffffff) return `ASRL${Number(asrl[1])}::INSTR`
  const tcpip = /^TCPIP([0-9]*)::([^:]+)::(?:([^:]+)::)?INSTR$/i.exec(value)
  if (tcpip && Number(tcpip[1]) <= 0xffffffff)
    return `TCPIP${Number(tcpip[1])}::${tcpip[2].toLowerCase()}::${tcpip[3] ?? 'inst0'}::INSTR`
  const usb = /^USB([0-9]*)::(0[xX][0-9a-fA-F]{1,4}|[0-9]{1,5})::(0[xX][0-9a-fA-F]{1,4}|[0-9]{1,5})::([a-zA-Z0-9_.-]+)::(?:([0-9]+)::)?INSTR$/i.exec(value)
  if (usb && Number(usb[2]) <= 65535 && Number(usb[3]) <= 65535) {
    const index = (digits: string) => digits.replace(/^0+/, '') || '0'
    return `USB${index(usb[1])}::${Number(usb[2])}::${Number(usb[3])}::${usb[4]}::${index(usb[5] ?? '0')}::INSTR`
  }
  return value
}

export function loadReadbackPeers(resources: Record<string, string>, targets: readonly (string | null | undefined)[]): string[] {
  const keys = new Set(targets.filter((target): target is string => Boolean(target?.trim())).map(loadReadbackResourceKey))
  return Object.entries(resources).filter(([, resource]) => resource.trim() && keys.has(loadReadbackResourceKey(resource))).map(([id]) => id)
}

export type LoadReadbackRevision = { all: number; protection: number; queue: number }
export type LoadSettingOperation = 'protection-status' | 'protection-clear' | 'average-status' | 'von-status'

type ProtectionReadback = {
  input_state: 'ON' | 'OFF'
  condition: { raw: number; flags: string[] }
}

// The Core adapter validates these Worker results before returning them over IPC.
export type LoadSettingReadbacks = {
  'protection-status': ProtectionReadback & {
    settings: Record<ProtectionLimit, string> & { software_current_enabled: boolean }
  }
  'protection-clear': ProtectionReadback
  'average-status': { average_count: number }
  'von-status': { threshold_v: string; latch: 'on' | 'off' }
}

export type Limits = { minimum: number; maximum: number | null; resolution: number | null; unit?: string }
type Ranges = { low: Limits; high: Limits }
type FixedMode = {
  unit: string; ranges?: Ranges; range_options: string[]; limits?: Limits; vdrop?: Limits
  slew?: { unit: string; ranges: Ranges }
}
export type LoadCapabilities = {
  model: { canonical_model: string }
  fixed_modes: Record<LoadMode, FixedMode>
  protection: { parameters: Record<ProtectionLimit, Limits> }
  average: { count: Limits }
  von: { voltage: Limits; latch: ['on', 'off'] }
  support: Record<string, { product_live: boolean; simulate: boolean }>
}

export function loadArguments(mode: LoadMode): Record<string, unknown> {
  return { mode, ...(mode !== 'CW' && { range: 'auto' }) }
}

export function useLoadCapabilities(executionMode: ExecutionMode, modelId: string | null | undefined, executableKey: string) {
  const model = executionMode === 'live' ? modelId ?? null : null
  const key = JSON.stringify([executionMode, model, executableKey])
  const [query, setQuery] = useState<{ key: string; caps?: LoadCapabilities; error?: string }>()
  useEffect(() => {
    if (executionMode === 'live' && !model) return
    let current = true
    void invoke<LoadCapabilities>('get_electronicload_capabilities', { executionMode, modelId: model }).then(
      caps => { if (current) setQuery({ key, caps }) },
      error => { if (current) setQuery({ key, error: String(error) }) },
    )
    return () => { current = false }
  }, [executionMode, model, key])
  return query?.key === key ? query : undefined
}
