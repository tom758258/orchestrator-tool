import { useEffect, useId, useRef, useState, type CSSProperties } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type * as Fabric from 'fabric'
import { useText } from './bridge'
import { assetKeyForToken, find, imageExtension, pasteAsset, type Asset, type Draft, type Version } from './model'
import { createGraphicTextbox, graphicTextboxBounds } from './graphicText'
import type { Change } from './Inspector'
import {
  alignGraphics,
  applyMatrix,
  arrowHead,
  backgroundRect,
  canAddGraphicObjects,
  duplicateGraphic,
  findGraphic,
  graphicEntries,
  graphicGroupDepth,
  graphicImageInitialSize,
  graphicViewport,
  graphicNodeLocked,
  graphicScopeTransform,
  groupGraphics,
  identityMatrix,
  invertMatrix,
  isValidGraphicMatrix,
  isValidNewGraphicGeometry,
  localBounds,
  makeGraphicObject,
  multiplyMatrix,
  reidentifyGraphics,
  removeGraphics,
  reorderGraphic,
  remapGraphicAssets,
  sampleFreehand,
  translateMatrix,
  ungroupGraphic,
  type AlignMode,
  type GraphicCanvasProps,
  type GraphicObject,
  type Matrix,
  type Point,
} from './graphic'

type Tool = 'select' | 'text' | 'rectangle' | 'ellipse' | 'line' | 'arrow' | 'image' | 'freehand'
const tools: Tool[] = ['select', 'text', 'rectangle', 'ellipse', 'line', 'arrow', 'image', 'freehand']
type LeafInfo = { nodeId: string; world: Matrix; center: Point; imageScale?: Point }
type UrlEntry = { url?: string; promise?: Promise<string> }
type ClipboardItem = { object: GraphicObject; world: Matrix }
export type GraphicClipboard = {
  blockId: string
  marker: string
  items: ClipboardItem[]
  version: Version
  files: Record<string, Asset>
}
export const isGraphicClipboardMarker = (text: string) =>
  /^orchestrator-graphic-objects:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(text)

