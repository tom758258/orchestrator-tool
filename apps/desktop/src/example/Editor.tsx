import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  DndContext,
  PointerSensor,
  pointerWithin,
  useDraggable,
  useDroppable,
  useSensor,
  useSensors,
  type DragEndEvent,
} from '@dnd-kit/core'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { message } from '@tauri-apps/plugin-dialog'
import { listen } from '@tauri-apps/api/event'
import { useText, upload, isImage, getSnapshot, same, useFilePicker, type Finish } from './bridge'
import {
  acceptApplied,
  assetKeyForToken,
  children,
  duplicate,
  edit,
  fileKey,
  find,
  flatten,
  imageExtension,
  kinds,
  make,
  pack,
  pasteAsset,
  place,
  start,
  travel,
  unpack,
  validExampleLanguage,
  type Asset,
  type Block,
  type Draft,
  type Kind,
  type Position,
  type Snapshot,
  type Version,
  type History,
} from './model'
import { BlockView, Viewer, blockCommonStyle } from './Viewer'
import { Inspector, Inline, type Change } from './Inspector'
import { Resources } from './Resources'
import { clipboardMarker, isClipboardMarker, pasteIntent, type PasteScope } from './clipboard'
import { hasPasteText } from './RichEditor'
import { isReference, referenceTargets } from './referenceModel'
import { GraphicEditor, isGraphicClipboardMarker, type GraphicClipboard } from './GraphicEditor'
import {
  canAddGraphicObjects,
  findGraphic,
  graphicAssets,
  graphicCount,
  graphicImageInitialSize,
  graphicScopeTransform,
  makeGraphicObject,
  remapGraphicAssets,
  translateMatrix,
} from './graphic'

function Drag({ id, children, onClick }: { id: string; children: ReactNode; onClick?: () => void }) {
  const { attributes, listeners, setNodeRef, isDragging } = useDraggable({ id })
  return (
    <button
      ref={setNodeRef}
      className="ex-grip"
      style={{ opacity: isDragging ? 0.45 : 1 }}
      {...attributes}
      {...listeners}
      onClick={onClick}
    >
      {children}
    </button>
  )
}
function Slot({ parent, index }: { parent: string; index: number }) {
  const { isOver, setNodeRef } = useDroppable({ id: 'slot:' + parent + ':' + index, data: { parent, index } })
  return <div className={'ex-slot' + (isOver ? ' over' : '')} ref={setNodeRef} />
}

let copied: { block: Block; session: number; request: string; files: Record<string, Asset> } | undefined
const inputTarget = (target: EventTarget | null) =>
  target instanceof Element && target.closest('input,textarea,select,[contenteditable=true]')
const componentTarget = (target: EventTarget | null) =>
  target instanceof Element && target.closest('.ex-center,.ex-tree,[role="menu"]')
