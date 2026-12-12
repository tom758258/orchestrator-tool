import { allWorkflowSteps } from '../workflow'
import { useEffect, useRef, useState, useMemo } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { emitTo, listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { confirm, message, open, save } from '@tauri-apps/plugin-dialog'
import { savedChartsToPanels, type ChartPanel } from '../chartPanels'
import { templateDraftJson, workflowOnlyDraft, type WorkflowDraft } from '../templateDraft'
import { getSnapshot, same, useText, type Submission } from './bridge'
import { flatten, unpack, type Snapshot, type Wire } from './model'
import { Viewer } from './Viewer'
import './example.css'

const editor = 'example-editor',
  viewer = 'example-viewer'
const filter = { filters: [{ name: 'Example', extensions: ['example'] }] }
const empty: Snapshot = { version: { session: 0, revision: 0 }, draft: null, template: null, saved: true, warnings: [] }
const cancelled = Symbol('cancelled')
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
  install: (draft: WorkflowDraft, replace: boolean) => void,
) {
  const t = useText()
  const [state, set] = useState(empty)
  const [busy, setBusy] = useState(false)
  const [error, show] = useState('')
  const [mode, display] = useState<'dock' | 'float' | 'hidden'>('hidden')
  const [width, resize] = useState(440)
  const [savedTemplate, markTemplate] = useState('')
  const [baseline, markExample] = useState('')
  const lock = useRef(false)
  const waiting = useRef<{ id: string; resolve: (s: Submission) => void } | null>(null)
  const snapshot = useRef(empty)
  const pending = useRef(false)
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
  const retired = useRef(new Set<string>())
  const [removed, setRemoved] = useState(false)
  useEffect(() => {
    if (!applied || !workflow) return
    const step = new Set(allWorkflowSteps(workflow.workflow.steps).map((s) => s.id))
    const tool = new Set(workflow.tool_instances.map((s) => s.id))
    for (const i of applied.document.identities) {
      if (i.target && !(i.kind === 'step' ? step : tool).has(i.target)) retired.current.add(i.id)
    }
    setRemoved(retired.current.size > 0)
  }, [applied, workflow])
  useEffect(() => {
    if (state.draft && '__TAURI_INTERNALS__' in window) void emitTo(editor, 'example-running', running).catch(fail)
  }, [running, state.version.session])
  const dirty = !!state.draft && (!state.saved || signature !== baseline || removed)
  const templateDirty = !!savedTemplate && signature !== savedTemplate
  function fail(e: unknown) {
    if (e !== cancelled) show(String(e))
  }
  const child = (label: string, action: string) => invoke<boolean>('example_window', { label, action, title: t(label) })
  async function approved(template: string) {
    const paths = await invoke<string[]>('example_dependencies', { version: snapshot.current.version, template })
    if (paths.length && !(await confirm(t('import') + '\n\n' + paths.join('\n')))) throw cancelled
    return paths
  }
  async function change(action: string, fields: object = {}) {
    const next = await invoke<Snapshot>('example_change', {
      version: snapshot.current.version,
      change: { action, ...fields },
    })
    if (action === 'extract') return
    retired.current.clear()
    setRemoved(false)
    snapshot.current = next
    set(next)
    if (next.template && action !== 'save') {
      const value = JSON.parse(next.template) as WorkflowDraft
      install(value, action === 'open')
      const updated = canonical(value)
      markExample(updated)
      if (action === 'open' || !templateDirty) markTemplate(updated)
    }
    if (action === 'open') display('dock')
    if (action === 'clear') display('hidden')
  }
  async function flush() {
    if (!state.draft || !(await child(editor, 'exists'))) return null
    const id = crypto.randomUUID()
    return new Promise<Submission>((resolve, reject) => {
      const timer = setTimeout(() => {
        waiting.current = null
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
        waiting.current = null
        reject(e)
      })
    })
  }
  // Freeze the editor for main-window replacements and saves. A failed
  // replacement releases the editor with its exact pending draft intact.
  async function transaction(task: (draft: Wire | null) => Promise<void>, submission?: Submission) {
    if (lock.current || blocked()) {
      show(t('busy'))
      if (submission)
        await emitTo(editor, 'example-finish', { revision: snapshot.current.version.revision, message: t('busy') })
      return
    }
    lock.current = true
    setBusy(true)
    show('')
    let reason = '',
      reset = false,
      completed = false
    const before = snapshot.current.version
    try {
      const s = submission ?? (await flush())
      if (s && !same(s.version, snapshot.current.version)) throw Error(t('stale'))
      let draft = s?.draft ?? null
      if (!submission && draft) {
        const result = await message(t('pending'), {
          buttons: { yes: t('apply'), no: t('discard'), cancel: t('cancel') },
        })
        if (result === t('discard') || result === 'No') {
          draft = null
          reset = true
        } else if (result !== t('apply') && result !== 'Yes') throw cancelled
      }
      await task(draft)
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
          localStorage.removeItem('example-reading-' + before.session)
        } catch {
          /* Storage may be disabled. */
        }
        if (mode === 'float') await child(viewer, 'close').catch(fail)
        if (!snapshot.current.draft) await child(editor, 'close').catch(fail)
      }
      if (before.session || submission)
        await emitTo(editor, 'example-finish', { revision: after.revision, message: reason, reset, completed }).catch(
          fail,
        )
      if (after.revision !== before.revision) await emitTo(viewer, 'example-update', after).catch(fail)
      lock.current = false
      setBusy(false)
    }
  }
  async function commit(draft: Wire | null, write: boolean) {
    const template = current()
    const data = draft ?? snapshot.current.draft
    if (!data) throw Error(t('noTemplate'))
    if (
      !includeCharts &&
      flatten(unpack(data).document.components).some((b) => b.block.content.type === 'chart-reference') &&
      !(await confirm(t('chartWarning')))
    )
      throw cancelled
    if (
      draft &&
      Object.entries(draft.files).some(
        ([key, f]) => f.binding != null && snapshot.current.draft?.files[key]?.token !== f.token,
      ) &&
      !(await confirm(t('executionChange')))
    )
      throw cancelled
    if (retired.current.size && !(await confirm(t('identityWarning')))) throw cancelled
    if (draft || signature !== baseline || retired.current.size)
      await change('apply', {
        template,
        draft: data,
        retired: [...retired.current],
        approved: await approved(template),
      })
    if (write) {
      const path = await save({ ...filter, defaultPath: snapshot.current.draft!.manifest.id + '.example' })
      if (!path) throw cancelled
      try {
        await change('save', { path, overwrite: false })
      } catch (e) {
        if (String(e) !== 'destination-exists' || !(await confirm(t('overwrite') + '\n' + path))) throw e
        await change('save', { path, overwrite: true })
      }
    }
  }
  async function discard(draft: Wire | null) {
    if (draft) await commit(draft, false)
    if ((dirty || draft || templateDirty) && !(await confirm(t('discardAll')))) throw cancelled
  }
  async function replaceTemplate(replace: () => Promise<boolean>) {
    if (!state.draft) {
      await replace()
      return
    }
    await transaction(async (draft) => {
      await discard(draft)
      if (!(await replace())) throw cancelled
      await change('clear')
    })
  }
  async function exportTemplate(path: string) {
    const template = current()
    await change('extract', { path, template, approved: await approved(template) })
    markTemplate(template)
    return template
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
  async function load() {
    const path = await open({ ...filter, multiple: false })
    if (!path) return
    await transaction(async (draft) => {
      await discard(draft)
      await change('open', { path })
    })
  }
  async function toggle() {
    if (mode === 'float') {
      display('hidden')
      await child(viewer, 'close')
      return
    }
    display(mode === 'hidden' ? 'dock' : 'hidden')
  }
  const events = useRef({ submit: (s: Submission) => {}, close: async () => false })
  events.current = {
    submit(s) {
      if (s.action === 'flush') {
        if (s.request === waiting.current?.id) waiting.current?.resolve(s)
        return
      }
      void transaction((draft) => commit(draft, s.action === 'save'), s)
    },
    async close() {
      if (!state.draft) return true
      let ok = false
      await transaction(async (draft) => {
        await discard(draft)
        await change('clear')
        ok = true
      })
      return ok
    },
  }
  useEffect(() => {
    if (!('__TAURI_INTERNALS__' in window)) return
    let done = false
    const regs = [
      listen<Submission>(
        'example-submit',
        (e) => {
          if (!done) events.current.submit(e.payload)
        },
        { target: 'main' },
      ),
      listen(
        'example-redock',
        () => {
          if (!done) display((old) => (old === 'float' ? 'dock' : old))
        },
        { target: 'main' },
      ),
      getCurrentWindow().onCloseRequested(async (e) => {
        if (done || pending.current) {
          e.preventDefault()
          return
        }
        pending.current = true
        try {
          if (!(await events.current.close())) e.preventDefault()
        } finally {
          pending.current = false
        }
      }),
    ]
    void Promise.all(regs)
      .then(getSnapshot)
      .then((s) => {
        if (!done && s.version.revision > snapshot.current.version.revision) {
          snapshot.current = s
          set(s)
          if (s.template) {
            const value = JSON.parse(s.template)
            install(value, true)
            markExample(canonical(value))
            markTemplate(canonical(value))
            display('dock')
          }
        }
      })
      .catch(fail)
    return () => {
      done = true
      regs.forEach((p) => void p.then((off) => off()))
    }
  }, [])
  const active = !!state.draft
  const dock =
    mode === 'dock' && applied ? (
      <aside className="ex-dock" style={{ width }}>
        <Viewer
          key={state.version.session}
          view={{ draft: applied, version: state.version }}
          tools={
            <>
              <button
                onClick={() =>
                  child(viewer, 'open')
                    .then(() => display('float'))
                    .catch(fail)
                }
              >
                {t('undock')}
              </button>
              <button onClick={() => display('hidden')}>{t('collapse')}</button>
              <input
                type="range"
                min={300}
                max={900}
                aria-label={t('width')}
                value={width}
                onChange={(e) => resize(+e.target.value)}
              />
            </>
          }
        />
      </aside>
    ) : null
  function buttons(disabled: boolean) {
    return (
      <div className="template-actions" role="group" aria-label={t('example')}>
        <span className="toolbar-group-label">
          {t('example')} {state.draft?.manifest.title} {dirty ? '*' : ''}
        </span>
        <div className="template-action-buttons">
          <button
            className="action-button"
            disabled={busy || !workflow || (!active && disabled)}
            onClick={() => create().catch(fail)}
          >
            {t(active ? 'edit' : 'create')}
          </button>
          <button className="action-button" disabled={busy || disabled || !workflow} onClick={() => load().catch(fail)}>
            {t('load')}
          </button>
          <button
            className="action-button"
            disabled={busy || disabled || !active}
            onClick={() => transaction((d) => commit(d, true))}
          >
            {t('save')}
          </button>
          <button
            className="action-button"
            disabled={!active}
            aria-pressed={mode !== 'hidden'}
            onClick={() => toggle().catch(fail)}
          >
            {t('show')}
          </button>
        </div>
      </div>
    )
  }
  return {
    buttons,
    dock,
    busy,
    active,
    exportTemplate,
    replaceTemplate,
    markTemplate,
    templateDirty,
    status: (
      <>
        {error && <p role="alert">{error}</p>}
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
    style: dock ? { width: 'calc(100% - min(' + width + 'px, max(320px, 60vw)) - 40px)', marginLeft: 16 } : undefined,
  }
}
