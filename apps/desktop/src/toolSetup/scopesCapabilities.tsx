import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { ExecutionMode } from '../executionMode'
import type { ScopesCapabilities } from '../scopesSetup'

type CapabilityState = { request: object; key: string; value: ScopesCapabilities | null; error?: string }
type CapabilityInput = { executionMode: ExecutionMode; modelId: string | null | undefined; scopesExecutableKey: string }
const SharedCapabilities = createContext<{ key: string; loaded: CapabilityState | null } | null>(null)
const capabilityKey = ({ executionMode, modelId, scopesExecutableKey }: CapabilityInput) =>
  JSON.stringify([executionMode, modelId ?? null, scopesExecutableKey])

function useCapabilityQuery(input: CapabilityInput, enabled: boolean) {
  const { executionMode } = input
  const modelId = input.modelId ?? null
  const key = capabilityKey(input)
  const request = useMemo(() => ({}), [key, enabled])
  const [loaded, setLoaded] = useState<CapabilityState | null>(null)
  useEffect(() => {
    if (!enabled || (executionMode === 'live' && !modelId)) return
    let cancelled = false
    void invoke<ScopesCapabilities>('get_scopes_capabilities', { modelId: modelId ?? null, executionMode }).then(
      value => { if (!cancelled) setLoaded({ request, key, value }) },
      error => { if (!cancelled) setLoaded({ request, key, value: null, error: String(error) }) },
    )
    return () => { cancelled = true }
  }, [enabled, executionMode, modelId, key, request])
  return { key, loaded: enabled && loaded?.request === request ? loaded : null }
}

export function ScopesCapabilityProvider({ input, children }: { input: CapabilityInput; children: ReactNode }) {
  const state = useCapabilityQuery(input, true)
  return <SharedCapabilities.Provider value={state}>{children}</SharedCapabilities.Provider>
}

export function useScopesCapabilities(input: CapabilityInput, enabled = true) {
  const shared = useContext(SharedCapabilities)
  const key = capabilityKey(input)
  const local = useCapabilityQuery(input, enabled && shared?.key !== key)
  return enabled && shared?.key === key ? shared : local
}