// Fabric renders leaves inside render-only groups that mirror the model
// groups, so a group's opacity composites the whole subtree (Fabric caches
// the group) exactly like the SVG viewer's group opacity. A leaf's
// selectable node is its top-level ancestor, or the child of the group the
// user has entered. Fabric matrices map centered local coordinates, so the
// model matrix is recovered by translating by the local bounds center.
function modelWorldMatrix(info: LeafInfo, fabric: Matrix): Matrix {
  // Fabric image coordinates span the natural size; model coordinates span
  // the stored width/height. Scale first, then un-center.
  const scale: Matrix = info.imageScale
    ? [info.imageScale.x, 0, 0, info.imageScale.y, 0, 0]
    : [1, 0, 0, 1, 0, 0]
  return multiplyMatrix(fabric, multiplyMatrix(scale, translateMatrix(-info.center.x, -info.center.y)))
}
export function GraphicEditor({
  blockId,
  props,
  contentStyle,
  draft,
  version,
  change,
  selectedIds,
  onSelect,
  clipboard,
  onClipboardChange,
  onTextHistory,
  onTextComposition,
  onPickImage,
  onPickBackground,
  onImportFile,
}: {
  blockId: string
  props: GraphicCanvasProps
  contentStyle: CSSProperties
  draft: Draft
  version: Version
  change: Change
  selectedIds: string[]
  onSelect: (ids: string[]) => void
  clipboard: GraphicClipboard | null
  onClipboardChange: (value: GraphicClipboard | null) => void
  onTextHistory: (redo: boolean) => void
  onTextComposition: (active: boolean) => void
  onPickImage: (enteredId?: string) => void
  onPickBackground: () => void
  onImportFile: (file: File, enteredId?: string) => void
}) {
  const t = useText()
  const [tool, setTool] = useState<Tool>('select')
  const [zoom, setZoom] = useState(1)
  const [entered, setEntered] = useState('')
  const [strokeColor, setStrokeColor] = useState('#1d4ed8')
  const [fillColor, setFillColor] = useState('#93c5fd')
  const [strokeWidth, setStrokeWidth] = useState(3)
  const drawingHelp = useId()
  const [ready, setReady] = useState(false)
  const [error, setError] = useState('')
  const [viewportLimited, setViewportLimited] = useState(false)
  const wrapRef = useRef<HTMLDivElement>(null)
  const surfaceRef = useRef<HTMLDivElement>(null)
  const canvasElRef = useRef<HTMLCanvasElement>(null)
  const fabricRef = useRef<typeof Fabric | null>(null)
  const canvasRef = useRef<Fabric.Canvas | null>(null)
  const leavesRef = useRef(new Map<string, Fabric.FabricObject>())
  const groupsRef = useRef(new Map<string, Fabric.FabricObject>())
  const infoRef = useRef(new Map<string, LeafInfo>())
  const propsRef = useRef(props)
  propsRef.current = props
  const draftRef = useRef(draft)
  draftRef.current = draft
  const versionRef = useRef(version)
  versionRef.current = version
  const selectedRef = useRef(selectedIds)
  selectedRef.current = selectedIds
  const toolRef = useRef(tool)
  toolRef.current = tool
  const enteredRef = useRef(entered)
  enteredRef.current = entered
  const styleRef = useRef({ strokeColor, fillColor, strokeWidth })
  styleRef.current = { strokeColor, fillColor, strokeWidth }
  const lastJsonRef = useRef('')
  const lastBaseJsonRef = useRef('')
  const prevPropsJsonRef = useRef('')
  const rebuiltJsonRef = useRef('')
  const rebuiltAssetsRef = useRef('')
  const reportedSelectionRef = useRef('')
  const reportedScopeRef = useRef('')
  const syncingRef = useRef(false)
  const disposedRef = useRef(false)
  const urlsRef = useRef(new Map<string, UrlEntry>())
  const pinnedUrlsRef = useRef(new Set<string>())
  const restoringRef = useRef(false)
  const commitRejectedRef = useRef(false)
  const textEventsRef = useRef({ onTextHistory, onTextComposition })
  textEventsRef.current = { onTextHistory, onTextComposition }
  const textInputCleanupRef = useRef<(() => void) | null>(null)
  const pendingEditRef = useRef('')
  const editingRef = useRef<{ id: string; target: Fabric.Textbox } | null>(null)
  const suppressRebuildJsonRef = useRef('')
  const containerWidthRef = useRef(0)
  const rebuildSequence = useRef(0)
  const zoomRef = useRef(zoom)
  zoomRef.current = zoom

  // Returns false when the result is already the current state, when one
  // gesture reports the same result twice before React re-renders, or when
  // the editor rejects the change. External changes (Undo/Redo, Inspector)
  // invalidate the remembered result in the effect below, so repeating the
  // same operation afterwards commits again.
  function commit(mutate: (canvas: GraphicCanvasProps) => void, group?: string): boolean {
    commitRejectedRef.current = false
    const baseJson = JSON.stringify(propsRef.current)
    const preview = structuredClone(propsRef.current)
    mutate(preview)
    const previewJson = JSON.stringify(preview)
    if (previewJson === baseJson) return false
    if (previewJson === lastJsonRef.current && baseJson === lastBaseJsonRef.current) return false
    const result = change((d) => {
      const block = find(d, blockId)
      if (block.content.type === 'graphic-canvas') mutate(block.content.props)
    }, group) as unknown
    if (result === false) {
      commitRejectedRef.current = true
      return false
    }
    setError('')
    lastJsonRef.current = previewJson
    lastBaseJsonRef.current = baseJson
    return true
  }

  function assetId(key: string): string | null {
    const file = draftRef.current.files[key]
    if (!file) return null
    const current = versionRef.current
    return `${current.session}:${current.revision}:${file.token}:${key}`
  }
  function neededAssetIds(): Set<string> {
    const ids = new Set<string>()
    const current = propsRef.current
    const keys = new Set<string>()
    if (current.background) keys.add(current.background.asset)
    for (const { object } of graphicEntries(current.objects))
      if (object.shape.type === 'image') keys.add(object.shape.props.asset)
    for (const key of keys) {
      const id = assetId(key)
      if (id) ids.add(id)
    }
    return ids
  }
  // Revoke preview URLs whose asset is no longer referenced (deleted,
  // replaced, or superseded by a new revision), instead of holding every
  // URL until unmount. Pinned ids belong to an in-flight insertion.
  function evictUrls() {
    const needed = neededAssetIds()
    for (const [id, entry] of [...urlsRef.current]) {
      if (needed.has(id) || pinnedUrlsRef.current.has(id)) continue
      urlsRef.current.delete(id)
      if (entry.url) URL.revokeObjectURL(entry.url)
    }
  }
  async function assetUrl(key: string): Promise<string> {
    const file = draftRef.current.files[key]
    if (!file) throw Error('Missing graphic asset')
    const current = versionRef.current
    const id = `${current.session}:${current.revision}:${file.token}:${key}`
    let entry = urlsRef.current.get(id)
    if (entry?.url) return entry.url
    if (entry?.promise) return entry.promise
    entry = {}
    urlsRef.current.set(id, entry)
    const created = entry
    created.promise = (async () => {
      const bytes = await invoke<ArrayBuffer>('example_image', { token: file.token, version: current, key })
      // A delayed reply must not create a URL nobody will revoke: the
      // editor may be gone, or the entry may have been evicted meanwhile.
      if (disposedRef.current || urlsRef.current.get(id) !== created)
        throw Error('Stale graphic asset request')
      const url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
      created.url = url
      return url
    })()
    try {
      return await created.promise
    } catch (e) {
      if (urlsRef.current.get(id) === created) urlsRef.current.delete(id)
      throw e
    }
  }
  async function loadImage(key: string) {
    const url = await assetUrl(key)
    const image = new Image()
    await new Promise<void>((resolve, reject) => {
      image.onload = () => resolve()
      image.onerror = () => reject(Error('Image decode failed'))
      image.src = url
    })
    if (disposedRef.current) throw Error('Stale graphic asset request')
    return image
  }

  function changeScope(id: string) {
    enteredRef.current = id
    setEntered(id)
  }

  function exitGroup() {
    changeScope('')
    onSelect([])
  }

  function nodeForLeaf(leafId: string): string {
    const entry = findGraphic(propsRef.current, leafId)
    if (!entry) return leafId
    const enteredId = enteredRef.current
    if (enteredId) {
      if (leafId === enteredId) return leafId
      const index = entry.ancestors.findIndex((a) => a.id === enteredId)
      if (index >= 0) return entry.ancestors[index + 1]?.id ?? leafId
    }
    return entry.ancestors[0]?.id ?? leafId
  }
  function leavesOfNode(nodeId: string): string[] {
    return graphicEntries(propsRef.current.objects)
      .filter((e) => e.object.shape.type !== 'group' && nodeForLeaf(e.object.id) === nodeId)
      .map((e) => e.object.id)
  }
  function nodeLocked(nodeId: string): boolean {
    const entry = findGraphic(propsRef.current, nodeId)
    return !!entry && graphicNodeLocked(entry)
  }

  function applySelection(canvas: Fabric.Canvas, fabric: typeof Fabric, ids: string[]) {
    reportedSelectionRef.current = ids.join(',')
    reportedScopeRef.current = enteredRef.current
    if (toolRef.current !== 'select') return
    // Locked nodes stay selected in the model/Inspector but are never made
    // the Fabric active object, so neither a direct drag nor a multi-object
    // drag can move them (or a locked descendant of a selected group).
    const objects = ids
      .filter((id) => !nodeLocked(id))
      .flatMap((id) =>
        leavesOfNode(id)
          .map((leaf) => leavesRef.current.get(leaf))
          .filter((o): o is Fabric.FabricObject => !!o),
      )
    syncingRef.current = true
    try {
      canvas.discardActiveObject()
      if (objects.length === 1) canvas.setActiveObject(objects[0])
      else if (objects.length > 1) canvas.setActiveObject(new fabric.ActiveSelection(objects, { canvas }))
      canvas.requestRenderAll()
    } finally {
      syncingRef.current = false
    }
  }

  function buildObject(
    fabric: typeof Fabric,
    object: GraphicObject,
    ancestors: GraphicObject[],
    world: Matrix,
    images: Map<string, HTMLImageElement>,
  ): Fabric.FabricObject | null {
    const selectable = toolRef.current === 'select'
    if (object.shape.type === 'group') {
      const children = object.shape.props.children
        .map((child) =>
          buildObject(fabric, child, [...ancestors, object], multiplyMatrix(world, child.transform), images),
        )
        .filter((o): o is Fabric.FabricObject => !!o)
      if (!children.length) return null
      // Children are positioned in world coordinates; the group itself only
      // carries opacity/visibility and composites its subtree through
      // Fabric's object cache, matching the viewer's group opacity. A fixed
      // layout keeps child drags from relayouting (and shifting) siblings.
      const group = new fabric.Group(children, {
        opacity: object.opacity,
        visible: object.visible,
        selectable,
        evented: selectable,
        subTargetCheck: true,
        interactive: true,
        objectCaching: true,
        hasControls: false,
        lockMovementX: true,
        lockMovementY: true,
        lockRotation: true,
        lockScalingX: true,
        lockScalingY: true,
        originX: 'center',
        originY: 'center',
        layoutManager: new fabric.LayoutManager(new fabric.FixedLayout()),
      })
      // Fabric normally skips caching a group nested inside another cached
      // group, which would draw its children straight into the parent cache
      // with the group alpha applied per child. Force each render group to
      // composite its subtree into its own cache first.
      group.shouldCache = () => {
        group.ownCaching = true
        return true
      }
      group.set('data', { graphicId: object.id })
      groupsRef.current.set(object.id, group)
      return group
    }
    const fabricObject = toFabric(fabric, object, images)
    if (!fabricObject) return null
    const bounds = object.shape.type === 'text'
      ? graphicTextboxBounds(fabricObject as Fabric.Textbox)
      : localBounds(object)
    const center = { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2 }
    const info: LeafInfo = { nodeId: nodeForLeaf(object.id), world, center }
    if (object.shape.type === 'image') {
      const image = images.get(object.shape.props.asset)
      if (image)
        info.imageScale = {
          x: image.naturalWidth / object.shape.props.width,
          y: image.naturalHeight / object.shape.props.height,
        }
    }
    const matrix = multiplyMatrix(world, translateMatrix(center.x, center.y))
    const adjusted =
      object.shape.type === 'image' && info.imageScale
        ? multiplyMatrix(matrix, [1 / info.imageScale.x, 0, 0, 1 / info.imageScale.y, 0, 0])
        : matrix
    const decomposed = fabric.util.qrDecompose(adjusted as Fabric.TMat2D)
    const effectiveVisible = object.visible && ancestors.every((a) => a.visible)
    const effectiveLocked = object.locked || ancestors.some((a) => a.locked)
    fabricObject.set({
      originX: 'center',
      originY: 'center',
      left: decomposed.translateX,
      top: decomposed.translateY,
      angle: decomposed.angle,
      scaleX: decomposed.scaleX,
      scaleY: decomposed.scaleY,
      skewX: decomposed.skewX,
      skewY: decomposed.skewY,
      // Only the leaf's own opacity: ancestor group opacity is applied by
      // the render group, so overlapping children composite once.
      opacity: object.opacity,
      visible: effectiveVisible,
      selectable: effectiveVisible && selectable,
      evented: effectiveVisible && selectable,
      lockMovementX: effectiveLocked,
      lockMovementY: effectiveLocked,
      lockRotation: effectiveLocked,
      lockScalingX: effectiveLocked,
      lockScalingY: effectiveLocked,
      lockSkewingX: effectiveLocked,
      lockSkewingY: effectiveLocked,
      hasControls: !effectiveLocked,
    })
    fabricObject.set('data', { graphicId: object.id })
    leavesRef.current.set(object.id, fabricObject)
    infoRef.current.set(object.id, info)
    return fabricObject
  }

  async function rebuild() {
    const fabric = fabricRef.current
    const canvas = canvasRef.current
    if (!fabric || !canvas) return
    const current = propsRef.current
    const sequence = ++rebuildSequence.current
    const entries = graphicEntries(current.objects)
    const images = new Map<string, HTMLImageElement>()
    const keys = new Set<string>()
    if (current.background) keys.add(current.background.asset)
    for (const { object } of entries) if (object.shape.type === 'image') keys.add(object.shape.props.asset)
    await Promise.all(
      [...keys].map(async (key) => {
        try {
          images.set(key, await loadImage(key))
        } catch (e) {
          if (sequence === rebuildSequence.current && !disposedRef.current) setError(String(e))
        }
      }),
    )
    if (disposedRef.current || sequence !== rebuildSequence.current || canvasRef.current !== canvas) return
    syncingRef.current = true
    try {
      canvas.clear()
      canvas.backgroundColor = '#ffffff'
      leavesRef.current.clear()
      groupsRef.current.clear()
      infoRef.current.clear()
      if (current.background) {
        const image = images.get(current.background.asset)
        if (image) {
          const rect = backgroundRect(
            current.width,
            current.height,
            image.naturalWidth,
            image.naturalHeight,
            current.background.fit,
          )
          const bg = new fabric.FabricImage(image, {
            left: rect.x + rect.width / 2,
            top: rect.y + rect.height / 2,
            originX: 'center',
            originY: 'center',
            scaleX: rect.width / image.naturalWidth,
            scaleY: rect.height / image.naturalHeight,
            selectable: false,
            evented: false,
          })
          canvas.add(bg)
        }
      }
      for (const object of current.objects) {
        const built = buildObject(fabric, object, [], object.transform, images)
        if (built) canvas.add(built)
      }
      canvas.requestRenderAll()
    } finally {
      syncingRef.current = false
    }
    applySelection(canvas, fabric, selectedRef.current)
    if (pendingEditRef.current) {
      const target = leavesRef.current.get(pendingEditRef.current)
      const targetId = pendingEditRef.current
      pendingEditRef.current = ''
      if (target && 'enterEditing' in target) {
        canvas.setActiveObject(target)
        editingRef.current = { id: targetId, target: target as Fabric.Textbox }
        ;(target as Fabric.Textbox).enterEditing()
        ;(target as Fabric.Textbox).selectAll()
      }
    }
  }

  function toFabric(
    fabric: typeof Fabric,
    object: GraphicObject,
    images: Map<string, HTMLImageElement>,
  ): Fabric.FabricObject | null {
    const shape = object.shape
    switch (shape.type) {
      case 'rectangle':
        return new fabric.Rect({
          width: shape.props.width,
          height: shape.props.height,
          rx: shape.props.radius,
          ry: shape.props.radius,
          fill: shape.props.paint.fill ?? 'transparent',
          stroke: shape.props.paint.stroke?.color,
          strokeWidth: shape.props.paint.stroke?.width ?? 0,
        })
      case 'ellipse':
        return new fabric.Ellipse({
          rx: shape.props.width / 2,
          ry: shape.props.height / 2,
          fill: shape.props.paint.fill ?? 'transparent',
          stroke: shape.props.paint.stroke?.color,
          strokeWidth: shape.props.paint.stroke?.width ?? 0,
        })
      case 'line':
        return new fabric.Line([shape.props.start.x, shape.props.start.y, shape.props.end.x, shape.props.end.y], {
          stroke: shape.props.stroke.color,
          strokeWidth: shape.props.stroke.width,
          strokeLineCap: 'round',
        })
      case 'arrow': {
        const [a, b] = arrowHead(shape.props.start, shape.props.end, shape.props.head_size)
        const { start, end } = shape.props
        return new fabric.Path(
          `M ${start.x} ${start.y} L ${end.x} ${end.y} M ${a.x} ${a.y} L ${end.x} ${end.y} L ${b.x} ${b.y}`,
          {
            fill: '',
            stroke: shape.props.stroke.color,
            strokeWidth: shape.props.stroke.width,
            strokeLineCap: 'round',
            strokeLineJoin: 'round',
          },
        )
      }
      case 'freehand': {
        const points = shape.props.points
        const d = points.map((p, i) => `${i ? 'L' : 'M'} ${p.x} ${p.y}`).join(' ')
        return new fabric.Path(d, {
          fill: '',
          stroke: shape.props.stroke.color,
          strokeWidth: shape.props.stroke.width,
          strokeLineCap: 'round',
          strokeLineJoin: 'round',
        })
      }
      case 'text':
        return createGraphicTextbox(fabric, shape.props)
      case 'image': {
        const image = images.get(shape.props.asset)
        return image ? new fabric.FabricImage(image) : null
      }
      case 'group':
        return null
    }
  }

  function restoreRejectedTransform() {
    if (restoringRef.current) return
    restoringRef.current = true
    setError(t('graphicTransformRejected'))
    // Fabric has already moved the selection. Rebuild from the persisted
    // model, not the rejected scene, and ignore duplicate gesture events.
    void rebuild().catch((e) => {
      if (!disposedRef.current) setError(String(e))
    }).finally(() => { restoringRef.current = false })
  }

  function commitTransforms() {
    const canvas = canvasRef.current
    if (!canvas || syncingRef.current || restoringRef.current || editingRef.current) return
    const active = canvas.getActiveObjects()
    if (!active.length) return
    const updates = new Map<string, { local: Matrix; delta: Matrix }>()
    let rejected = false
    for (const fabricObject of active) {
      const leafId = (fabricObject.get('data') as { graphicId?: string } | undefined)?.graphicId
      if (!leafId) continue
      const info = infoRef.current.get(leafId)
      const entry = findGraphic(propsRef.current, leafId)
      if (!info || !entry) continue
      const nodeId = nodeForLeaf(leafId)
      if (updates.has(nodeId)) continue
      if (nodeLocked(nodeId)) {
        rejected = true
        continue
      }
      const nodeEntry = findGraphic(propsRef.current, nodeId)
      if (!nodeEntry) continue
      const parentWorld = nodeEntry.ancestors.reduce<Matrix>(
        (world, ancestor) => multiplyMatrix(world, ancestor.transform),
        identityMatrix(),
      )
      // Inversion checks numerical safety of intermediate world matrices;
      // only the resulting persisted local transform has the contract limits.
      let local: Matrix
      let delta: Matrix
      try {
        const newWorld = modelWorldMatrix(info, fabricObject.calcTransformMatrix() as Matrix)
        delta = multiplyMatrix(newWorld, invertMatrix(info.world))
        local = multiplyMatrix(
          invertMatrix(parentWorld),
          multiplyMatrix(delta, multiplyMatrix(parentWorld, nodeEntry.object.transform)),
        )
      } catch {
        rejected = true
        continue
      }
      if (!isValidGraphicMatrix(local)) {
        rejected = true
        continue
      }
      updates.set(nodeId, { local, delta })
    }
    if (rejected) {
      restoreRejectedTransform()
      return
    }
    if (!updates.size) return
    const done = commit((canvasProps) => {
      for (const [id, { local }] of updates) {
        const entry = findGraphic(canvasProps, id)
        if (entry) entry.object.transform = local
      }
    })
    if (!done) {
      if (commitRejectedRef.current) restoreRejectedTransform()
      return
    }
    // Fabric may report the same gesture again (object:modified, then
    // mouse:up) after React has re-rendered with the new model. Advancing
    // the remembered leaf worlds makes that second report compute an
    // identity delta, so it deduplicates against the current props instead
    // of applying the movement twice.
    for (const [id, { delta }] of updates)
      for (const leafId of leavesOfNode(id)) {
        const info = infoRef.current.get(leafId)
        if (info) info.world = multiplyMatrix(delta, info.world)
      }
  }

  function updateTextGeometry(id: string, target: Fabric.Textbox) {
    const info = infoRef.current.get(id)
    if (!info) return
    const bounds = graphicTextboxBounds(target)
    const center = { x: bounds.width / 2, y: bounds.height / 2 }
    if (!Number.isFinite(center.x) || !Number.isFinite(center.y) ||
        (center.x === info.center.x && center.y === info.center.y)) return
    // In-place wrapping changes Fabric's center. Keep the model's top-left
    // origin fixed, including when the leaf is in a render-only group.
    const worldCenter = applyMatrix(info.world, center)
    try {
      const parent = target.group?.calcTransformMatrix() as Matrix | undefined
      const localCenter = parent ? applyMatrix(invertMatrix(parent), worldCenter) : worldCenter
      target.set({ left: localCenter.x, top: localCenter.y })
      target.setCoords()
      info.center = center
    } catch {
      // The next model rebuild will restore a scene whose parent is no
      // longer safely invertible.
    }
  }

  function commitText(id: string, text: string) {
    const entry = findGraphic(propsRef.current, id)
    if (!entry || entry.object.shape.type !== 'text' || entry.object.shape.props.text === text) return
    // The draft is updated as the user types (grouped into one history
    // entry), so Apply/Save/Close/Preview/Undo never depend on a blur
    // happening first, and dirty state follows the first keystroke. The
    // resulting model change must not rebuild the scene mid-edit.
    const expected = structuredClone(propsRef.current)
    const expectedEntry = findGraphic(expected, id)
    if (expectedEntry && expectedEntry.object.shape.type === 'text')
      expectedEntry.object.shape.props.text = text
    suppressRebuildJsonRef.current = JSON.stringify(expected)
    const done = commit((canvasProps) => {
      const found = findGraphic(canvasProps, id)
      if (found && found.object.shape.type === 'text') found.object.shape.props.text = text
    }, 'graphic-text-' + id)
    if (!done) suppressRebuildJsonRef.current = ''
  }
  // Fabric owns its actual textarea and its placement (including the IME
  // candidate position). Bridge only composition state and document undo/
  // redo; ordinary typing, selection and native clipboard stay with Fabric.
  function detachTextInput() {
    textInputCleanupRef.current?.()
    textInputCleanupRef.current = null
  }
  function attachTextInput(target: Fabric.Textbox) {
    detachTextInput()
    const input = target.hiddenTextarea
    if (!input) return
    let composing = false
    const start = () => { composing = true; textEventsRef.current.onTextComposition(true) }
    const end = () => { composing = false; textEventsRef.current.onTextComposition(false) }
    const keydown = (event: KeyboardEvent) => {
      if (composing || event.isComposing || event.keyCode === 229) return
      const key = event.key.toLowerCase()
      if ((event.ctrlKey || event.metaKey) && (key === 'z' || key === 'y')) {
        event.preventDefault()
        event.stopImmediatePropagation()
        textEventsRef.current.onTextHistory(event.shiftKey || key === 'y')
      }
    }
    input.addEventListener('compositionstart', start, true)
    input.addEventListener('compositionend', end, true)
    input.addEventListener('keydown', keydown, true)
    textInputCleanupRef.current = () => {
      input.removeEventListener('compositionstart', start, true)
      input.removeEventListener('compositionend', end, true)
      input.removeEventListener('keydown', keydown, true)
      if (composing) end()
    }
  }
  function flushText() {
    const editing = editingRef.current
    if (!editing) return
    editingRef.current = null
    updateTextGeometry(editing.id, editing.target)
    commitText(editing.id, editing.target.text ?? '')
    detachTextInput()
    if (editing.target.isEditing) editing.target.exitEditing()
  }

  function fitCanvas() {
    const canvas = canvasRef.current
    const wrap = wrapRef.current
    if (!canvas || !wrap) return
    const width = wrap.clientWidth
    if (!width) return
    containerWidthRef.current = width
    const viewport = graphicViewport(propsRef.current.width, propsRef.current.height,
      width, zoomRef.current, Math.max(window.devicePixelRatio || 1, canvas.getRetinaScaling()))
    setViewportLimited(!viewport || viewport.limited)
    if (!viewport) return
    canvas.setDimensions({ width: viewport.width, height: viewport.height })
    canvas.setZoom(viewport.scale)
    // Fabric needs whole CSS pixels. Clip the rounded surface (including
    // its upper interaction layer) to the fixed logical canvas instead of
    // exposing extra content at the right or bottom edge.
    const surface = surfaceRef.current
    if (surface) {
      const right = Math.max(0, viewport.width - propsRef.current.width * viewport.scale)
      const bottom = Math.max(0, viewport.height - propsRef.current.height * viewport.scale)
      surface.style.width = viewport.width + 'px'
      surface.style.height = viewport.height + 'px'
      surface.style.clipPath = right || bottom ? `inset(0 ${right}px ${bottom}px 0)` : ''
    }
    canvas.requestRenderAll()
  }

  useEffect(() => {
    let disposed = false
    disposedRef.current = false
    let canvas: Fabric.Canvas | undefined
    void (async () => {
      const fabric = await import('fabric')
      if (disposed || !canvasElRef.current) return
      fabricRef.current = fabric
      canvas = new fabric.Canvas(canvasElRef.current, {
        preserveObjectStacking: true,
        selection: true,
        stopContextMenu: true,
      })
      canvasRef.current = canvas
      const onSelection = () => {
        if (syncingRef.current) return
        let ids = [
          ...new Set(
            canvas!
              .getActiveObjects()
              .map((o) => (o.get('data') as { graphicId?: string } | undefined)?.graphicId)
              .filter((id): id is string => !!id)
              .map((id) => nodeForLeaf(id)),
          ),
        ]
        // A selection and its insertion scope must agree, including when
        // clicking outside an entered group. A multi-selection stays within
        // one parent, preferring the current scope if it is represented.
        const scopeOf = (id: string) => findGraphic(propsRef.current, id)?.parent?.id ?? ''
        const previousScope = enteredRef.current
        const scope = ids.some((id) => scopeOf(id) === previousScope)
          ? previousScope : ids.length ? scopeOf(ids[0]) : previousScope
        if (scope !== previousScope) changeScope(scope)
        const mixedScopes = ids.some((id) => scopeOf(id) !== scope)
        ids = ids.filter((id) => scopeOf(id) === scope)
        // Expand a partially selected group to all of its (unlocked) leaves.
        const activeCount = canvas!.getActiveObjects().length
        const expected = ids
          .filter((id) => !nodeLocked(id))
          .reduce((sum, id) => sum + leavesOfNode(id).length, 0)
        if (mixedScopes || scope !== previousScope || expected !== activeCount)
          applySelection(canvas!, fabric, ids)
        reportedSelectionRef.current = ids.join(',')
        reportedScopeRef.current = enteredRef.current
        if (JSON.stringify(ids) !== JSON.stringify(selectedRef.current)) onSelect(ids)
        const mixedMessage = t('graphicMixedSelection')
        setError((previous) => mixedScopes ? mixedMessage : previous === mixedMessage ? '' : previous)
      }
      canvas.on('selection:created', onSelection)
      canvas.on('selection:updated', onSelection)
      canvas.on('selection:cleared', () => {
        if (syncingRef.current) return
        reportedSelectionRef.current = ''
        reportedScopeRef.current = enteredRef.current
        if (selectedRef.current.length) onSelect([])
        setError((previous) => previous === t('graphicMixedSelection') ? '' : previous)
      })
      canvas.on('object:modified', commitTransforms)
      canvas.on('mouse:up', (event) => {
        // A click/selection alone is not a transform. Fabric may also report
        // a completed gesture here after object:modified.
        if (toolRef.current === 'select' && event.transform?.actionPerformed) commitTransforms()
      })
      canvas.on('mouse:dblclick', (event) => {
        const leafId = (event.target?.get('data') as { graphicId?: string } | undefined)?.graphicId
        if (!leafId) return
        const entry = findGraphic(propsRef.current, leafId)
        if (!entry || !entry.ancestors.length) return
        const enteredId = enteredRef.current
        const index = entry.ancestors.findIndex((a) => a.id === enteredId)
        const next = entry.ancestors[index + 1]
        if (next && next.shape.type === 'group') {
          flushText()
          changeScope(next.id)
          onSelect([nodeForLeafWith(leafId, next.id)])
        }
      })
      canvas.on('text:editing:entered', (event) => {
        const target = event.target as Fabric.Textbox | undefined
        const leafId = (target?.get('data') as { graphicId?: string } | undefined)?.graphicId
        if (target && leafId) {
          editingRef.current = { id: leafId, target }
          attachTextInput(target)
        }
      })
      canvas.on('text:changed', (event) => {
        const target = event.target as Fabric.Textbox | undefined
        const leafId = (target?.get('data') as { graphicId?: string } | undefined)?.graphicId
        if (target && leafId && editingRef.current?.target === target) {
          updateTextGeometry(leafId, target)
          commitText(leafId, target.text ?? '')
        }
      })
      canvas.on('text:editing:exited', (event) => {
        const target = event.target as Fabric.Textbox | undefined
        const leafId = (target?.get('data') as { graphicId?: string } | undefined)?.graphicId
        if (!target || !leafId || editingRef.current?.target !== target) return
        editingRef.current = null
        detachTextInput()
        updateTextGeometry(leafId, target)
        commitText(leafId, target.text ?? '')
        if (document.activeElement === document.body) wrapRef.current?.focus({ preventScroll: true })
      })
      canvas.on('path:created', (event) => {
        const path = event.path as Fabric.Path
        canvas!.remove(path)
        const commands = path.path as unknown[][]
        if (commands.some((command) => command.some((value) => typeof value === 'number' && !Number.isFinite(value)))) {
          setError(t('graphicGeometryRejected'))
          canvas!.requestRenderAll()
          return
        }
        const points = sampleFreehand(commands)
        if (points.length < 2) {
          canvas!.requestRenderAll()
          return
        }
        const { strokeColor: color, strokeWidth: width } = styleRef.current
        if (!addObject(
          makeGraphicObject({ type: 'freehand', props: { points, stroke: { color, width } } }),
        )) canvas!.requestRenderAll()
      })
      setupDrawing(canvas, fabric)
      fitCanvas()
      await rebuild()
      if (!disposed) setReady(true)
    })().catch((e) => {
      if (!disposed) setError(String(e))
    })
    const observer = new ResizeObserver(() => fitCanvas())
    if (wrapRef.current) observer.observe(wrapRef.current)
    window.addEventListener('resize', fitCanvas)
    // Leaving the stage (Apply/Save/Preview/Undo buttons, layer list, tool
    // switch) or losing window focus finishes a text edit before the click
    // or close handler reads the draft.
    const onPointerDown = (event: PointerEvent) => {
      if (!editingRef.current) return
      const target = event.target as Element | null
      if (target && wrapRef.current?.contains(target)) return
      flushText()
    }
    const onWindowBlur = () => flushText()
    document.addEventListener('pointerdown', onPointerDown, true)
    window.addEventListener('blur', onWindowBlur)
    return () => {
      disposed = true
      disposedRef.current = true
      editingRef.current = null
      detachTextInput()
      document.removeEventListener('pointerdown', onPointerDown, true)
      window.removeEventListener('blur', onWindowBlur)
      observer.disconnect()
      window.removeEventListener('resize', fitCanvas)
      rebuildSequence.current++
      void canvas?.dispose()
      canvasRef.current = null
      for (const entry of urlsRef.current.values()) if (entry.url) URL.revokeObjectURL(entry.url)
      urlsRef.current.clear()
      pinnedUrlsRef.current.clear()
    }
    // The Fabric scene is created once per component block; later model
    // changes flow through the sync effect below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [blockId])

  function nodeForLeafWith(leafId: string, enteredId: string): string {
    const entry = findGraphic(propsRef.current, leafId)
    if (!entry) return leafId
    const index = entry.ancestors.findIndex((a) => a.id === enteredId)
    return index >= 0 ? (entry.ancestors[index + 1]?.id ?? leafId) : (entry.ancestors[0]?.id ?? leafId)
  }

  // World transform of the scope new objects are inserted into: the entered
  // group, or the canvas root.
  function toScopeTransform(worldTransform: Matrix): Matrix | null {
    return graphicScopeTransform(propsRef.current, enteredRef.current || undefined, worldTransform)
  }

  // The object's transform (and freehand points) are in world coordinates;
  // insertion converts them into the entered group's local coordinates.
  function addObject(object: GraphicObject): boolean {
    if (!isValidNewGraphicGeometry(object.shape)) {
      setError(t('graphicGeometryRejected'))
      return false
    }
    if (!canAddGraphicObjects(propsRef.current, [object])) {
      setError(t('graphicLimit'))
      return false
    }
    const local = toScopeTransform(object.transform)
    if (!local) {
      setError(t('graphicGroupTransform'))
      return false
    }
    object.transform = local
    const done = commit((canvasProps) => {
      const enteredEntry = enteredRef.current ? findGraphic(canvasProps, enteredRef.current) : undefined
      if (enteredEntry && enteredEntry.object.shape.type === 'group')
        enteredEntry.object.shape.props.children.push(structuredClone(object))
      else canvasProps.objects.push(structuredClone(object))
    })
    if (done) onSelect([object.id])
    return done
  }

  function setupDrawing(canvas: Fabric.Canvas, fabric: typeof Fabric) {
    let start: Point | null = null
    let preview: Fabric.FabricObject | null = null
    canvas.on('mouse:down', (event) => {
      const currentTool = toolRef.current
      if (currentTool === 'select' || currentTool === 'freehand' || currentTool === 'image') return
      const point = canvas.getScenePoint(event.e)
      if (!Number.isFinite(point.x) || !Number.isFinite(point.y)) {
        setError(t('graphicGeometryRejected'))
        return
      }
      start = { x: point.x, y: point.y }
      const { strokeColor: color, fillColor: fill, strokeWidth: width } = styleRef.current
      preview =
        currentTool === 'rectangle'
          ? new fabric.Rect({ width: 1, height: 1, fill, stroke: color, strokeWidth: width })
          : currentTool === 'ellipse'
            ? new fabric.Ellipse({ rx: 1, ry: 1, fill, stroke: color, strokeWidth: width })
            : currentTool === 'text'
              ? new fabric.Textbox(t('graphicText'), { width: 240, fontSize: 24, fill: '#111827' })
              : new fabric.Line([start.x, start.y, start.x, start.y], { stroke: color, strokeWidth: width })
      preview.set({ originX: 'center', originY: 'center', left: start.x, top: start.y, selectable: false, evented: false })
      canvas.add(preview)
      canvas.requestRenderAll()
    })
    canvas.on('mouse:move', (event) => {
      if (!start || !preview) return
      const point = canvas.getScenePoint(event.e)
      if (!Number.isFinite(point.x) || !Number.isFinite(point.y)) return
      const currentTool = toolRef.current
      if (currentTool === 'rectangle' || currentTool === 'ellipse') {
        const width = Math.max(1, Math.abs(point.x - start.x))
        const height = Math.max(1, Math.abs(point.y - start.y))
        if (preview instanceof fabric.Ellipse) preview.set({ rx: width / 2, ry: height / 2 })
        else preview.set({ width, height })
        preview.set({ left: (start.x + point.x) / 2, top: (start.y + point.y) / 2 })
      } else if (currentTool === 'line' || currentTool === 'arrow') {
        preview.set({ x2: point.x, y2: point.y } as Partial<Fabric.Line>)
        preview.setCoords()
      }
      canvas.requestRenderAll()
    })
    canvas.on('mouse:up', (event) => {
      const currentTool = toolRef.current
      if (!start || currentTool === 'select' || currentTool === 'freehand' || currentTool === 'image') return
      const point = canvas.getScenePoint(event.e)
      const origin = start
      start = null
      if (preview) canvas.remove(preview)
      preview = null
      if (!Number.isFinite(point.x) || !Number.isFinite(point.y)) {
        setError(t('graphicGeometryRejected'))
        setTool('select')
        canvas.requestRenderAll()
        return
      }
      const { strokeColor: color, fillColor: fill, strokeWidth: width } = styleRef.current
      const dx = point.x - origin.x
      const dy = point.y - origin.y
      const dragged = Math.abs(dx) > 4 || Math.abs(dy) > 4
      let object: GraphicObject
      if (currentTool === 'rectangle' || currentTool === 'ellipse') {
        // Clamp like the preview: a purely horizontal/vertical drag must
        // not produce a zero-size shape the contract rejects.
        const w = dragged ? Math.max(1, Math.abs(dx)) : 160
        const h = dragged ? Math.max(1, Math.abs(dy)) : 100
        const x = dragged ? Math.min(origin.x, point.x) : origin.x
        const y = dragged ? Math.min(origin.y, point.y) : origin.y
        object = makeGraphicObject(
          currentTool === 'rectangle'
            ? { type: 'rectangle', props: { width: w, height: h, radius: 0, paint: { fill, stroke: { color, width } } } }
            : { type: 'ellipse', props: { width: w, height: h, paint: { fill, stroke: { color, width } } } },
          translateMatrix(x, y),
        )
      } else if (currentTool === 'line' || currentTool === 'arrow') {
        const end = dragged ? { x: dx, y: dy } : { x: 160, y: 0 }
        object = makeGraphicObject(
          currentTool === 'line'
            ? { type: 'line', props: { start: { x: 0, y: 0 }, end, stroke: { color, width } } }
            : { type: 'arrow', props: { start: { x: 0, y: 0 }, end, stroke: { color, width }, head_size: 16 } },
          translateMatrix(origin.x, origin.y),
        )
      } else {
        object = makeGraphicObject(
          {
            type: 'text',
            props: { text: t('graphicText'), width: 240, font_size: 24, color: '#111827', alignment: 'left', bold: false, italic: false },
          },
          translateMatrix(origin.x, origin.y),
        )
        pendingEditRef.current = object.id
      }
      if (!addObject(object)) {
        pendingEditRef.current = ''
        canvas.requestRenderAll()
      }
      setTool('select')
    })
  }

  const propsJson = JSON.stringify(props)
  const assetsJson = JSON.stringify([...neededAssetIds()].sort())
  // An external model change (Undo/Redo, Inspector, import) invalidates the
  // remembered commit result; our own commit landing in props does not.
  useEffect(() => {
    if (propsJson === prevPropsJsonRef.current) return
    prevPropsJsonRef.current = propsJson
    if (propsJson !== lastJsonRef.current) {
      lastJsonRef.current = ''
      lastBaseJsonRef.current = ''
    }
  }, [propsJson])
  useEffect(() => {
    evictUrls()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [propsJson, draft, version.session, version.revision])
  // Sync every model change into Fabric. Own commits are not exempt: adding
  // or removing objects is not yet reflected in the scene, and rebuilding
  // from the model keeps one source of truth for geometry and selection.
  // The exception is text typed in place, which the scene already shows.
  useEffect(() => {
    if (!ready) return
    const assetsChanged = assetsJson !== rebuiltAssetsRef.current
    if (propsJson === rebuiltJsonRef.current && !assetsChanged) return
    rebuiltJsonRef.current = propsJson
    rebuiltAssetsRef.current = assetsJson
    if (!assetsChanged && propsJson === suppressRebuildJsonRef.current) {
      suppressRebuildJsonRef.current = ''
      return
    }
    suppressRebuildJsonRef.current = ''
    if (editingRef.current) {
      // An external Undo/Redo or Inspector edit wins over the stale scene.
      // Do not flush the previous Fabric text back into the restored model.
      const target = editingRef.current.target
      const hadFocus = target.hiddenTextarea === document.activeElement
      editingRef.current = null
      detachTextInput()
      if (target.isEditing) target.exitEditing()
      if (hadFocus) wrapRef.current?.focus({ preventScroll: true })
    }
    void rebuild().catch((e) => {
      if (!disposedRef.current) setError(String(e))
    })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [propsJson, assetsJson, ready])
  useEffect(() => {
    const canvas = canvasRef.current
    const fabric = fabricRef.current
    if (!canvas || !fabric || !ready) return
    canvas.isDrawingMode = tool === 'freehand'
    canvas.selection = tool === 'select'
    // Drawing tools must not move existing objects: while one is active,
    // leaves and render groups take no events, so a drag on top of an
    // object only creates the new shape. Select restores events.
    const interactive = tool === 'select'
    for (const object of [...leavesRef.current.values(), ...groupsRef.current.values()]) {
      const visible = object.visible !== false
      object.set({ evented: interactive && visible, selectable: interactive && visible })
    }
    if (interactive) applySelection(canvas, fabric, selectedRef.current)
    else if (!editingRef.current) canvas.discardActiveObject()
    canvas.requestRenderAll()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tool, ready])
  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas || !ready || tool !== 'freehand') return
    const fabric = fabricRef.current!
    const brush = new fabric.PencilBrush(canvas)
    brush.color = strokeColor
    brush.width = strokeWidth
    canvas.freeDrawingBrush = brush
  }, [tool, strokeColor, strokeWidth, ready])
  useEffect(() => {
    fitCanvas()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [zoom, props.width, props.height, ready])
  useEffect(() => {
    const canvas = canvasRef.current
    const fabric = fabricRef.current
    // A selection that originated in Fabric is already applied; re-applying
    // it would discard the active object and cancel an in-progress drag.
    if (canvas && fabric && ready && !editingRef.current &&
        (selectedIds.join(',') !== reportedSelectionRef.current || entered !== reportedScopeRef.current))
      applySelection(canvas, fabric, selectedIds)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedIds.join(','), ready, entered])

  useEffect(() => {
    const entry = entered ? findGraphic(props, entered) : undefined
    if (entered && entry?.object.shape.type !== 'group') {
      exitGroup()
      return
    }
    // Undo/Redo can delete or reparent a selected object. Do not leave a
    // stale selection that no longer belongs to the active scope.
    const valid = selectedIds.filter((id) => {
      const selected = findGraphic(props, id)
      return selected && (selected.parent?.id ?? '') === entered
    })
    if (valid.length !== selectedIds.length) onSelect(valid)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [entered, props, selectedIds.join(',')])
  const entries = graphicEntries(props.objects)
  const selectedEntries = selectedIds
    .map((id) => findGraphic(props, id))
    .filter((e): e is NonNullable<typeof e> => !!e)
  const canGroup = selectedEntries.length >= 2 &&
    selectedEntries.every((e) => (e.parent?.id ?? '') === entered)
  const canUngroup = selectedEntries.length === 1 && selectedEntries[0].object.shape.type === 'group'

  function duplicateSelected() {
    if (!selectedEntries.length) return
    const copies = selectedEntries.map((entry) => ({ after: entry.object.id, copy: duplicateGraphic(entry.object) }))
    if (!canAddGraphicObjects(propsRef.current, copies.map(({ copy }) => copy))) {
      setError(t('graphicLimit'))
      return
    }
    const done = commit((canvasProps) => {
      for (const { after, copy } of copies) {
        const found = findGraphic(canvasProps, after)
        if (!found) continue
        const list = found.parent?.shape.type === 'group' ? found.parent.shape.props.children : canvasProps.objects
        list.splice(list.findIndex((o) => o.id === after) + 1, 0, structuredClone(copy))
      }
    })
    if (done) onSelect(copies.map(({ copy }) => copy.id))
  }
  function deleteSelected() {
    if (!selectedIds.length) return
    if (commit((canvasProps) => removeGraphics(canvasProps, selectedIds))) onSelect([])
  }
  // Copy records each object's world transform; paste converts back into
  // the current scope, so world geometry survives entering/leaving groups.
  // The system clipboard only carries an opaque marker for this copy: if
  // the user copies something else afterwards, the marker no longer
  // matches and paste falls through to the editor's image/component paste.
  function copySelected(): string | undefined {
    const marker = 'orchestrator-graphic-objects:' + crypto.randomUUID()
    const items = selectedEntries.map((entry) => ({ object: structuredClone(entry.object), world: entry.world }))
    const files: Record<string, Asset> = {}
    for (const { object } of graphicEntries(items.map((item) => item.object))) {
      if (object.shape.type !== 'image') continue
      const key = object.shape.props.asset
      const asset = draftRef.current.files[key]
      if (!asset) {
        onClipboardChange(null)
        setError(t('graphicClipboardImageUnavailable'))
        return undefined
      }
      files[key] = { ...asset }
    }
    const clipboardVersion = { ...versionRef.current }
    // Keep the copy and its image leases at the document editor boundary:
    // Preview/Resources unmount the drawing surface, not the same document.
    onClipboardChange({ blockId, marker, items, version: clipboardVersion, files })
    setError('')
    return marker
  }
  function pasteObjects(clipboard: GraphicClipboard) {
    if (!clipboard.items.length) return
    if (clipboard.blockId !== blockId || clipboard.version.session !== versionRef.current.session ||
        clipboard.version.revision !== versionRef.current.revision) {
      setError(t('graphicCopyAgain'))
      return
    }
    const enteredEntry = enteredRef.current ? findGraphic(propsRef.current, enteredRef.current) : undefined
    const enteredDepth =
      enteredEntry && enteredEntry.object.shape.type === 'group' ? enteredEntry.depth + 1 : 0
    const pasted: GraphicObject[] = []
    for (const item of clipboard.items) {
      const copy = structuredClone(item.object)
      reidentifyGraphics([copy])
      const local = toScopeTransform(multiplyMatrix(translateMatrix(16, 16), item.world))
      if (!local || enteredDepth + graphicGroupDepth([copy]) > 20) {
        setError(t('graphicGroupTransform'))
        return
      }
      copy.transform = local
      pasted.push(copy)
    }
    if (!canAddGraphicObjects(propsRef.current, pasted)) {
      setError(t('graphicLimit'))
      return
    }
    const done = change((d) => {
      const block = find(d, blockId)
      if (block.content.type !== 'graphic-canvas') throw Error(t('stale'))
      const canvasProps = block.content.props
      const remap = new Map<string, string>()
      for (const [key, file] of Object.entries(clipboard.files)) {
        const existing = assetKeyForToken(d, file.token)
        if (existing && imageExtension(existing) !== imageExtension(key))
          throw Error(t('graphicClipboardImageUnavailable'))
        remap.set(key, pasteAsset(d, key, file))
      }
      const objects = structuredClone(pasted)
      remapGraphicAssets({ ...canvasProps, background: undefined, objects }, remap)
      const target = enteredRef.current ? findGraphic(canvasProps, enteredRef.current) : undefined
      const list =
        target && target.object.shape.type === 'group' ? target.object.shape.props.children : canvasProps.objects
      list.push(...objects)
    }) as unknown
    if (done !== false) {
      setError('')
      onSelect(pasted.map((o) => o.id))
    }
  }
  async function addExistingImage(key: string) {
    if (!key) return
    const startJson = JSON.stringify(propsRef.current)
    const startDraft = draftRef.current
    const startVersion = { ...versionRef.current }
    const startEntered = enteredRef.current
    const startSelection = selectedRef.current.join(',')
    const id = assetId(key)
    if (id) pinnedUrlsRef.current.add(id)
    let added = false
    try {
      const image = await loadImage(key)
      // An Undo, scope change, or selection change while decoding makes
      // this insertion stale; it must not write into the current history.
      if (
        disposedRef.current ||
        draftRef.current !== startDraft ||
        versionRef.current.session !== startVersion.session ||
        versionRef.current.revision !== startVersion.revision ||
        assetId(key) !== id ||
        JSON.stringify(propsRef.current) !== startJson ||
        enteredRef.current !== startEntered ||
        selectedRef.current.join(',') !== startSelection
      )
        return
      const size = graphicImageInitialSize(image.naturalWidth, image.naturalHeight)
      added = addObject(
        makeGraphicObject(
          {
            type: 'image',
            props: { asset: key, ...size },
          },
          translateMatrix(24, 24),
        ),
      )
    } catch (e) {
      if (!disposedRef.current) setError(String(e))
    } finally {
      if (id) pinnedUrlsRef.current.delete(id)
      if (!added) evictUrls()
    }
  }

  const layerRows = [...entries].reverse()
  return (
    <div
      className="ex-graphic-editor"
      data-graphic-editor={blockId}
      data-graphic-scope={entered}
      onClick={(e) => e.stopPropagation()}
      onContextMenu={(e) => e.stopPropagation()}
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.preventDefault()
        e.stopPropagation()
        const file = e.dataTransfer.files[0]
        if (file) onImportFile(file, enteredRef.current || undefined)
      }}
      onCopy={(e) => {
        const target = e.target as Element
        if (target.closest('input,textarea,select,[contenteditable=true]')) return
        e.preventDefault()
        e.stopPropagation()
        if (!selectedIds.length) return
        const marker = copySelected()
        if (marker) e.clipboardData.setData('text/plain', marker)
      }}
      onPaste={(e) => {
        const target = e.target as Element
        if (target.closest('input,textarea,select,[contenteditable=true]')) return
        const data = e.clipboardData
        // External content (a copied screenshot, text, HTML) is not ours:
        // leave it to the editor's paste routing, which imports the image
        // into this canvas. Only our exact marker pastes graphic objects.
        if (!data || data.files.length || data.getData('text/html')) return
        if (Array.from(data.types).some((type) => type.startsWith('image/'))) return
        const marker = data.getData('text/plain')
        if (!isGraphicClipboardMarker(marker)) return
        e.preventDefault()
        e.stopPropagation()
        if (!clipboard || marker !== clipboard.marker) {
          setError(t('graphicCopyAgain'))
          return
        }
        pasteObjects(clipboard)
      }}
      onKeyDown={(e) => {
        const target = e.target as Element
        if (target.closest('input,textarea,select,[contenteditable=true]') ||
            e.nativeEvent.isComposing || e.keyCode === 229) return
        const mod = e.ctrlKey || e.metaKey
        const key = e.key.toLowerCase()
        if (e.key === 'Delete' || e.key === 'Backspace') {
          e.preventDefault()
          e.stopPropagation()
          if (selectedIds.length) deleteSelected()
        } else if (mod && key === 'd') {
          e.preventDefault()
          e.stopPropagation()
          if (selectedIds.length) duplicateSelected()
        } else if (mod && key === 'c') {
          // Keep the default copy action only for a graphic selection.
          // An empty selection must not fall through to document copy.
          if (!selectedIds.length) e.preventDefault()
          e.stopPropagation()
        } else if (e.key === 'Escape') {
          e.stopPropagation()
          flushText()
          if (entered) exitGroup()
          else setTool('select')
        } else if (e.key.startsWith('Arrow') && selectedIds.length) {
          e.preventDefault()
          e.stopPropagation()
          const step = e.shiftKey ? 10 : 1
          const dx = e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0
          const dy = e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0
          const movable = selectedIds.filter((id) => !nodeLocked(id))
          if (!movable.length) {
            setError(t('graphicTransformRejected'))
            return
          }
          const transforms = new Map<string, Matrix>()
          for (const id of movable) {
            const entry = findGraphic(propsRef.current, id)
            if (!entry) continue
            const next = graphicScopeTransform(propsRef.current, entry.parent?.id,
              multiplyMatrix(translateMatrix(dx, dy), entry.world))
            if (!next) {
              setError(t('graphicTransformRejected'))
              return
            }
            transforms.set(id, next)
          }
          const moved = commit((canvasProps) => {
            for (const [id, next] of transforms) {
              const entry = findGraphic(canvasProps, id)
              if (entry) entry.object.transform = next
            }
          }, 'graphic-nudge-' + movable.join(','))
          if (moved && movable.length < selectedIds.length)
            setError(t('graphicLockedSkipped'))
        }
        // Ctrl+V is deliberately not intercepted: the paste event carries
        // the real clipboard contents and decides what gets pasted.
      }}
    >
      <div className="ex-bar ex-graphic-tools" data-example-search-exclude>
        {tools.map((name) => (
          <button
            key={name}
            aria-pressed={tool === name}
            className={tool === name ? 'ex-primary' : undefined}
            onClick={() => {
              flushText()
              if (name === 'image') onPickImage(enteredRef.current || undefined)
              else setTool(name)
            }}
          >
            {t('graphicTool-' + name)}
          </button>
        ))}
        <label>
          {t('graphicFill')}
          <input type="color" aria-describedby={drawingHelp} value={fillColor} onChange={(e) => setFillColor(e.target.value)} />
        </label>
        <label>
          {t('graphicStroke')}
          <input type="color" aria-describedby={drawingHelp} value={strokeColor} onChange={(e) => setStrokeColor(e.target.value)} />
        </label>
        <label>
          {t('thickness')}
          <input
            type="number"
            aria-describedby={drawingHelp}
            min={0.1}
            max={100}
            step={0.5}
            value={strokeWidth}
            onChange={(e) => setStrokeWidth(Math.min(100, Math.max(0.1, Number(e.target.value) || 1)))}
          />
        </label>
        <button onClick={() => setZoom((z) => Math.min(4, z * 1.25))}>{t('graphicZoomIn')}</button>
        <button onClick={() => setZoom((z) => Math.max(0.25, z / 1.25))}>{t('graphicZoomOut')}</button>
        <button onClick={() => setZoom(1)}>{t('graphicZoomFit')}</button>
        <button
          disabled={!!props.background?.locked}
          onClick={() => {
            flushText()
            onPickBackground()
          }}
        >
          {t('graphicSetBackground')}
        </button>
        <select
          aria-label={t('graphicExistingImage')}
          aria-describedby={drawingHelp}
          value=""
          onChange={(e) => void addExistingImage(e.target.value)}
        >
          <option value="">{t('graphicExistingImage')}</option>
          {Object.keys(draft.files)
            .filter((key) => /\.(png|bmp|jpe?g|gif|webp)$/i.test(key))
            .map((key) => (
              <option key={key} value={key}>
                {key}
              </option>
            ))}
        </select>
      </div>
      <p id={drawingHelp} className="ex-field-help">{t('help.drawingTools')}</p>
      <div className="ex-bar ex-graphic-tools" data-example-search-exclude>
        <button disabled={!canGroup} onClick={() => {
          const groupId = 'g-' + crypto.randomUUID()
          const outcome = { accepted: false }
          if (commit((canvasProps) => { outcome.accepted = !!groupGraphics(canvasProps, selectedIds, groupId) }))
            onSelect([groupId])
          else if (!outcome.accepted) setError(t('graphicGroupLimit'))
        }}>
          {t('graphicGroup')}
        </button>
        <button disabled={!canUngroup} onClick={() => {
          let childIds: string[] = []
          if (commit((canvasProps) => { childIds = ungroupGraphic(canvasProps, selectedIds[0]) }) && childIds.length)
            onSelect(childIds)
          else if (!childIds.length) setError(t('graphicTransformRejected'))
        }}>
          {t('graphicUngroup')}
        </button>
        {(['left', 'center', 'right', 'top', 'middle', 'bottom'] as AlignMode[]).map((mode) => (
          <button
            key={mode}
            disabled={!canGroup}
            onClick={() => {
              const fabric = fabricRef.current
              const outcome: { value?: ReturnType<typeof alignGraphics> } = {}
              commit((canvasProps) => {
                outcome.value = alignGraphics(canvasProps, selectedIds, mode, fabric
                  ? (text) => graphicTextboxBounds(createGraphicTextbox(fabric, text))
                  : undefined)
              })
              if (outcome.value === 'rejected') setError(t('graphicAlignRejected'))
              else if (outcome.value === 'unchanged') setError('')
            }}
          >
            {t('graphicAlign-' + mode)}
          </button>
        ))}
        <button disabled={!selectedIds.length} onClick={duplicateSelected}>
          {t('duplicate')}
        </button>
        <button disabled={!selectedIds.length} onClick={deleteSelected}>
          {t('delete')}
        </button>
        {entered && (
          <button
            onClick={() => {
              flushText()
              exitGroup()
            }}
          >
            {t('graphicExitGroup')}
          </button>
        )}
      </div>
      {error && <div role="alert">{error}</div>}
      {viewportLimited && <div role="status" data-example-search-exclude>{t('graphicViewportLimited')}</div>}
      <div className="ex-block" data-component={blockId} style={contentStyle}>
        <div className="ex-graphic-stage" ref={wrapRef} tabIndex={0}
          onPointerDownCapture={(event) => {
            if (!editingRef.current && !(event.target as Element).closest('input,textarea,select,[contenteditable=true]'))
              event.currentTarget.focus({ preventScroll: true })
          }}>
          <div ref={surfaceRef}><canvas ref={canvasElRef} /></div>
        </div>
      </div>
      <div className="ex-graphic-layers" data-example-search-exclude>
        <strong>{t('graphicLayers')}</strong>
        {!layerRows.length && <span>{t('graphicNoObjects')}</span>}
        {layerRows.map(({ object, depth }) => (
          <div
            key={object.id}
            className={'ex-graphic-layer' + (selectedIds.includes(object.id) ? ' active' : '')}
            style={{ paddingLeft: depth * 16 }}
          >
            <button
              aria-current={selectedIds.includes(object.id)}
              onClick={() => {
                flushText()
                const entry = findGraphic(props, object.id)
                changeScope(entry?.parent?.id ?? '')
                onSelect([object.id])
              }}
              onDoubleClick={() => {
                if (object.shape.type === 'group') {
                  flushText()
                  changeScope(object.id)
                  onSelect([])
                }
              }}
            >
              {t('graphicShape-' + object.shape.type)}
            </button>
            <button aria-label={t('graphicMoveFront')} onClick={() => commit((c) => reorderGraphic(c, object.id, 1))}>
              ↑
            </button>
            <button aria-label={t('graphicMoveBack')} onClick={() => commit((c) => reorderGraphic(c, object.id, -1))}>
              ↓
            </button>
            <button
              aria-pressed={object.visible}
              onClick={() =>
                commit((c) => {
                  const entry = findGraphic(c, object.id)
                  if (entry) entry.object.visible = !entry.object.visible
                })
              }
            >
              {t(object.visible ? 'graphicHide' : 'graphicShow')}
            </button>
            <button
              aria-pressed={object.locked}
              onClick={() =>
                commit((c) => {
                  const entry = findGraphic(c, object.id)
                  if (entry) entry.object.locked = !entry.object.locked
                })
              }
            >
              {t(object.locked ? 'graphicUnlock' : 'graphicLock')}
            </button>
          </div>
        ))}
      </div>
    </div>
  )
}
