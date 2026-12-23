import { invoke } from '@tauri-apps/api/core'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import type { ExecutionMode } from './executionMode'
import { useI18n } from './i18n/I18nProvider'
import type { ScopesCapabilities } from './scopesSetup'

export type ErrorQueueTool = 'powers' | 'meters' | 'scopes' | 'electronicload' | 'wavegen'

export type ErrorQueueResult = {
  status: 'queue_empty' | 'drained' | 'not_fully_drained' | 'failed'
  entries: { code: string; message: string }[]
  error: string | null
  read_evidence?: { read_count: number; max_reads: number | null; empty_confirmed: boolean | null; limit_reached: boolean | null }
}

const statusLabels = {
  queue_empty: 'app.errorQueueEmpty',
  drained: 'app.errorQueueDrained',
  not_fully_drained: 'app.errorQueueNotFullyDrained',
  failed: 'app.failed',
} as const

export type ErrorQueueSetupProps = {
  tool: ErrorQueueTool
  instanceId: string
  executionMode: ExecutionMode
  savedResource: string | undefined
  savedModelId: string | null
  simulationModelId?: string
  executableKey: string
  toolRefreshRevision: number
  bindingKey: string
  available: boolean
  targetReady?: boolean
  disabled: boolean
  onRead: (onDispatched: () => void) => Promise<ErrorQueueResult | null>
}