export default function Editor({ initial }: { initial: Snapshot }) {
  const t = useText()
  const [snapshot, setSnapshot] = useState(initial)
  const { version } = snapshot
  const [history, setHistory] = useState(() => start(unpack(initial.draft!)))
  const historyRef = useRef(history)
  function setHistoryNow(next: History | ((h: History) => History)) {
    const value = typeof next === 'function' ? next(historyRef.current) : next
    historyRef.current = value
    setHistory(value)
  }
  const draft = history.current
  const [selected, select] = useState('')
  const [graphicSelection, setGraphicSelection] = useState<{ blockId: string; ids: string[] }>({ blockId: '', ids: [] })
  const [graphicClipboard, setGraphicClipboard] = useState<GraphicClipboard | null>(null)
  const [error, setError] = useState('')
  const composing = useRef(false)
  const [busy, setBusy] = useState(false)
  const busyRef = useRef(true)
  const [ready, setReady] = useState(false)
  const [attempt, retry] = useState(0)
  const pendingSubmit = useRef<{ request: string; version: Version } | null>(null)
  const returnFocus = useRef<{
    version: Version; origin: Element | null; element?: HTMLElement; id?: string; onlyIfLost?: boolean; inResources?: boolean
  } | null>(null)
  const [focusReceipt, requestFocus] = useState(0)
  const canvas = useRef<HTMLDivElement>(null)
  const editorRoot = useRef<HTMLElement>(null)
  function working(value: boolean, restoreFocus = false) {
    if (value && !restoreFocus) returnFocus.current = null
    busyRef.current = value
    setBusy(value)
  }
  const [running, setRunning] = useState(false)
  const runningRef = useRef(false)
  const closeAfterApply = useRef(false)
  const [preview, setPreview] = useState(false)
  const [resources, setResources] = useState(false)
  const authoring = useRef(true)
  authoring.current = !resources && !preview
  const [menu, setMenu] = useState<{ x: number; y: number }>()
  const [dragging, drag] = useState(false)
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 5 } }))
  const rows = flatten(draft.document.components)
  const row = rows.find((r) => r.block.id === selected)
  const block = row?.block
  const view = { version, draft, references: snapshot.reference_view }
  const applied = useMemo(() => JSON.stringify(unpack(snapshot.draft!)), [snapshot])
  const dirty = JSON.stringify(draft) !== applied
  const clipboardFailure = useRef<string | null>(null)
  const fail = (e: unknown) => {
    clipboardFailure.current = null
    setError(String(e))
  }
  const failClipboard = (e: unknown) => {
    clipboardFailure.current = String(e)
    setError(String(e))
  }
  // Native events and delayed asset replies can precede the next render.
  // Publish the applied revision before unlocking the editor.
  const current = useRef(initial)
  const { chooseFile, cancelFilePicker } = useFilePicker()
  function preserveFocus() {
    const active = document.activeElement
    const element = active instanceof HTMLElement && active.closest('[role="menu"]')
      ? document.getElementById('edit-' + selected) : active
    returnFocus.current = {
      element: element instanceof HTMLElement && active?.closest('.ex-editor') ? element : undefined,
      origin: active,
      version,
    }
  }
  // Resolve focus against the committed, unlocked DOM. An async import
  // cannot focus an inert canvas, and a removed component cannot receive
  // the next shortcut. Do not steal focus from a newly chosen control.
  useLayoutEffect(() => {
    const saved = returnFocus.current
    if (!saved) return
    if (resources !== !!saved.inResources || preview || !same(version, saved.version)) {
      returnFocus.current = null
      return
    }
    if (busy) return
    returnFocus.current = null
    const active = document.activeElement
    const lost = active === document.body || !active?.isConnected ||
      (active === saved.origin && active.matches(':disabled'))
    if (saved.id === undefined) {
      if (saved.element?.isConnected && lost)
        saved.element.focus({ preventScroll: true })
      return
    }
    if (!lost && (saved.onlyIfLost || active !== saved.origin)) return
    const node = (saved.id ? document.getElementById('edit-' + saved.id) : null) ?? canvas.current ?? editorRoot.current
    node?.focus({ preventScroll: true })
    if (saved.id && !saved.onlyIfLost) node?.scrollIntoView?.({ block: 'nearest' })
  }, [busy, resources, preview, version, focusReceipt])
  useEffect(() => cancelFilePicker(), [version.session, version.revision, resources, preview, cancelFilePicker])

  const observed = useRef({ session: version.session, through: 0 })
  const [assetReceipt, setAssetReceipt] = useState(0)
  function observeTokens(...tokens: number[]) {
    if (!tokens.length || !same(version, current.current.version)) return
    observed.current = {
      session: version.session,
      through: Math.max(observed.current.session === version.session ? observed.current.through : 0, ...tokens),
    }
    // A failed edit may leave history unchanged and busy updates may batch.
    // Schedule the existing retain effect for the receipt itself.
    setAssetReceipt((receipt) => receipt + 1)
  }
  useEffect(() => {
    const tokens = new Set<number>()
    for (const item of [draft, ...history.past, ...history.future])
      Object.values(item.files).forEach((f) => tokens.add(f.token))
    if (copied?.session === version.session) Object.values(copied.files).forEach((f) => tokens.add(f.token))
    if (graphicClipboard && same(graphicClipboard.version, version))
      Object.values(graphicClipboard.files).forEach((f) => tokens.add(f.token))
    const through = Math.max(observed.current.session === version.session ? observed.current.through : 0, ...tokens)
    observed.current = { session: version.session, through }
    const id = setTimeout(() => {
      if (busyRef.current || !same(version, current.current.version)) return
      void invoke('example_retain', { version, through, tokens: [...tokens] }).catch((e) => {
        // An earlier cleanup may arrive after a successful apply or save.
        if (same(version, current.current.version)) fail(e)
      })
    }, 300)
    return () => clearTimeout(id)
  }, [history, version, busy, assetReceipt, graphicClipboard])

  function commitPendingField() {
    // A main-window flush or native close need not click a control in
    // this window. Finish a pending number edit before reading the draft.
    const field = document.activeElement
    if (field instanceof HTMLInputElement && field.hasAttribute('data-example-commit-on-blur'))
      field.blur()
  }
  async function submit(action: string, request: string = crypto.randomUUID(), close = false) {
    const state = current.current
    if (busyRef.current || composing.current) return
    commitPendingField()
    const draft = historyRef.current.current
    if (action !== 'flush' && !validExampleLanguage(draft.manifest.language)) {
      fail(t('invalidLanguage'))
      return
    }
    const dirty = JSON.stringify(draft) !== JSON.stringify(unpack(state.draft!))
    pendingSubmit.current = { request, version: state.version }
    closeAfterApply.current = close
    working(true)
    setError('')
    try {
      await invoke('example_submit', {
        version: state.version,
        action,
        request,
        draft: dirty ? pack(draft) : null,
      })
    } catch (e) {
      // Rejection does not prove the event was never delivered. Keep the
      // request and lock until the main window reports its outcome; the
      // existing status check can recover a lost submit or finish reply.
      if (pendingSubmit.current?.request === request) fail(e)
    }
  }
  // A lost completion must not strand the editor. Only ask about the
  // original request, never repeat a write or infer success from a timeout.
  useEffect(() => {
    if (!busy || !pendingSubmit.current) return
    const check = () => {
      const pending = pendingSubmit.current
      if (pending) void invoke('example_submit', { ...pending, action: 'status', draft: null }).catch(fail)
    }
    window.addEventListener('focus', check)
    const timer = window.setInterval(check, 5000)
    return () => {
      window.removeEventListener('focus', check)
      window.clearInterval(timer)
    }
  }, [busy])
  useEffect(() => {
    let closed = false
    setError('')
    let runSequence = 0
    let active: boolean | undefined
    let failed = false
    function updateRun(value: boolean) {
      if (closed || active === value) return
      if (active !== undefined) setHistoryNow((h) => start(h.current))
      active = value
      runningRef.current = value
      setRunning(value)
    }
    async function refreshRun() {
      const sequence = ++runSequence
      const value = await invoke<boolean>('example_running')
      if (sequence === runSequence) updateRun(value)
    }
    const recheck = () => { void refreshRun().catch((e) => { if (!closed) fail(e) }); void refreshReferences() }
    const runListener = listen<boolean>(
      'example-running',
      (e) => {
        ++runSequence
        updateRun(e.payload)
      },
      { target: 'example-editor' },
    )
    // Reference projections are metadata, never a replacement for the
    // current teaching draft or its applied revision.
    async function refreshReferences() {
      try {
        const next = await getSnapshot()
        if (!closed) setSnapshot((old) =>
          same(old.version, next.version) &&
          (next.reference_sequence ?? 0) >= (old.reference_sequence ?? 0)
            ? { ...old, execution_references: next.execution_references,
                pending_execution_references: next.pending_execution_references,
                reference_sequence: next.reference_sequence, reference_view: next.reference_view }
            : old,
        )
      } catch (e) {
        if (!closed) fail(e)
      }
    }
    const referenceListener = listen<Version>('example-references', () => {
      if (closed) return
      recheck()
    }, {
      target: 'example-editor',
    })
    const registrations = [
      runListener,
      referenceListener,
      listen<string>(
        'example-flush',
        (e) => {
          if (!closed) void submit('flush', e.payload)
        },
        { target: 'example-editor' },
      ),
      listen<Finish>(
        'example-finish',
        async ({ payload }) => {
          const pending = pendingSubmit.current
          if (closed || !pending || payload.request !== pending.request ||
              !same(pending.version, current.current.version)) return
          // Claim this completion before awaiting the snapshot so duplicates
          // cannot finish the same transaction twice or unlock a later import.
          pendingSubmit.current = null
          try {
            const next = await getSnapshot()
            if (closed || !next.draft) return
            if (!same(next.version, payload.version) || next.version.revision < pending.version.revision)
              throw Error(t('stale'))
            if (next.version.session !== current.current.version.session || payload.reset) {
              setHistoryNow(start(unpack(next.draft)))
              setGraphicClipboard(null)
              select('')
              setResources(false)
              setPreview(false)
            } else if (next.version.revision !== current.current.version.revision) {
              const applied = unpack(next.draft)
              const previousApplied = unpack(current.current.draft!)
              setHistoryNow((h) => acceptApplied(h, applied, previousApplied))
            }
            setSnapshot((old) =>
              same(old.version, next.version) && (old.reference_sequence ?? 0) > (next.reference_sequence ?? 0)
                ? { ...next, pending_execution_references: old.pending_execution_references,
                    reference_sequence: old.reference_sequence, reference_view: old.reference_view }
                : next,
            )
            current.current = next
            setError(payload.message ?? '')
            if (closeAfterApply.current && payload.completed) await closeEditor()
          } catch (e) {
            // If the snapshot could not be read, retry the same receipt.
            pendingSubmit.current = pending
            fail(e)
          } finally {
            if (!pendingSubmit.current) {
              closeAfterApply.current = false
              working(false)
            }
          }
        },
        { target: 'example-editor' },
      ),
      getCurrentWindow().onCloseRequested(async (e) => {
        e.preventDefault()
        if (closed) return
        if (failed) return closeEditor()
        if (busyRef.current || composing.current) return
        commitPendingField()
        working(true)
        try {
          if (JSON.stringify(historyRef.current.current) !== JSON.stringify(unpack(current.current.draft!))) {
            const buttons = { yes: t('apply'), no: t('discard'), cancel: t('cancel') }
            const result = await message(t('pending'), { buttons })
            if (result === buttons.yes || result === 'Yes') {
              working(false)
              await submit('apply', undefined, true)
              return
            }
            if (result !== buttons.no && result !== 'No') return
          }
          await closeEditor()
        } catch (e) {
          fail(e)
        } finally {
          if (!pendingSubmit.current) working(false)
        }
      }),
    ]
    // No editable draft until the close guard and all submission handlers
    // are installed. A retry always reads a fresh snapshot after subscribing.
    void Promise.all(registrations).then(async () => {
      if (closed) return
      window.addEventListener('focus', recheck)
      const [next] = await Promise.all([getSnapshot(), refreshRun()])
      if (closed) return
      if (!next.draft || next.version.revision < current.current.version.revision) throw Error(t('stale'))
      if (!same(current.current.version, next.version)) setHistoryNow(start(unpack(next.draft)))
      setSnapshot((old) =>
        same(old.version, next.version) && (old.reference_sequence ?? 0) > (next.reference_sequence ?? 0)
          ? old : next,
      )
      current.current = next
      working(false)
      setReady(true)
    }).catch((e) => {
      failed = true
      if (!closed) fail(e)
    })
    return () => {
      closed = true
      window.removeEventListener('focus', recheck)
      registrations.forEach((p) => void p.then((off) => off()).catch(() => {}))
    }
  }, [attempt])
  async function closeEditor() {
    // Native cleanup follows Destroyed. A failed close keeps history usable.
    await invoke('example_close').catch(fail)
  }
  function update(next: History) {
    setHistoryNow(next)
    setError('')
  }
  const change = (fn: Parameters<Change>[0], group?: string) => {
    try {
      update(edit(historyRef.current, fn, group, composing.current))
      return true
    } catch (e) {
      fail(e)
      return false
    }
  }
  function focus(id: string, onlyIfLost = false) {
    if (!onlyIfLost) select(id)
    returnFocus.current = {
      id, version, origin: returnFocus.current ? returnFocus.current.origin : document.activeElement,
      onlyIfLost, inResources: onlyIfLost && resources,
    }
    requestFocus(n => n + 1)
  }
  function setComposition(active: boolean) {
    if (active && !composing.current)
      setHistoryNow((h) => ({ ...h, group: undefined, time: undefined }))
    composing.current = active
  }
  function stepHistory(redo: boolean) {
    if (busyRef.current || preview || composing.current) return
    const next = travel(historyRef.current, redo)
    if (next === historyRef.current) return
    const remaining = flatten(next.current.document.components)
    const removed = !!selected && !remaining.some(({ block }) => block.id === selected)
    const active = document.activeElement
    if (removed) select('')
    if (active === document.body || active?.closest('.ex-editor'))
      focus(resources || removed ? '' : selected, true)
    update(next)
  }
  function insertion(): Position {
    const kids = block && children(block)
    if (kids) return { parent: block!.id, index: kids.length }
    return row ? { parent: row.parent, index: row.index + 1 } : { parent: '', index: rows.length }
  }
  function insert(b: Block, target = insertion(), asset?: [string, Asset]) {
    const inserted = change((d) => {
      if (asset) d.files[asset[0]] = asset[1]
      place(d, b, target)
    })
    if (inserted) {
      focus(b.id)
      setResources(false)
    }
    return inserted
  }
  function insertFile(key: string, image: boolean, asset?: Asset, target?: Position) {
    const b = make(image ? 'image' : 'file-attachment')
    Object.assign(b.content.props, image ? { asset: key } : { file: key })
    return insert(b, target, asset ? [key, asset] : undefined)
  }
  async function importFile(file: File, image: boolean, target?: Position, name = file.name, fromPaste = false) {
    if (busyRef.current) return
    if (fromPaste) target ??= insertion()
    preserveFocus()
    working(true, true)
    try {
      const key = fileKey(name, draft)
      const asset = await upload(file, key, image, version)
      // Observe even if placement is rejected and no history entry is made.
      observeTokens(asset.token)
      if (fromPaste && !pasteContextCurrent()) return
      insertFile(key, image, asset, target)
    } catch (e) {
      fail(e)
    } finally {
      working(false)
    }
  }
  // enteredId is the group the user has entered in the graphic editor, when
  // it reports one; imported objects then land in that group at the same
  // world position as a root import. Without it they land at the root.
  async function importGraphicFile(
    file: File,
    blockId: string,
    target: 'object' | 'background',
    enteredId?: string,
  ) {
    if (busyRef.current || !isImage(file.name)) return
    preserveFocus()
    working(true, true)
    try {
      await insertGraphicImage(file, blockId, target, enteredId)
    } catch (e) {
      fail(e)
    } finally {
      working(false)
    }
  }
  // Both WebView File pastes and the native PNG fallback use this same
  // controlled import transaction. The caller owns busy/focus handling.
  async function insertGraphicImage(
    file: File,
    blockId: string,
    target: 'object' | 'background',
    enteredId?: string,
  ) {
    if (!pasteContextCurrent() || !isImage(file.name)) return
    // Reject oversize files before any decode. The controlled Core upload
    // then enforces the 16-million-pixel limit from the image header, so
    // the bitmap decode below only runs on an accepted, bounded image.
    if (file.size > 20 * 1024 * 1024) {
      fail(Error(t('graphicImageSizeLimit')))
      return
    }
    const canvasBlock = flatten(draft.document.components).find(({ block: b }) => b.id === blockId)?.block
    if (canvasBlock?.content.type === 'graphic-canvas') {
      if (target === 'background' && canvasBlock.content.props.background?.locked) {
        fail(Error(t('graphicBackgroundLockedError')))
        return
      }
      if (target === 'object' && graphicCount(canvasBlock.content.props.objects) >= 1000) {
        fail(Error(t('graphicLimit')))
        return
      }
    }
    const key = fileKey(file.name, draft)
    const asset = await upload(file, key, true, version)
    observeTokens(asset.token)
    if (!pasteContextCurrent()) return
    let width = 320
    let height = 240
    try {
      const bitmap = await createImageBitmap(file)
      width = bitmap.width
      height = bitmap.height
      bitmap.close()
    } catch { /* Keep the default size; Core already accepted the image. */ }
    if (!pasteContextCurrent()) return
    const size = graphicImageInitialSize(width, height)
    const object = makeGraphicObject(
      {
        type: 'image',
        props: {
          asset: key,
          ...size,
        },
      },
      translateMatrix(24, 24),
    )
    change((d) => {
      const targetBlock = find(d, blockId)
      if (targetBlock.content.type !== 'graphic-canvas') throw Error(t('stale'))
      const props = targetBlock.content.props
      if (target === 'background') {
        if (props.background?.locked)
          throw Error(t('graphicBackgroundLockedError'))
        props.mode = 'annotation'
        props.background = {
          asset: key,
          fit: props.background?.fit ?? 'contain',
          locked: true,
        }
      } else {
        if (!canAddGraphicObjects(props, [object])) throw Error(t('graphicLimit'))
        const local = graphicScopeTransform(props, enteredId, object.transform)
        if (!local) throw Error(t('graphicGroupTransform'))
        object.transform = local
        const entered = enteredId ? findGraphic(props, enteredId) : undefined
        if (entered && entered.object.shape.type === 'group')
          entered.object.shape.props.children.push(object)
        else props.objects.push(object)
      }
      d.files[key] = asset
    })
  }
  function pickGraphicFile(blockId: string, target: 'object' | 'background', enteredId?: string) {
    if (busyRef.current || !same(version, current.current.version)) return
    const canvasBlock = flatten(draft.document.components).find(({ block: b }) => b.id === blockId)?.block
    if (
      target === 'background' &&
      canvasBlock?.content.type === 'graphic-canvas' &&
      canvasBlock.content.props.background?.locked
    ) {
      fail(Error(t('graphicBackgroundLockedError')))
      return
    }
    try {
      chooseFile('.jpg,.jpeg,.png,.bmp,.gif,.webp', (file) => {
        // The import target belongs to the draft that opened the picker.
        if (!same(version, current.current.version) || draft !== historyRef.current.current) return
        void importGraphicFile(file, blockId, target, enteredId)
      })
    } catch (e) {
      fail(e)
    }
  }
  function pasteContextCurrent() {
    return authoring.current && same(version, current.current.version) && draft === historyRef.current.current
  }
  const clipboardMatches = (request: string) =>
    invoke<boolean>('example_clipboard_marker', { version, request, write: false })
  async function pasteMissingImage(
    allowComponent: boolean,
    probeMarker: boolean,
    graphic?: { blockId: string; enteredId?: string },
  ) {
    if (busyRef.current) return
    const target = insertion()
    const source = copied
    preserveFocus()
    working(true, true)
    try {
      // An empty WebView event is not proof of either a component or an image.
      // Check the exact current OS marker before considering the PNG fallback.
      if (probeMarker && source && await clipboardMatches(source.request)) {
        if (!pasteContextCurrent()) return
        if (graphic) failClipboard(t('graphicPasteDocument'))
        else if (allowComponent) await pasteCopied(source, target)
        return
      }
      if (!pasteContextCurrent()) return
      const bytes = await invoke<ArrayBuffer>('example_clipboard_image', { version })
      if (!pasteContextCurrent()) return
      if (bytes?.byteLength) {
        if (graphic) {
          await insertGraphicImage(new File([bytes], 'clipboard.png', { type: 'image/png' }),
            graphic.blockId, 'object', graphic.enteredId)
          return
        }
        const key = fileKey('clipboard.png', draft)
        const asset = await upload(new Uint8Array(bytes), key, true, version)
        observeTokens(asset.token)
        if (!pasteContextCurrent()) return
        insertFile(key, true, asset, target)
      }
    } catch (e) {
      fail(e)
    } finally {
      working(false)
    }
  }
  function add(kind: Kind, target = insertion()) {
    if (kind === 'image' || kind === 'file-attachment') {
      const image = kind === 'image'
      if (busyRef.current || !same(version, current.current.version)) return
      try {
        chooseFile(image ? '.jpg,.jpeg,.png,.bmp,.gif,.webp' : '', (file) => {
          // The insertion target belongs to the draft that opened the picker.
          if (!same(version, current.current.version) || draft !== historyRef.current.current) return
          void importFile(file, image, target)
        })
      } catch (e) {
        fail(e)
      }
    } else {
      const b = make(kind)
      if (b.content.type === 'heading') b.content.props.text = t(kind)
      if (b.content.type === 'step-reference' || b.content.type === 'tool-reference' || b.content.type === 'chart-reference') {
        const choice = referenceTargets(snapshot.reference_view, b.content.type === 'step-reference' ? 'step' : b.content.type === 'tool-reference' ? 'tool' : 'chart')[0]
        if (!choice) { fail(t(b.content.type === 'chart-reference' ? 'noChartReferenceTarget' : 'noReferenceTarget')); return }
        if (b.content.type === 'chart-reference') b.content.props.chart_id = choice.id
        else b.content.props.identity = choice.id
      }
      insert(b, target)
    }
  }
  function move(id: string, to?: Position) {
    if (change((d) => place(d, id, to))) focus(to ? id : '')
  }
  function drop(e: DragEndEvent) {
    drag(false)
    const to = e.over?.data.current as Position | undefined
    if (!to) return
    const id = String(e.active.id)
    if (id.startsWith('+')) add(id.slice(1) as Kind, to)
    else move(id, to)
  }
  const siblings = row?.parent ? children(find(draft, row.parent))! : draft.document.components
  const prev = row ? siblings[row.index - 1] : undefined
  const parent = rows.find((r) => r.block.id === row?.parent)
  // Only copy the selected subtree and its reachable assets.
  async function copy(b: Block) {
    if (busyRef.current) return
    const files: Record<string, Asset> = {}
    try {
      for (const {
        block: { content: c },
      } of flatten([b])) {
        const key = c.type === 'image' ? c.props.asset : c.type === 'file-attachment' ? c.props.file : c.type === 'chart-reference' ? c.props.expected_image : null
        if (key) {
          if (!draft.files[key]) throw Error('Missing asset: ' + key)
          files[key] = draft.files[key]
        }
        // Graphic image and background assets fail the copy explicitly,
        // like other image types, instead of keeping a dangling reference.
        if (c.type === 'graphic-canvas')
          for (const graphicKey of graphicAssets(c.props)) {
            if (!draft.files[graphicKey]) throw Error('Missing graphic asset: ' + graphicKey)
            files[graphicKey] = draft.files[graphicKey]
          }
      }
    } catch (e) {
      copied = undefined
      failClipboard(e)
      return
    }
    const request = crypto.randomUUID()
    // An uncertain copy must not leave the old frontend block paired with
    // a potentially replaced native clipboard.
    copied = undefined
    preserveFocus()
    working(true, true)
    try {
      await invoke('example_clipboard', { version, request, tokens: Object.values(files).map((f) => f.token) })
      if (!pasteContextCurrent()) return
      if (!await invoke<boolean>('example_clipboard_marker', { version, request, write: true }))
        throw Error(t('copyAgain'))
      if (!pasteContextCurrent()) return
      copied = { block: b, session: version.session, request, files }
      const previous = clipboardFailure.current
      clipboardFailure.current = null
      setError(value => value === previous ? '' : value)
    } catch (e) {
      failClipboard(e)
    } finally {
      working(false)
    }
  }
  async function paste() {
    if (!copied || busyRef.current) return
    const source = copied
    const target = insertion()
    preserveFocus()
    working(true, true)
    try {
      if (!await clipboardMatches(source.request)) {
        if (pasteContextCurrent()) failClipboard(t('copyAgain'))
        return
      }
      await pasteCopied(source, target)
    } catch (e) {
      failClipboard(e)
    } finally {
      working(false)
    }
  }
  async function pasteCopied(sourceCopy: NonNullable<typeof copied>, target: Position) {
    if (!pasteContextCurrent()) return
    const { session, request, block: sourceBlock, files } = sourceCopy
    const other = session !== version.session
    const b = duplicate(sourceBlock)
    // A whole-Workflow overview has no document-specific identity to map.
    if (other && flatten([b]).some(({ block }) => isReference(block) &&
      (block.content.type !== 'workflow-overview' || block.content.props.roots.length > 0))) throw Error(t('crossFile'))
    // A renamed attachment can share a token with an older copied image.
    // If its current extension no longer represents that image, use a new
    // token from the existing clipboard lease rather than aliasing a token.
    const imageKeys = new Set(
      flatten([b]).flatMap(({ block: { content } }) =>
        content.type === 'image'
          ? [content.props.asset]
          : content.type === 'chart-reference' && content.props.expected_image
            ? [content.props.expected_image]
            : content.type === 'graphic-canvas'
              ? graphicAssets(content.props)
              : [],
      ),
    )
    const needsCopy = new Set(
      Object.entries(files).filter(([key, file]) => {
        const existing = assetKeyForToken(historyRef.current.current, file.token)
        return !other && imageKeys.has(key) && existing !== undefined &&
          imageExtension(existing) !== imageExtension(key)
      }).map(([key]) => key),
    )
    const imported = other || needsCopy.size
      ? await invoke<Record<string, Asset>>('example_clipboard', { version, request, tokens: null })
      : null
    if (imported) {
      // The clipboard can return handles that this paste does not need.
      // Include them in the next existing retain/cleanup transaction.
      observeTokens(...Object.values(imported).map((file) => file.token))
    }
    if (!pasteContextCurrent()) return
    const inserted = change((d) => {
      const remap = new Map<string, string>()
      for (const [key, file] of Object.entries(files)) {
        const fresh = other || needsCopy.has(key)
        const source = fresh ? imported?.[file.token] : file
        if (!source || source.size !== file.size) throw Error(t('crossFile'))
        remap.set(key, pasteAsset(d, key, source, fresh))
      }
      for (const {
        block: { content: c },
      } of flatten([b])) {
        if (c.type === 'image') c.props.asset = remap.get(c.props.asset)!
        if (c.type === 'file-attachment') c.props.file = remap.get(c.props.file)!
        if (c.type === 'chart-reference' && c.props.expected_image) c.props.expected_image = remap.get(c.props.expected_image)!
        if (c.type === 'graphic-canvas') remapGraphicAssets(c.props, remap)
      }
      place(d, b, target)
    })
    if (inserted) focus(b.id)
  }
  function command(name: string) {
    setMenu(undefined)
    if (name === 'paste') {
      void paste()
      return
    }
    if (!row || !block) return
    const { index } = row
    switch (name) {
      case 'up':
        if (index > 0) move(selected, { parent: row.parent, index: index - 1 })
        break
      case 'down':
        if (index + 1 < siblings.length) move(selected, { parent: row.parent, index: index + 2 })
        break
      case 'in':
        if (prev && children(prev)) move(selected, { parent: prev.id, index: children(prev)!.length })
        break
      case 'out':
        if (parent) move(selected, { parent: parent.parent, index: parent.index + 1 })
        break
      case 'delete':
        move(selected)
        break
      case 'copy':
        void copy(block)
        break
      case 'duplicate':
        insert(duplicate(block), { parent: row.parent, index: index + 1 })
        break
    }
  }
  const controls = (
    <div className="ex-bar">
      {['up', 'down', 'in', 'out', 'duplicate', 'copy', 'paste', 'delete'].map((name) => (
        <button
          key={name}
          disabled={
            name !== 'paste' &&
            (!row ||
              (name === 'up' && !row.index) ||
              (name === 'down' && row.index === siblings.length - 1) ||
              (name === 'in' && (!prev || !children(prev))) ||
              (name === 'out' && !parent))
          }
          onClick={() => command(name)}
        >
          {t(name)}
        </button>
      ))}
    </div>
  )
  function render(items: Block[], parent = ''): ReactNode {
    return (
      <>
        {items.map((b, i) => {
          const active = selected === b.id
          const kids = children(b)
          const inline = active && ['heading', 'rich-text', 'callout', 'code-block', 'table'].includes(b.content.type)
          return (
            <div className="ex-unit" key={b.id}>
              <Slot parent={parent} index={i} />
              <div
                tabIndex={0}
                id={'edit-' + b.id}
                className={'ex-editable' + (active ? ' active' : '')}
                onFocus={(e) => {
                  if ((e.target as Element).closest('.ex-editable') === e.currentTarget) select(b.id)
                }}
                onClick={(e) => {
                  e.stopPropagation()
                  select(b.id)
                }}
                onContextMenu={(e) => {
                  if (inputTarget(e.target)) return
                  e.stopPropagation()
                  e.preventDefault()
                  select(b.id)
                  setMenu({ x: e.clientX, y: e.clientY })
                }}
              >
                <Drag id={b.id}>
                  ⠿ {b.common?.name || t(b.content.type)} {b.common?.visible === false ? '◌' : ''}
                </Drag>
                {active && b.content.type === 'graphic-canvas' ? (
                  <GraphicEditor
                    key={b.id}
                    blockId={b.id}
                    props={b.content.props}
                    contentStyle={blockCommonStyle(b)}
                    draft={draft}
                    version={version}
                    change={change}
                    selectedIds={graphicSelection.blockId === b.id ? graphicSelection.ids : []}
                    onSelect={(ids) => setGraphicSelection({ blockId: b.id, ids })}
                    clipboard={graphicClipboard}
                    onClipboardChange={setGraphicClipboard}
                    onTextHistory={stepHistory}
                    onTextComposition={setComposition}
                    onPickImage={(enteredId?: string) => pickGraphicFile(b.id, 'object', enteredId)}
                    onPickBackground={() => pickGraphicFile(b.id, 'background')}
                    onImportFile={(file, enteredId?: string) =>
                      void importGraphicFile(file, b.id, 'object', enteredId)
                    }
                  />
                ) : (
                  <BlockView
                    editing
                    block={b}
                    view={view}
                    inline={inline ? <Inline block={b} change={change} /> : undefined}
                    inside={kids ? render(kids, b.id) : undefined}
                  />
                )}
              </div>
            </div>
          )
        })}
        <Slot parent={parent} index={items.length} />
      </>
    )
  }
  if (!ready) return error ? (
    <div className="ex-bar" role="alert">
      {error} <button onClick={() => retry(n => n + 1)}>{t('retry')}</button>
    </div>
  ) : null
  return (
    <main
      className={'ex-editor' + (dragging ? ' dragging' : '')}
      ref={editorRoot}
      tabIndex={-1}
      onClick={() => setMenu(undefined)}
      onCompositionStart={() => setComposition(true)}
      onCompositionEnd={() => setComposition(false)}
      onBlurCapture={(e) => {
        if (composing.current || !(e.target instanceof Element)) return
        const field = e.target.closest('[data-example-history],[contenteditable=true]')
        if (!field || (e.relatedTarget instanceof Node && field.contains(e.relatedTarget))) return
        const h = historyRef.current
        if (h.group !== undefined) setHistoryNow({ ...h, group: undefined, time: undefined })
      }}
      onKeyDown={(e) => {
        if (busyRef.current || preview || composing.current || e.nativeEvent.isComposing || e.keyCode === 229) return
        const mod = e.ctrlKey || e.metaKey,
          key = e.key.toLowerCase()
        const typing = inputTarget(e.target)
        if (mod && (key === 'z' || key === 'y')) {
          if (typing && !(e.target as Element).closest('[contenteditable=true],[data-example-history]')) return
          e.preventDefault()
          stepHistory(e.shiftKey || key === 'y')
          return
        }
        if (typing || resources || !componentTarget(e.target) ||
            (e.target as Element).closest('[data-graphic-editor]')) return
        if (e.altKey && ['ArrowUp', 'ArrowDown', 'ArrowRight', 'ArrowLeft'].includes(e.key)) {
          e.preventDefault()
          command(
            ({ ArrowUp: 'up', ArrowDown: 'down', ArrowRight: 'in', ArrowLeft: 'out' } as Record<string, string>)[e.key],
          )
          return
        }
        const cmd = mod
          ? ({ d: 'duplicate', c: 'copy' } as Record<string, string>)[key]
          : key === 'delete'
            ? 'delete'
            : ''
        if (cmd) {
          e.preventDefault()
          command(cmd)
        }
      }}
      onPasteCapture={(e) => {
        if (busyRef.current || preview || composing.current) return
        const data = e.clipboardData
        const plain = data.getData('text/plain')
        const html = data.getData('text/html')
        const marker = !data.files.length && !html && isClipboardMarker(plain)
        const typing = inputTarget(e.target)
        const scope: PasteScope = resources || !componentTarget(e.target) ? 'native'
          : typing ? ((e.target as Element).closest('[contenteditable=true]') ? 'rich' : 'native')
            : 'component'
        const extensions: Record<string, string> = {
          'image/png': 'png', 'image/jpeg': 'jpg', 'image/bmp': 'bmp',
          'image/gif': 'gif', 'image/webp': 'webp',
        }
        const file = Array.from(data.files).find((f) => isImage(f.name) || extensions[f.type])
        const empty = !data.types.length && !plain && !html
        const probe = !data.files.length && (empty || Array.from(data.types).some((type) => type.startsWith('image/')))
        const graphicTarget = !typing ? (e.target as Element).closest?.('[data-graphic-editor]') : null
        const graphic = graphicTarget ? {
          blockId: graphicTarget.getAttribute('data-graphic-editor')!,
          enteredId: graphicTarget.getAttribute('data-graphic-scope') || undefined,
        } : undefined
        // A graphic marker outside the drawing surface cannot paste a
        // document component. Make an expired/out-of-scope copy explicit.
        if (!graphic && scope === 'component' && !data.files.length && !html && isGraphicClipboardMarker(plain)) {
          e.preventDefault()
          e.stopPropagation()
          failClipboard(t('graphicCopyAgain'))
          return
        }
        if (graphic && marker) {
          e.preventDefault()
          e.stopPropagation()
          failClipboard(t('graphicPasteDocument'))
          return
        }
        if (graphic && file && !marker) {
          e.preventDefault()
          e.stopPropagation()
          const name = isImage(file.name) ? file.name : 'clipboard.' + extensions[file.type]
          void importGraphicFile(new File([file], name, { type: file.type }), graphic.blockId, 'object', graphic.enteredId)
          return
        }
        const intent = pasteIntent(scope, marker, scope === 'rich' && hasPasteText(data), !!file, probe)
        if (intent === 'native') return
        e.preventDefault()
        e.stopPropagation()
        if (intent === 'component') {
          if (copied && plain === clipboardMarker(copied.request)) void paste()
          else failClipboard(t('copyAgain'))
        } else if (intent === 'image' && file) {
          const name = isImage(file.name) ? file.name : 'clipboard.' + extensions[file.type]
          void importFile(file, true, undefined, name, true)
        } else if (intent === 'probe') {
          void pasteMissingImage(scope === 'component', empty, graphic)
        }
      }}
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.preventDefault()
        const file = e.dataTransfer.files[0]
        if (!busy && !preview && file) void importFile(file, isImage(file.name))
      }}
    >
      <div className="ex-bar ex-head">
        <strong>
          {draft.manifest.title} {dirty ? '*' : ''}
        </strong>
        <button disabled={busy || !history.past.length || preview} onClick={() => stepHistory(false)}>
          {t('undo')}
        </button>
        <button disabled={busy || !history.future.length || preview} onClick={() => stepHistory(true)}>
          {t('redo')}
        </button>
        <button
          onClick={() => {
            setResources(!resources)
            setPreview(false)
          }}
        >
          {t('resources')}
        </button>
        <button onClick={() => setPreview(!preview)}>{t(preview ? 'edit' : 'preview')}</button>
        <button
          disabled={busy || !dirty}
          onClick={() => {
            setHistoryNow(start(unpack(snapshot.draft!)))
            select('')
            setError('')
            setPreview(false)
          }}
        >
          {t('cancel')}
        </button>
        <button disabled={busy || running} onClick={() => submit('apply')}>
          {t('apply')}
        </button>
        <button className="ex-primary" disabled={busy || running} onClick={() => submit('save')}>
          {t('save')}
        </button>
      </div>
      {error && <div role="alert">{error}</div>}
      {preview ? (
        <Viewer view={view} preview />
      ) : (
        <div className="ex-body" inert={busy}>
          {resources ? (
            <Resources
              running={running}
              chooseFile={chooseFile}
              executionReferences={snapshot.execution_references}
              pendingExecutionReferences={snapshot.pending_execution_references}
              draft={draft}
              version={version}
              insert={(k, i) => insertFile(k, i)}
              change={(fn, group) => {
                if (same(version, current.current.version)) change(fn, group)
              }}
              error={fail}
              working={(value) => {
                if (!same(version, current.current.version) ||
                    (value && (busyRef.current || draft !== historyRef.current.current || running !== runningRef.current)))
                  return false
                working(value)
                return true
              }}
              observeToken={observeTokens}
            />
          ) : (
            <DndContext
              sensors={sensors}
              collisionDetection={pointerWithin}
              onDragStart={() => drag(true)}
              onDragCancel={() => drag(false)}
              onDragEnd={drop}
            >
              <aside className="ex-toolbox">
                <h3>{t('toolbox')}</h3>
                {kinds.map((k, i) => (
                  <div key={k}>
                    {(i === 0 || i === 7 || i === 13 || k === 'graphic-canvas') && (
                      <h4>{t(k === 'graphic-canvas' ? 'graphic' : i === 13 ? 'workflow' : i ? 'layout' : 'display')}</h4>
                    )}
                    <Drag id={'+' + k} onClick={() => add(k)}>
                      ＋ {t(k)}
                    </Drag>
                  </div>
                ))}
              </aside>
              <div className="ex-center" ref={canvas} tabIndex={-1}>
                {controls}
                <div className="ex-document" onClick={() => select('')}>
                  <article>
                    {!rows.length && <p>{t('empty')}</p>}
                    {render(draft.document.components)}
                  </article>
                </div>
              </div>
              <aside className="ex-right">
                <section className="ex-inspector">
                  <h3>{t('properties')}</h3>
                  <Inspector draft={draft} block={block} change={change} references={snapshot.reference_view} graphicSelection={block && graphicSelection.blockId === block.id ? graphicSelection.ids : []} />
                </section>
                <section className="ex-tree">
                  <h3>{t('tree')}</h3>
                  <button onFocus={() => select('')} onClick={() => select('')}>{t('document')}</button>
                  {rows.map(({ block: b, depth }) => (
                    <button
                      key={b.id}
                      aria-current={b.id === selected}
                      style={{ paddingLeft: depth * 12 }}
                      onFocus={() => select(b.id)}
                      onClick={() => focus(b.id)}
                    >
                      {b.common?.name || t(b.content.type)}
                    </button>
                  ))}
                </section>
              </aside>
            </DndContext>
          )}
          {menu && (
            <div
              role="menu"
              style={{
                position: 'fixed',
                left: Math.min(innerWidth - 235, menu.x),
                top: Math.min(innerHeight - 180, menu.y),
              }}
            >
              {controls}
            </div>
          )}
        </div>
      )}
    </main>
  )
}
