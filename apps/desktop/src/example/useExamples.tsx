import { useEffect, useRef, useState, useMemo, useCallback } from 'react'
import { flushSync } from 'react-dom'
import { invoke } from '@tauri-apps/api/core'
import { emitTo, listen } from '@tauri-apps/api/event'
import { useI18n } from '../i18n/I18nProvider'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { confirm, message, open, save } from '@tauri-apps/plugin-dialog'
import { chartPanelToSavedChart, savedChartsToPanels, type ChartPanel } from '../chartPanels'
import { templateDraftJson, workflowOnlyDraft, comparableTemplateSignature, type WorkflowDraft } from '../templateDraft'
import { hasSerialFiles, parseTemplateReply, verifiedExportTemplate } from '../templateReplies'
import { getSnapshot, same, useText, type Finish, type Submission } from './bridge'
import { executionFingerprint, flatten, kinds, readingKey, unpack, type Identity, type ReferenceView, type Snapshot, type Wire, type Locate, type FollowRequest } from './model'
import { reconcileIdentities } from './referenceModel'
import type { WorkflowStep } from '../workflow'
import type { ToolInstance } from '../toolSetup/types'
import { Viewer } from './Viewer'
import { Library, type ExampleSource } from './Library'
import './example.css'

const editor = 'example-editor',
  viewer = 'example-viewer'
const filter = { filters: [{ name: 'Example', extensions: ['example'] }] }
const templateFilter = { filters: [{ name: 'Template', extensions: ['json'] }] }
const empty: Snapshot = { version: { session: 0, revision: 0 }, draft: null, template: null, saved: true, warnings: [] }
// Validate only the startup wire envelope and the common document
// structure consumed by the main window. Core owns component semantics.
const record = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value)
const uint = (value: unknown): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
const optionalString = (value: unknown) => value == null || typeof value === 'string'
function validBlocks(value: unknown): boolean {
  return Array.isArray(value) && value.every(block => {
    if (!record(block) || typeof block.id !== 'string') return false
    const content = block.content
    return record(content) && typeof content.type === 'string' && kinds.some(kind => kind === content.type) &&
      record(content.props) && (content.props.children === undefined || validBlocks(content.props.children))
  })
}
function startupIdentities(s: Snapshot, stale: string): Identity[] {
  if (!record(s) || !record(s.version) || !uint(s.version.session) || !uint(s.version.revision) ||
      s.version.session > s.version.revision || typeof s.saved !== 'boolean' ||
      !Array.isArray(s.warnings) || !s.warnings.every(warning => typeof warning === 'string') ||
      !optionalString(s.reading_id) ||
      (s.template !== null && (typeof s.template !== 'string' || !s.template.trim())) ||
      (s.draft !== null && (!record(s.draft) || s.template === null)) ||
      (s.version.revision === 0 && (s.draft !== null || s.template !== null)))
    throw Error(stale)
  if (s.draft === null) return []
  const { manifest, files, document } = s.draft
  if (!record(manifest) || typeof manifest.id !== 'string' || typeof manifest.title !== 'string' ||
      !record(files) || !Object.values(files).every(file => record(file) && uint(file.token) &&
        uint(file.size) && (file.binding === null || uint(file.binding))) || typeof document !== 'string')
    throw Error(stale)
  const decoded = unpack(s.draft).document
  if (!record(decoded) || !uint(decoded.version) ||
      !Array.isArray(decoded.identities) || !decoded.identities.every(identity =>
        record(identity) && typeof identity.id === 'string' && (identity.kind === 'step' || identity.kind === 'tool') &&
        optionalString(identity.target) && optionalString(identity.deleted_target)) ||
      !validBlocks(decoded.components))
    throw Error(stale)
  return decoded.identities
}
const cancelled = Symbol('cancelled')
type TemplateOperation = 'new' | 'open' | 'quit' | 'save'
const canonical = (draft: WorkflowDraft) =>
  templateDraftJson(
    workflowOnlyDraft(draft),
    savedChartsToPanels(draft.output_views?.charts ?? []),
    !!draft.output_views,
  )