export default function ErrorQueueSetup({ children, tool, instanceId, executionMode, savedResource, savedModelId, simulationModelId,
  executableKey, toolRefreshRevision, bindingKey, available, targetReady, disabled, onRead }: ErrorQueueSetupProps & { children: ReactNode }) {
  const { t } = useI18n()
  const live = executionMode === 'live'
  const modelId = (live ? savedModelId : simulationModelId) ?? null
  const capabilityKey = JSON.stringify([tool, instanceId, executionMode, modelId, executableKey, toolRefreshRevision])
  const request = useMemo(() => ({}), [capabilityKey, available])
  const [capability, setCapability] = useState<{ request: object; supported: boolean | null; error?: string } | null>(null)
  const [readback, setReadback] = useState<{
    bindingKey: string
    executionMode: ExecutionMode
    generation: number
    pending: boolean
    lastRead: { key: string; result: ErrorQueueResult } | null
  }>({ bindingKey, executionMode, generation: 0, pending: false, lastRead: null })
  // Expire device evidence when the target changes, without
  // remounting the resource editor (which would interrupt keyboard input).
  if ((!live || readback.executionMode === 'simulate' || tool === 'electronicload' || tool === 'wavegen') && readback.bindingKey !== bindingKey) {
    setReadback({ bindingKey, executionMode, generation: readback.generation + 1, pending: false, lastRead: null })
  }
  const result = readback.lastRead?.key === bindingKey ? readback.lastRead.result : null
  useEffect(() => {
    if (tool === 'wavegen' || tool === 'powers' || tool === 'electronicload' || !available || (tool === 'scopes' && live && !modelId)) return
    let cancelled = false
    const check = tool === 'meters'
      ? invoke<void>('check_meters_error_queue_support', { instanceId, executionMode, ...(!live && simulationModelId ? { simulationModelId } : {}) }).then(() => true)
      : invoke<ScopesCapabilities>('get_scopes_capabilities', { modelId, executionMode })
        .then(caps => caps?.check_error_supported ?? null)
    void check.then(
      supported => {
        if (!cancelled) setCapability({ request, supported })
      },
      error => { if (!cancelled) setCapability({ request, supported: null, error: String(error) }) },
    )
    return () => { cancelled = true }
  }, [tool, instanceId, available, live, executionMode, modelId, request])

  let unavailable: string | null = null
  if (!available) unavailable = t('app.errorQueueToolUnavailable')
  else if (live && !savedResource?.trim()) unavailable = t('app.errorQueueSaveResource')
  else if (tool === 'electronicload' && live && (!modelId || targetReady === false)) unavailable = t('load.identifyFirst')
  else if (tool === 'wavegen' && live && (!modelId || !targetReady)) unavailable = t('wave.identifyFirst')
  else if (tool === 'meters') {
    if (capability?.request !== request) unavailable = t('app.errorQueueLoadingMetersSupport')
    else if (!capability.supported) unavailable = t('app.errorQueueMetersSupportUnavailable', { reason: capability.error ?? '' })
  } else if (tool === 'scopes') {
    if (live && !modelId) unavailable = t('app.errorQueueSaveIdentifiedScope')
    else if (capability?.request !== request) unavailable = t('app.errorQueueLoadingScopeCapability')
    else if (capability.supported === null) unavailable = t('app.errorQueueScopeCapabilityUnavailable')
    else if (!capability.supported) unavailable = t('app.errorQueueUnsupportedModel')
  }

  async function read() {
    if (disabled || unavailable) return
    const generation = readback.generation
    function record(result: ErrorQueueResult) {
      setReadback(current => current.generation === generation
        ? { ...current, pending: false, lastRead: { key: bindingKey, result } }
        : current)
    }
    try {
      const reply = await onRead(() => {
        // Only an accepted dispatch supersedes the initiating card's evidence.
        // Keep the same generation so the current reply can still be recorded.
        setReadback(current => current.generation === generation
          ? { ...current, pending: true, lastRead: null }
          : current)
      })
      if (reply) record(reply)
    } catch (error) {
      record({ status: 'failed', entries: [], error: String(error) })
    } finally {
      setReadback(current => current.generation === generation && current.pending
        ? { ...current, pending: false }
        : current)
    }
  }

  return <>
    <div className="live-device-columns">
      <div>
        <h5>{t('app.errorQueueResource')}</h5>
        {children}
      </div>
      <div className="error-queue-controls">
        <h5>{t('app.errorQueue')}</h5>
        <button type="button" className="action-button" disabled={disabled || unavailable !== null} onClick={() => void read()}>
          {t('app.readAndDrainErrors')}
        </button>
        {unavailable !== null && <p className="tool-setup-hint">{unavailable}</p>}
        <p className="tool-setup-hint">
          <strong>{t('app.errorQueuePurposeTitle')}</strong><br />
          {t('app.errorQueuePurpose')}
        </p>
        <p className="tool-setup-hint">
          <strong>{t('app.errorQueueBehaviorTitle')}</strong><br />
          {t('app.errorQueueBehavior')}
        </p>
        <p className="tool-setup-hint">
          <strong>{t('app.errorQueueNotesTitle')}</strong><br />
          {t('app.errorQueueNotes')}
        </p>
      </div>
    </div>
    {readback.pending && <p role="status">{t('load.operationInProgress', { operation: t('app.readAndDrainErrors') })}</p>}
    {result && <div className="error-queue-result">
      <p role="status"><strong>{t('app.errorQueueStatus')}</strong>{' '}{t(statusLabels[result.status])}
        {!live && <> · {t('app.errorQueueNoHardware')}</>}
        {result.read_evidence && <> · {t('load.readCount', { count: result.read_evidence.read_count, limit: result.read_evidence.max_reads ?? 20 })}</>}
      </p>
      {tool === 'wavegen' && result.read_evidence && <p>
        {t('wave.hasErrors')} {t('wave.' + (result.entries.length > 0))} · {t('wave.emptyConfirmed')} {t('wave.' + (result.read_evidence.empty_confirmed ?? 'unknown'))} · {t('wave.limitReached')} {t('wave.' + (result.read_evidence.limit_reached ?? 'unknown'))}
      </p>}
      {result.error && <p className="error" role="alert">{result.error}</p>}
      {result.entries.length > 0 && <table>
        <thead><tr><th scope="col">{t('app.errorQueueCode')}</th><th scope="col">{t('app.errorQueueMessage')}</th></tr></thead>
        <tbody>{result.entries.map(({ code, message }, index) => <tr key={index}>
          <td><code>{code}</code></td><td>{message}</td>
        </tr>)}</tbody>
      </table>}
    </div>}
  </>
}