export function useExamples(
  workflow: WorkflowDraft | null,
  charts: ChartPanel[],
  includeCharts: boolean,
  running: boolean,
  blocked: () => boolean,
  failedInitialBlank: () => boolean,
  install: (draft: WorkflowDraft, replace: boolean) => void,
  navigate: (target: Locate) => boolean,
  // The main window's New Template reset. Discarding a Workflow on close
  // reuses it (including its run/chart clearing) instead of resetting here;
  // the callback commits the Example replacement at the point where the
  // blank Template is ready, so a failure leaves the Example intact.
  createBlankTemplate: (
    commitReplacement: (runId: number | null) => Promise<void>,
  ) => Promise<boolean>,
  writeStandaloneTemplate: (path: string, assertCurrent: () => void) => Promise<boolean>,
  templateSaved: () => void,
) {
  const t = useText()
  const { t: appText } = useI18n()
  const [state, set] = useState(empty)
  const [ready, setReady] = useState(!('__TAURI_INTERNALS__' in window))
  const [attempt, retry] = useState(0)
  const [connectionError, setConnectionError] = useState('')
  const initialization = useRef<'initializing' | 'ready' | 'failed'>('initializing')
  // A received but unusable snapshot can contain an Example. Never
  // mistake a partially initialized session for untouched startup.
  const startupSnapshotReceived = useRef(false)
  const [busy, setBusy] = useState(false)
  const [library, setLibrary] = useState(false)
  const [error, show] = useState('')
  // A failed native close must never leave a former Example's staged
  // Serial file paths usable as an ordinary standalone Template.
  const [detachedTemplate, setDetachedTemplate] = useState(false)
  const lastExport = useRef<{ path: string; template: string; signature: string; version: Snapshot['version'] } | null>(null)
  const [recoveryError, setRecoveryError] = useState('')
  const recovery = useRef<(() => void) | null>(null)
  type ViewerMode = 'dock' | 'float' | 'hidden'
  const [mode, setMode] = useState<ViewerMode>('hidden')
  const modeRef = useRef<ViewerMode>('hidden')
  const viewerEpoch = useRef(0)
  const viewerQueue = useRef(Promise.resolve())
  const referenceSequence = useRef(0)
  // Narrow/medium/wide reading width (360/440/720, medium by default).
  // Kept for this run only: collapse, detach and redock retain it, and
  // nothing is stored across launches.
  const [width, resize] = useState(440)
  const [follow, setFollow] = useState<FollowRequest | null>(null)
  const followSequence = useRef(0)
  const libraryButton = useRef<HTMLButtonElement>(null)
  const readerLibraryButton = useRef<HTMLButtonElement>(null)
  // Which entry opened the library, so closing it returns focus there
  // instead of always scrolling back to the header entry.
  const libraryOrigin = useRef<'header' | 'reader'>('header')
  const pendingLibraryFocus = useRef(false)
  const sideTab = useRef<HTMLButtonElement>(null)
  const dockElement = useRef<HTMLElement>(null)
  const collapseButton = useRef<HTMLButtonElement>(null)
  const focusSideTab = useRef(false)
  const focusReader = useRef(false)
  const [savedTemplate, markTemplate] = useState('')
  const [baseline, markExample] = useState('')
  const lock = useRef(false)
  const activeRequest = useRef<string | null>(null)
  // Keep only recent outcomes, never drafts. An editor can miss an event
  // while suspended, including a cancellation that did not change revision.
  const outcomes = useRef<Finish[]>([])
  function finish(result: Finish) {
    outcomes.current = [result, ...outcomes.current].slice(0, 8)
    return emitTo(editor, 'example-finish', result).catch(problem => appendFailure(problem, result.message))
  }
  const submissions = useRef({ revision: -1, ids: new Set<string>() })
  function claim(s: Submission) {
    if (!same(s.version, snapshot.current.version)) return true // transaction reports stale versions
    if (submissions.current.revision !== s.version.revision)
      submissions.current = { revision: s.version.revision, ids: new Set() }
    if (submissions.current.ids.has(s.request)) return false
    submissions.current.ids.add(s.request)
    return true
  }
  const waiting = useRef<{ id: string; resolve: (s: Submission) => void } | null>(null)
  const snapshot = useRef(empty)
  const pending = useRef(false)
  const quitCleanupPending = useRef(false)
  const current = () => {
    if (!workflow) throw Error(t('noTemplate'))
    return templateDraftJson(workflow, charts, includeCharts)
  }
  const signature = useMemo(() => {
    if (!workflow) return ''
    try {
      return templateDraftJson(workflow, charts, includeCharts)
    } catch {
      return 'invalid'
    }
  }, [workflow, charts, includeCharts])
  const applied = useMemo(() => (state.draft ? unpack(state.draft) : null), [state.draft])
  const [identities, setIdentities] = useState<Identity[]>([])
  const identityRef = useRef<Identity[]>([])
  const recordIdentities = useCallback((next: Identity[]) => {
    identityRef.current = next
    setIdentities(next)
  }, [])
  const reconcile = useCallback((next: WorkflowDraft, continuity?: ReadonlyMap<string, string>) => {
    if (snapshot.current.draft) recordIdentities(reconcileIdentities(identityRef.current, next, continuity))
  }, [recordIdentities])
  useEffect(() => {
    if (applied && workflow) reconcile(workflow)
  }, [applied, workflow, reconcile])
  const trackSteps = useCallback((steps: WorkflowStep[], continuity?: ReadonlyMap<string, string>) => {
    if (workflow) reconcile({ ...workflow, workflow: { ...workflow.workflow, steps } }, continuity)
  }, [workflow, reconcile])
  const trackTools = useCallback((tool_instances: ToolInstance[]) => {
    if (workflow) reconcile({ ...workflow, tool_instances })
  }, [workflow, reconcile])
  const identityForStep = useCallback((id: string) => identityRef.current.find(item => item.kind === 'step' && item.target === id)?.id, [])
  function locate(target: Locate, version = snapshot.current.version) {
    if (!snapshot.current.draft || !same(version, snapshot.current.version)) return
    const id = target.kind === 'chart' ? (includeCharts ? charts.find(chart => chart.persistentId === target.id)?.persistentId : undefined)
      : identityRef.current.find(identity => identity.id === target.id && identity.kind === target.kind)?.target
    if (!id) return
    if (lock.current || !navigate({ kind: target.kind, id })) show(t('busy'))
    else if (error === t('busy')) show('')
  }
  // Only the main window's own activations call this. Reader navigation
  // (locate) and programmatic selection/expansion never do, so following
  // cannot bounce back. A collapsed or absent reader drops the request
  // instead of queueing it for later.
  function followTarget(kind: Locate['kind'], id: string | null) {
    const identity = !id ? undefined
      : kind === 'chart'
        // Session-only charts are absent from the reader's reference view.
        ? (includeCharts && charts.some(chart => chart.persistentId === id) ? id : undefined)
        : identityRef.current.find(item => item.kind === kind && item.target === id)?.id
    if (!snapshot.current.draft || !identity || modeRef.current === 'hidden') return
    const request: FollowRequest = { version: snapshot.current.version, kind, identity, sequence: ++followSequence.current }
    setFollow(request)
    if (modeRef.current === 'float') void emitTo(viewer, 'example-follow', request).catch(fail)
  }
  const identityChanged = JSON.stringify(identities) !== JSON.stringify(applied?.document.identities ?? [])
  const referenceView = useMemo<ReferenceView | undefined>(() => workflow && state.draft ? {
    identities,
    template: includeCharts ? { ...workflowOnlyDraft(workflow), output_views: { charts: charts.map(chartPanelToSavedChart) } } : workflowOnlyDraft(workflow),
  } : undefined, [workflow, state.draft, identities, charts, includeCharts])
  useEffect(() => {
    if (state.draft && '__TAURI_INTERNALS__' in window) void emitTo(editor, 'example-running', running).catch(fail)
  }, [running, state.version.session])
  const comparableSignature = useMemo(() => comparableTemplateSignature(signature), [signature])
  const comparableExample = useMemo(() => comparableTemplateSignature(baseline), [baseline])
  const comparableSaved = useMemo(() => comparableTemplateSignature(savedTemplate), [savedTemplate])
  const exampleChanged = comparableSignature !== comparableExample
  const templateDirty = !!workflow && (signature === 'invalid' || (!!savedTemplate && comparableSignature !== comparableSaved))
  const dirty = !!state.draft && (!state.saved || exampleChanged || identityChanged)
  // Compare serialized content, not just the dirty flag. Fall back to
  // the actual draft identities if serialization failed; never retry
  // the failing serialization while rendering the protection itself.
  const latestTemplate = useRef({ signature: comparableSignature, workflow, charts, includeCharts })
  latestTemplate.current = { signature: comparableSignature, workflow, charts, includeCharts }
  function matchesTemplate(before: typeof latestTemplate.current) {
    const now = latestTemplate.current
    return now.signature === before.signature && (now.signature !== 'invalid' ||
      (now.workflow === before.workflow && now.charts === before.charts && now.includeCharts === before.includeCharts))
  }
  function fail(e: unknown) {
    if (e !== cancelled) show(String(e))
  }
  function appendFailure(problem: unknown, primary = '') {
    show(previous => {
      const messages = [previous]
      for (const detail of [primary, String(problem)]) {
        if (detail && !messages.some(message => message.includes(detail))) messages.push(detail)
      }
      return messages.filter(Boolean).join('\n')
    })
  }
  const child = (label: string, action: string, epoch?: number) =>
    invoke<boolean | number>('example_window', { label, action, title: t(label), epoch })
  const editorTitle = t(editor), viewerTitle = t(viewer)
  useEffect(() => {
    if (!state.draft || !('__TAURI_INTERNALS__' in window)) return
    void child(editor, 'title').catch(fail)
    void child(viewer, 'title').catch(fail)
  }, [editorTitle, viewerTitle, !!state.draft])
  function display(next: ViewerMode) {
    // The reading position is restored on remount; do not replay the last
    // selection when switching between docked, detached and hidden readers.
    if (modeRef.current !== next) setFollow(null)
    modeRef.current = next
    setMode(next)
  }
  // Serialize window operations. Native existence and the actual epoch,
  // not the last acknowledged UI mode, determine which reader is alive.
  // This also reconciles a previous open/close whose reply was lost.
  function transitionViewer(next: ViewerMode, epoch?: number) {
    const task = viewerQueue.current.then(async () => {
      const native = await child(viewer, 'exists')
      if (epoch !== undefined && native !== epoch) return
      if (typeof native === 'number') {
        viewerEpoch.current = Math.max(viewerEpoch.current, native)
        if (next !== 'float') {
          try {
            await child(viewer, 'close')
          } catch (e) {
            // A destroy may have completed despite the rejected reply.
            if (await child(viewer, 'exists') !== false) throw e
          }
        }
      } else if (next === 'float') {
        let actual: boolean | number
        try {
          actual = await child(viewer, 'open', ++viewerEpoch.current)
        } catch (e) {
          actual = await child(viewer, 'exists')
          if (typeof actual !== 'number') throw e
        }
        if (typeof actual !== 'number') throw Error(t('stale'))
        viewerEpoch.current = Math.max(viewerEpoch.current, actual)
      }
      display(next)
    })
    viewerQueue.current = task.catch(() => {})
    return task
  }
  useEffect(() => {
    if (!state.draft || !('__TAURI_INTERNALS__' in window)) return
    const version = state.version
    const sequence = ++referenceSequence.current
    let cancelled = false
    const timer = setTimeout(() => {
      void invoke('example_references', { version, sequence, template: signature, referenceView }).catch((e) => {
        if (!cancelled && same(version, snapshot.current.version)) fail(e)
      })
    }, 150)
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [state.version.session, state.version.revision, signature, referenceView, !!state.draft])
  async function approved(template: string) {
    const paths = await invoke<string[]>('example_dependencies', { version: snapshot.current.version, template })
    if (paths.length && !(await confirm(t('import') + '\n\n' + paths.join('\n')))) throw cancelled
    return paths
  }
  function waitForRetry(problem: string) {
    return new Promise<void>((resolve) => {
      recovery.current = resolve
      setRecoveryError(problem)
    })
  }
  async function recoverChange(request: string, action: string, previous: Snapshot, failure: unknown) {
    // A rejected reply may have followed a successful disk write or revision
    // change. Keep the transaction locked until the authoritative receipt
    // is known; retry only the read, never the original command.
    for (;;) {
      let recovered: Snapshot | undefined
      let problem = t('stale')
      try {
        recovered = await getSnapshot()
      } catch (e) {
        problem = String(e)
      }
      if (recovered) {
        const receipt = recovered.last_change
        if (receipt?.request === request && receipt.action === action &&
            same(receipt.before, previous.version) && same(receipt.after, recovered.version)) return recovered
        if (same(recovered.version, previous.version)) throw failure
      }
      await waitForRetry(problem)
    }
  }
  async function change(action: string, fields: object = {}) {
    // A failed Quit may have committed the old Example close but left a
    // child window alive. Never hand that window a new session; finish
    // its pending cleanup before any Library create/load/replacement.
    if (action === 'create' || action === 'open' || action === 'open-library' || action === 'load-template')
      await finishQuitCleanup()
    const previous = snapshot.current
    const request = crypto.randomUUID()
    let next: Snapshot
    // Extract does not advance the Example revision. Its receipt, not
    // merely a settled IPC Promise or an unchanged version, proves the
    // particular standalone Template save completed.
    const confirmsExtract = (value: Snapshot) => {
      const receipt = value?.last_change
      return receipt?.request === request && receipt.action === 'extract' &&
        same(receipt.before, previous.version) && same(receipt.after, previous.version) &&
        same(value.version, previous.version)
    }
    try {
      next = await invoke<Snapshot>('example_change', {
        version: previous.version,
        change: { action, ...fields },
        request,
      })
      if (action === 'extract' && !confirmsExtract(next)) throw Error(t('templateExportUnconfirmed'))
    } catch (e) {
      next = await recoverChange(request, action, previous, e)
    }
    if (action === 'extract' && !confirmsExtract(next)) throw Error(t('templateExportUnconfirmed'))
    if (action === 'extract' || action === 'export-html') return
    const openExample = action === 'open' || action === 'open-library'
    const loadTemplate = action === 'load-template'
    flushSync(() => {
      if (next.version.session !== previous.version.session) setFollow(null)
      recordIdentities(next.draft ? unpack(next.draft).document.identities : [])
      snapshot.current = next
      set(next)
      if (next.template && action !== 'save') {
        const value = JSON.parse(next.template) as WorkflowDraft
        install(value, openExample || loadTemplate)
        const updated = canonical(value)
        markExample(updated)
        const executionChanged =
          action === 'apply' &&
          previous.draft &&
          next.draft &&
          executionFingerprint(previous.draft) !== executionFingerprint(next.draft)
        // Rebase a clean Template only for internal workspace path changes.
        // Applying new execution bytes/keys is not a standalone Template save.
        if (openExample || loadTemplate || action === 'close-example' || (!templateDirty && !executionChanged)) markTemplate(updated)
      }
    })
    if (openExample) await transitionViewer('dock').catch(fail)
    if (loadTemplate || action === 'replace-template')
      await transitionViewer('hidden').catch(fail)
  }
  async function flush(id: string) {
    if (!snapshot.current.draft || !(await child(editor, 'exists'))) return null
    return new Promise<Submission>((resolve, reject) => {
      const timer = setTimeout(() => {
        if (waiting.current?.id === id) waiting.current = null
        reject(Error(t('editorBusy')))
      }, 5000)
      waiting.current = {
        id,
        resolve(s) {
          clearTimeout(timer)
          waiting.current = null
          resolve(s)
        },
      }
      emitTo(editor, 'example-flush', id).catch((e) => {
        clearTimeout(timer)
        if (waiting.current?.id === id) waiting.current = null
        reject(e)
      })
    })
  }
  // Freeze the editor for main-window replacements and saves. A failed
  // replacement releases the editor with its exact pending draft intact.
  async function transaction(
    task: (draft: Wire | null, path: string) => Promise<void>,
    { submission, choose, replacing, closingExample, finishClose, allowDetached }: {
      submission?: Submission; choose?: () => Promise<string | null>; replacing?: boolean; closingExample?: boolean
      finishClose?: () => Promise<void>; allowDetached?: boolean
    } = {},
  ) {
    const request = submission?.request ?? crypto.randomUUID()
    if (activeRequest.current === request) return
    if (submission && !claim(submission)) return
    if (!ready || lock.current || blocked() || (detachedTemplate && !allowDetached)) {
      show(t('busy'))
      if (submission)
        await finish({ request, version: snapshot.current.version, message: t('busy'), completed: false, reset: false })
      return
    }
    lock.current = true
    activeRequest.current = request
    flushSync(() => setBusy(true))
    show('')
    let reason = '',
      reset = false,
      completed = false
    const before = snapshot.current.version
    const previousReadingKey = readingKey(snapshot.current.reading_id)
    try {
      // Own the session while the dialog is open. Cancel before asking
      // the editor to apply or discard any pending work.
      const path = choose ? await choose() : ''
      if (path === null) throw cancelled
      const s = submission ?? (await flush(request))
      if (s && !same(s.version, snapshot.current.version)) throw Error(t('stale'))
      let draft = s?.draft ?? null
      if (replacing && (dirty || draft || templateDirty) && !(await confirm(t('discardAll')))) throw cancelled
      if (closingExample && (!snapshot.current.saved || draft) && !(await confirm(t('discardExampleOnClose')))) throw cancelled
      if (!submission && !replacing && !closingExample && draft) {
        const buttons = { yes: t('apply'), no: t('discard'), cancel: t('cancel') }
        const result = await message(t('pending'), { buttons })
        if (result === buttons.no || result === 'No') {
          draft = null
          reset = true
        } else if (result !== buttons.yes && result !== 'Yes') throw cancelled
      }
      await task(draft, path)
      completed = true
    } catch (e) {
      reset = false
      if (e !== cancelled) {
        reason = String(e)
        show(reason)
      }
    } finally {
      const after = snapshot.current.version
      if (after.session !== before.session) {
        try {
          if (previousReadingKey) localStorage.removeItem(previousReadingKey)
        } catch {
          /* Storage may be disabled. */
        }
        if (!snapshot.current.draft && !closingExample && !finishClose)
          await child(editor, 'close').catch(problem => appendFailure(problem, reason))
      }
      if (completed && finishClose) {
        try { await finishClose() }
        catch (e) {
          completed = false
          reason = String(e)
          show(reason)
        }
      }
      // A completion enables immediate retry. Publish the new render
      // (including App's workflow busy flag) before notifying the editor.
      activeRequest.current = null
      lock.current = false
      flushSync(() => setBusy(false))
      if (after.revision !== before.revision) void emitTo(viewer, 'example-update', after).catch(problem => appendFailure(problem, reason))
      if (before.session || submission)
        await finish({ request, version: after, message: reason, reset, completed })
    }
  }
  async function commit(draft: Wire | null, write: boolean) {
    const template = current()
    const data = draft ?? snapshot.current.draft
    if (!data) throw Error(t('noTemplate'))
    // Compare persisted IDs, not the chart checkbox or transient panel numbers.
    const previous = snapshot.current.template ? JSON.parse(snapshot.current.template) as WorkflowDraft : null
    const previousIds = new Set(previous?.output_views?.charts.map(c => c.id))
    const currentIds = new Set(includeCharts ? charts.map(chart => chart.persistentId) : [])
    const previousRefs = new Set(flatten(applied?.document.components ?? []).flatMap(({ block: { content } }) =>
      content.type === 'chart-reference' ? [content.props.chart_id] : []))
    if (flatten(unpack(data).document.components).some(({ block: { content } }) =>
      content.type === 'chart-reference' && !currentIds.has(content.props.chart_id) &&
      (previousIds.has(content.props.chart_id) || !previousRefs.has(content.props.chart_id)),
    ) && !(await confirm(t('chartWarning')))) throw cancelled
    if (
      draft &&
      Object.entries(draft.files).some(
        ([key, f]) => f.binding != null && snapshot.current.draft?.files[key]?.token !== f.token,
      ) &&
      !(await confirm(t('executionChange')))
    )
      throw cancelled
    const mapping = workflow ? reconcileIdentities(identityRef.current, workflow) : identityRef.current
    const newlyRetired = (applied?.document.identities ?? []).some(old => old.target && mapping.some(next => next.id === old.id && !next.target))
    if (newlyRetired && !(await confirm(t('identityWarning')))) throw cancelled
    if (draft || exampleChanged || identityChanged)
      await change('apply', {
        template,
        draft: data,
        identities: mapping,
        approved: await approved(template),
      })
    if (write) {
      const path = await save({ ...filter, defaultPath: snapshot.current.draft!.manifest.id + '.example' })
      if (!path) throw cancelled
      try {
        await change('save', { path, overwrite: false })
      } catch (e) {
        if (String(e) !== 'destination-exists') throw e
        if (!(await confirm(t('overwrite') + '\n' + path))) throw cancelled
        await change('save', { path, overwrite: true })
      }
    }
  }
  async function finishQuitCleanup() {
    if (!quitCleanupPending.current) return
    const errors: string[] = []
    await transitionViewer('hidden').catch(problem => errors.push(String(problem)))
    await child(editor, 'close').catch(problem => errors.push(String(problem)))
    if (errors.length) throw Error(t('quitCleanupFailed') + '\n' + errors.join('\n'))
    quitCleanupPending.current = false
  }
  // New/Open/Quit and ordinary Save share one main-window transaction.
  // The existing Example editor is frozen once (no nested transaction).
  async function templateOperation(
    operation: TemplateOperation,
    replace?: (commitReplacement?: (runId: number | null) => Promise<void>) => Promise<boolean>,
  ) {
    if (lock.current || (detachedTemplate && operation === 'save')) return
    let expected = latestTemplate.current
    let version = snapshot.current.version
    const assertCurrent = () => {
      if (!matchesTemplate(expected) || !same(version, snapshot.current.version))
        throw Error(t('templateChanged'))
    }
    let saving = operation === 'save'
    const choose = async () => {
      if (operation !== 'save' && templateDirty) {
        const buttons = { yes: t('templateSaveContinue'), no: t('templateDiscardContinue'), cancel: t('cancel') }
        const name = workflow?.name.trim() || 'Untitled'
        const choice = await message(
          t(operation === 'new' ? 'templateBeforeNew' : operation === 'open' ? 'templateBeforeOpen' : 'templateBeforeQuit')
            .replace('{name}', () => name) + '\n\n' + t('templateDiscardWarning'),
          { title: t('templateUnsaved'), kind: 'warning', buttons },
        )
        assertCurrent()
        if (choice === buttons.yes || choice === 'Yes') saving = true
        else if (choice !== buttons.no && choice !== 'No') throw cancelled
      }
      if (!saving) return ''
      if (detachedTemplate) throw cancelled // no stale file can be written
      const path = await save({ filters: [{ name: appText('app.jsonTemplate'), extensions: ['json'] }] })
      return typeof path === 'string' && path ? path : null
    }
    await transaction(async (draft, path) => {
      assertCurrent()
      if (draft) {
        // Applying a pending editor draft is its own confirmed decision.
        // Do not use an old Template decision if that changes the content.
        await commit(draft, false)
        version = snapshot.current.version
        if (!saving && !matchesTemplate(expected)) throw Error(t('templateChanged'))
        expected = latestTemplate.current
      }
      if (saving) {
        if (snapshot.current.draft) {
          const template = draft ? snapshot.current.template! : current()
          const approvedPaths = await approved(template)
          assertCurrent()
          await change('extract', { path, template, approved: approvedPaths })
          assertCurrent()
          flushSync(() => markTemplate(draft ? canonical(JSON.parse(template)) : template))
          lastExport.current = { path, template, signature: latestTemplate.current.signature, version: snapshot.current.version }
          templateSaved()
        } else if (!(await writeStandaloneTemplate(path, assertCurrent))) throw cancelled
        expected = latestTemplate.current
        version = snapshot.current.version
      }
      if (operation === 'save') return
      // Template JSON and Example teaching/packaging have independent
      // save baselines. A Template decision never discards an Example.
      if (snapshot.current.draft && (dirty || draft || !snapshot.current.saved) &&
          !(await confirm(t('discardExampleContinue')))) throw cancelled
      assertCurrent()
      if (operation === 'quit') {
        if (snapshot.current.draft) {
          const resources = hasSerialFiles(latestTemplate.current.workflow)
          const exported = lastExport.current
          let recovered = false
          let permanent: WorkflowDraft | null = null
          if (resources && exported && exported.signature === latestTemplate.current.signature &&
              same(exported.version, snapshot.current.version)) {
            // The extraction receipt already confirms the write. Read
            // back that exact copy and compare its canonical content,
            // allowing only the documented Send File path relocation.
            try { permanent = await verifiedExportTemplate(exported.path, exported.template) }
            catch (problem) { throw Error(t('quitExportUnconfirmed') + '\n' + String(problem)) }
            assertCurrent()
          }
          try {
            if (permanent) {
              // Core's existing close-example path independently proves
              // no input still belongs to the retiring workspace. With
              // destination=null it cannot publish files a second time.
              await change('close-example', { template: JSON.stringify(permanent), destination: null, approved: [] })
            } else await change('clear')
            if (snapshot.current.draft) throw Error(t('stale'))
            if (permanent) {
              const saved = templateDraftJson(workflowOnlyDraft(permanent), charts, includeCharts)
              flushSync(() => {
                install(permanent, false)
                markTemplate(saved)
              })
              recovered = true
            }
          } finally {
            if (!snapshot.current.draft) {
              quitCleanupPending.current = true
              lastExport.current = null
              // An explicit discard (or an unverified older export)
              // can clear the only copy of staged resource files.
              if (resources && !recovered) flushSync(() => setDetachedTemplate(true))
            }
          }
        }
      } else {
        if (detachedTemplate) await finishQuitCleanup()
        if (!(await replace?.(async (runId) => {
          assertCurrent()
          if (snapshot.current.draft) await change('replace-template', { run_id: runId })
          else if (runId !== null) await invoke('clear_last_run', { runId })
        }))) throw cancelled
        lastExport.current = null
        if (detachedTemplate) flushSync(() => setDetachedTemplate(false))
      }
    }, { choose, allowDetached: operation !== 'save', finishClose: operation === 'quit' ? async () => {
      // Keep the transaction locked until the explicit authorized destroy
      // succeeds. Retry child cleanup, never re-clear the Example.
      await finishQuitCleanup()
      try {
        await getCurrentWindow().destroy()
      } catch (problem) {
        if (state.draft && !snapshot.current.draft)
          throw Error(t('quitCleanupFailed') + '\n' + String(problem))
        throw problem
      }
    } : undefined })
  }
  async function create() {
    if (state.draft) {
      await child(editor, 'open')
      return
    }
    await transaction(async () => {
      const template = current()
      await change('create', {
        template,
        approved: await approved(template),
        id: 'example-' + crypto.randomUUID(),
        title: workflow?.name || 'Example',
      })
      await child(editor, 'open')
    })
  }
  async function loadFile() {
    await transaction(async (_, path) => {
      await change('open', { path })
      closeLibrary()
    }, { choose: () => open({ ...filter, multiple: false }), replacing: true })
  }
  async function useLibrarySource(source: ExampleSource, templateOnly: boolean) {
    let destination: string | null = null
    await transaction(async () => {
      if (templateOnly) await change('load-template', { source, destination })
      else await change('open-library', { source })
      closeLibrary()
    }, { replacing: true, choose: async () => {
      if (!templateOnly) return ''
      const info = await invoke<{ needs_destination: boolean; id: string }>('example_library_template', { source })
      if (!info.needs_destination) return ''
      await message(t('libraryPermanentResources'))
      destination = await save({ ...templateFilter, defaultPath: info.id + '.json' })
      return destination
    } })
  }
  async function closeExample() {
    // The button disables while a transaction runs; a repeat activation
    // that still arrives must not start a second close or report busy.
    if (lock.current) return
    await transaction(async (draft) => {
      if (!workflow) throw Error(t('noTemplate'))
      try {
        // Resource discovery doesn't depend on which charts are saved.
        // Success closes a Workflow that needs no package resources and
        // keeps it as-is; only a Workflow that depends on the Example's
        // temporary execution files reports destination-required, with
        // the Example still intact.
        await change('close-example', { template: JSON.stringify(workflow), destination: null, approved: [] })
      } catch (problem) {
        // resource-missing: the Workflow still depends on staged files,
        // but one is gone or unusable. The Example is retained either
        // way; the same three choices apply, with wording that says the
        // file is missing instead of implying saving will preserve it.
        const missing = String(problem) === 'resource-missing'
        if (!missing && String(problem) !== 'destination-required') throw problem
        // Keeping such a Workflow requires saving it with permanent
        // copies of its resources, but closing must not force that save:
        // the user may instead discard the Workflow, or cancel and keep
        // everything. Unsaved Example edits were confirmed before the
        // probe above; restate that either closing choice discards them.
        const unsavedExample = !snapshot.current.saved || !!draft
        const buttons = {
          yes: t('closeExampleSaveAndKeep'),
          no: t('closeExampleDiscardWorkflow'),
          cancel: t('cancel'),
        }
        const choice = await message(
          t(missing ? 'closeExampleResourceMissing' : 'closeExampleResources')
            + (unsavedExample ? '\n\n' + t('closeExampleUnsavedChanges') : ''),
          { buttons },
        )
        if (choice === buttons.no || choice === 'No') {
          // Same reset as New Template: the blank Template is prepared
          // first and replace-template clears the Example and latest Run
          // only once it can be installed, so blank-creation and
          // replacement failures leave the Example and Workflow intact.
          if (!(await createBlankTemplate((runId) => change('replace-template', { run_id: runId }))))
            throw Error(t('closeExampleDiscardFailed'))
        } else if (choice === buttons.yes || choice === 'Yes') {
          await message(t('libraryPermanentResources'))
          const destination = await save({ ...templateFilter, defaultPath: snapshot.current.draft!.manifest.id + '.json' })
          if (!destination) throw cancelled
          const template = current()
          try {
            await change('close-example', { template, destination, approved: await approved(template) })
          } catch (problem) {
            // The staged file is still missing: saving published nothing
            // and the Example is unchanged, so say so plainly.
            if (String(problem) === 'resource-missing')
              throw Error(t('closeExampleResourceMissingSaveFailed'))
            throw problem
          }
        } else {
          // Cancel, Escape and closing the dialog all keep the Example,
          // Workflow, charts and latest Run unchanged.
          throw cancelled
        }
      }
      // The session change and any file writes have already committed.
      // Discarding already hid the reader through replace-template; a
      // failure there is retried below, so do not leave its error behind.
      show('')
      // Complete the window cleanup before unlocking and retry only the failed action.
      for (const closeWindow of [() => transitionViewer('hidden'), () => child(editor, 'close')]) {
        for (;;) {
          try {
            await closeWindow()
            break
          } catch (problem) {
            await waitForRetry(t('libraryCloseWindowsFailed') + ' ' + String(problem))
          }
        }
      }
    }, { closingExample: true })
  }
  async function exportHtml() {
    await transaction(async (draft, path) => {
      if (draft) await commit(draft, false)
      const template = draft ? snapshot.current.template! : current()
      const identities = workflow ? reconcileIdentities(identityRef.current, workflow) : identityRef.current
      const fields = { path, template, approved: await approved(template), identities }
      try {
        await change('export-html', { ...fields, overwrite: false })
      } catch (problem) {
        if (String(problem) !== 'destination-exists') throw problem
        if (!(await confirm(t('overwriteHtml') + '\n' + path))) throw cancelled
        await change('export-html', { ...fields, overwrite: true })
      }
      closeLibrary()
    }, { choose: () => save({
      filters: [{ name: 'HTML', extensions: ['html'] }],
      defaultPath: snapshot.current.draft!.manifest.id + '.html',
    }) })
  }
  function openLibrary(origin: 'header' | 'reader') {
    pendingLibraryFocus.current = false
    libraryOrigin.current = origin
    setLibrary(true)
  }
  function focusLibraryOrigin() {
    const origin = libraryOrigin.current === 'reader' ? readerLibraryButton.current : libraryButton.current
    const fallback = libraryOrigin.current === 'reader' ? libraryButton.current : readerLibraryButton.current
    // The original entry may be gone (Example closed, Template loaded,
    // reader hidden while the library was open); fall back to the other
    // entry, then the side tab. preventScroll keeps a Workflow scrolled
    // far down from jumping back to the header. An entry that still
    // exists but is temporarily disabled (a save/export/open transaction
    // is finishing) is not a reason to settle for the side tab: report
    // failure so the caller retries once the transaction unlocks and
    // focus returns to the original entry.
    const target = [origin, fallback]
      .find((element) => element?.isConnected && !element.disabled)
    if (target) {
      target.focus({ preventScroll: true })
      return true
    }
    if ([origin, fallback].some((element) => element?.isConnected)) return false
    const tab = sideTab.current
    if (tab?.isConnected && !tab.disabled) {
      tab.focus({ preventScroll: true })
      return true
    }
    return false
  }
  function closeLibrary() {
    // Unmount the modal before returning focus to its entry point;
    // focusing through a still-open modal dialog is not reliable. When a
    // transaction is still finishing (successful open/save/export) both
    // entries are disabled, so retry once it completes.
    flushSync(() => setLibrary(false))
    pendingLibraryFocus.current = !focusLibraryOrigin()
  }
  function focusDock() {
    const search = dockElement.current?.querySelector<HTMLInputElement>('input[type="search"]')
    if (search?.value) search.focus({ preventScroll: true })
    else collapseButton.current?.focus()
  }
  function continueReading() {
    if (modeRef.current === 'float') {
      setLibrary(false)
      return
    }
    if (modeRef.current === 'dock') {
      // Already docked: closing the library is the whole action, and it
      // must never toggle the reader away.
      flushSync(() => setLibrary(false))
      focusDock()
      return
    }
    setLibrary(false)
    focusReader.current = true
    void transitionViewer('dock').catch(e => { focusReader.current = false; fail(e) })
  }
  function expandReader() {
    focusReader.current = true
    void transitionViewer('dock').catch(e => { focusReader.current = false; fail(e) })
  }
  function collapseReader() {
    focusSideTab.current = true
    void transitionViewer('hidden').catch(e => { focusSideTab.current = false; fail(e) })
  }
  // Called after a Locate has switched tab and scrolled its target into
  // view. The docked reader is a fixed overlay: at wide widths the main
  // column shrinks beside it, but at narrow widths it extends underneath,
  // so a located step/tool can end up partly or fully covered. Collapse
  // only when the target actually overlaps the reader (the side tab and
  // the saved reading position restore it); a fully visible target and
  // a detached/hidden reader are left alone.
  function collapseIfObscuring(target: Locate) {
    if (modeRef.current !== 'dock') return
    const dock = dockElement.current
    const node = Array.from(document.querySelectorAll<HTMLElement>(`[data-example-${target.kind}]`))
      .find(item => item.getAttribute(`data-example-${target.kind}`) === target.id)
    if (!dock || !node) return
    const covered = node.getBoundingClientRect()
    const reader = dock.getBoundingClientRect()
    if (Math.min(covered.right, reader.right) > Math.max(covered.left, reader.left) &&
        Math.min(covered.bottom, reader.bottom) > Math.max(covered.top, reader.top)) collapseReader()
  }
  const events = useRef({
    submit: (s: Submission) => {},
    viewer: (action: { action: string; epoch: number }) => {},
    close: async () => {},
    locate: (_: { version: Snapshot['version']; target: Locate }) => {},
  })
  events.current = {
    submit(s) {
      if (s.action === 'status') {
        if (activeRequest.current === s.request) return
        const result = outcomes.current.find(item => item.request === s.request)
        if (result && same(result.version, snapshot.current.version)) {
          void emitTo(editor, 'example-finish', result).catch(fail)
        } else {
          // The submission itself may have been dropped. Reject any late
          // delivery at this revision before inviting the editor to retry.
          claim(s)
          void finish({ request: s.request, version: snapshot.current.version,
            message: t('stale'), completed: false, reset: false })
        }
        return
      }
      if (s.action === 'flush') {
        if (s.request === waiting.current?.id) waiting.current?.resolve(s)
        else if (s.request !== activeRequest.current)
          void emitTo(editor, 'example-finish', {
            request: s.request, version: snapshot.current.version,
            message: t('stale'), completed: false, reset: false,
          }).catch(fail)
        return
      }
      void transaction((draft) => commit(draft, s.action === 'save'), { submission: s })
    },
    viewer({ action, epoch }) {
      if (action === 'dock' || action === 'hide')
        void transitionViewer(action === 'dock' ? 'dock' : 'hidden', epoch).catch(fail)
    },
    locate({ version, target }) { locate(target, version) },
    async close() {
      if (!ready && initialization.current === 'failed' && !startupSnapshotReceived.current &&
          snapshot.current === empty && !lock.current && !blocked() && !running &&
          !detachedTemplate && !templateDirty && !charts.length && !includeCharts &&
          (workflow
            ? !!savedTemplate && workflow.name === 'Untitled' && !workflow.tool_instances.length &&
              !workflow.workflow.steps.length && !workflow.backgrounds?.length
            : failedInitialBlank() && !savedTemplate)) {
        // Startup could not establish its Example connection. An untouched
        // blank, or an explicitly failed blank request with no editable
        // work, can exit; a still-pending request cannot.
        // onCloseRequested already prevents default and owns reentry.
        await getCurrentWindow().destroy()
        return
      }
      await templateOperation('quit')
    },
  }
  useEffect(() => {
    if (!('__TAURI_INTERNALS__' in window)) return
    let done = false
    initialization.current = 'initializing'
    setConnectionError('')
    const regs = [
      listen<Submission>(
        'example-submit',
        (e) => {
          if (!done) events.current.submit(e.payload)
        },
        { target: 'main' },
      ),
      listen<{ action: string; epoch: number }>(
        'example-viewer-action',
        (e) => {
          if (!done) events.current.viewer(e.payload)
        },
        { target: 'main' },
      ),
      listen<{ version: Snapshot['version']; target: Locate }>('example-locate', e => { if (!done) events.current.locate(e.payload) }, { target: 'main' }),
      getCurrentWindow().onCloseRequested(async (e) => {
        e.preventDefault()
        if (done || pending.current) return
        pending.current = true
        try {
          await events.current.close()
        } catch (problem) {
          fail(problem)
        } finally {
          pending.current = false
        }
      }),
    ]
    void Promise.all(regs)
      .then(getSnapshot)
      .then((s) => {
        if (done) return
        startupSnapshotReceived.current = true
        const identities = startupIdentities(s, t('stale'))
        if (s.version.revision < snapshot.current.version.revision) throw Error(t('stale'))
        if (s.version.revision > snapshot.current.version.revision) {
          // Prepare the received draft before publishing its version. A
          // malformed snapshot must fail again on retry, not be skipped
          // because its version was already adopted before parsing.
          const value = s.template ? parseTemplateReply(s.template) : null
          const saved = value ? canonical(value) : ''
          if (value) {
            install(value, true)
            markExample(saved)
            markTemplate(saved)
            display(s.draft ? 'dock' : 'hidden')
          }
          snapshot.current = s
          recordIdentities(identities)
          set(s)
        }
        initialization.current = 'ready'
        setReady(true)
      })
      .catch((e) => {
        if (!done) {
          initialization.current = 'failed'
          setConnectionError(String(e))
        }
      })
    return () => {
      done = true
      regs.forEach((p) => void p.then((off) => off()).catch(() => {}))
    }
  }, [attempt])
  const active = !!state.draft
  useEffect(() => {
    if (mode === 'hidden' && active && focusSideTab.current) {
      focusSideTab.current = false
      sideTab.current?.focus()
    }
    if (mode === 'dock' && focusReader.current) {
      focusReader.current = false
      // The Viewer itself focuses its search box when restoring a search;
      // only move focus when it did not already land inside the reader.
      if (!dockElement.current?.contains(document.activeElement)) focusDock()
    }
  }, [mode, active])
  useEffect(() => {
    if (!pendingLibraryFocus.current || library || busy) return
    pendingLibraryFocus.current = !focusLibraryOrigin()
  }, [library, busy, mode, active])
  const libraryDisabled = !ready || busy || !workflow || detachedTemplate
  const docked = mode === 'dock' && !!applied
  const dock = docked ? (
    <aside ref={dockElement} className="ex-dock" style={{ width }}>
        <Viewer
          key={state.version.session}
          readingId={state.reading_id}
          view={{ draft: applied, version: state.version, references: referenceView, locate: target => locate(target) }}
          follow={follow}
          readerWidth={width}
          onReaderWidth={resize}
          tools={
            <>
              <button ref={readerLibraryButton} type="button" disabled={libraryDisabled}
                aria-label={dirty ? `${t('library')}, ${t('unsavedExample')}` : undefined}
                onClick={() => openLibrary('reader')}>
                {t('library')}
              </button>
              <button type="button"
                onClick={() =>
                  transitionViewer('float').catch(fail)
                }
              >
                {t('undock')}
              </button>
              <button ref={collapseButton} type="button" onClick={collapseReader}>{t('collapse')}</button>
            </>
          }
        />
    </aside>
  ) : mode === 'hidden' && active ? (
      <button ref={sideTab} type="button" className="ex-side-tab" onClick={expandReader}>
        {t('show')}
      </button>
    ) : null
  const header = (
    <div className="header-control">
      <span>{t('examples') + (dirty ? ' *' : '')}</span>
      <button ref={libraryButton} className="action-button" type="button"
        disabled={libraryDisabled}
        aria-label={dirty ? `${t('library')}, ${t('unsavedExample')}` : undefined}
        onClick={() => openLibrary('header')}>
        {t('library')}
      </button>
    </div>
  )
  const feedback = <>
    {connectionError && <p role="alert">
      <span>{connectionError}</span> <button onClick={() => {
        if (pending.current) return
        initialization.current = 'initializing'
        retry(n => n + 1)
      }}>{t('retry')}</button>
    </p>}
    {recoveryError && <p role="alert">
      <span>{recoveryError}</span> <button onClick={() => {
        const resume = recovery.current
        recovery.current = null
        setRecoveryError('')
        resume?.()
      }}>{t('retry')}</button>
    </p>}
    {error && <p role="alert">{error}</p>}
    {detachedTemplate && <p role="alert">{t('detachedTemplate')}</p>}
  </>
  return {
    header,
    dock,
    busy,
    ready,
    detachedTemplate,
    isBusy: () => lock.current || detachedTemplate,
    active,
    runVersion: active ? state.version : null,
    trackSteps,
    trackTools,
    collapseIfObscuring,
    identityForStep,
    followTarget,
    saveTemplate: () => templateOperation('save'),
    replaceTemplate: (operation: 'new' | 'open', replace: NonNullable<Parameters<typeof templateOperation>[1]>) =>
      templateOperation(operation, replace),
    markTemplate,
    templateDirty,
    // `disabled` is the main window's workflow-busy state. Each library
    // action keeps the availability it had in the old toolbar group, so
    // editing or reading the in-use Example stays possible while saving,
    // exporting and replacing it are blocked.
    status: (disabled: boolean) => (
      <>
        {library ? <Library close={closeLibrary} busy={busy}
          feedback={connectionError || recoveryError || error ? feedback : undefined}
          openFile={() => void loadFile().catch(fail)}
          useSource={(source, templateOnly) => void useLibrarySource(source, templateOnly).catch(fail)}
          current={active ? { title: state.draft!.manifest.title, dirty, viewer: mode } : null}
          createEditDisabled={!ready || busy || !workflow || (!active && disabled)}
          saveDisabled={!ready || busy || disabled || !active}
          exportDisabled={!ready || busy || disabled}
          continueDisabled={busy || !active || mode === 'float'}
          replacementDisabled={!ready || busy || disabled || !workflow}
          onCreateEdit={() => { setLibrary(false); void create().catch(fail) }}
          onSave={() => void transaction(async (draft) => {
            await commit(draft, true)
            closeLibrary()
          }).catch(fail)}
          onExport={() => void exportHtml().catch(fail)}
          onContinue={continueReading}
          onCloseExample={() => void closeExample().catch(fail)} /> : feedback}
        {!!state.warnings.length && (
          <details>
            <summary>
              {t('warnings')} ({state.warnings.length})
            </summary>
            {state.warnings.map((w, i) => (
              <p key={i}>{w}</p>
            ))}
          </details>
        )}
      </>
    ),
    style: docked ? { width: 'calc(100% - min(' + width + 'px, max(320px, 60vw)) - 40px)', marginLeft: 16 } : undefined,
  }
}
