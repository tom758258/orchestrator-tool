import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type * as Fabric from 'fabric'
import { useText } from './bridge'
import { find, type Draft, type Version } from './model'
import type { Change } from './Inspector'
import {
  alignGraphics,
  arrowHead,
  backgroundRect,
  duplicateGraphic,
  findGraphic,
  graphicCount,
  graphicEntries,
  groupGraphics,
  identityMatrix,
  invertMatrix,
  localBounds,
  makeGraphicObject,
  multiplyMatrix,
  reidentifyGraphics,
  removeGraphics,
  reorderGraphic,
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

// Fabric renders leaf objects flat; groups exist only in the model. A leaf's
// selectable node is its top-level ancestor, or the child of the group the
// user has entered. Fabric matrices map centered local coordinates, so the
// model matrix is recovered by translating by the local bounds center.
function fabricMatrix(object: GraphicObject, world: Matrix): Matrix {
  const bounds = localBounds(object)
  const center = { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2 }
  return multiplyMatrix(world, translateMatrix(center.x, center.y))
}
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
  draft,
  version,
  change,
  selectedIds,
  onSelect,
  onPickImage,
  onPickBackground,
  onImportFile,
}: {
  blockId: string
  props: GraphicCanvasProps
  draft: Draft
  version: Version
  change: Change
  selectedIds: string[]
  onSelect: (ids: string[]) => void
  onPickImage: () => void
  onPickBackground: () => void
  onImportFile: (file: File) => void
}) {
  const t = useText()
  const [tool, setTool] = useState<Tool>('select')
  const [zoom, setZoom] = useState(1)
  const [entered, setEntered] = useState('')
  const [strokeColor, setStrokeColor] = useState('#1d4ed8')
  const [fillColor, setFillColor] = useState('#93c5fd')
  const [strokeWidth, setStrokeWidth] = useState(3)
  const [ready, setReady] = useState(false)
  const [error, setError] = useState('')
  const wrapRef = useRef<HTMLDivElement>(null)
  const canvasElRef = useRef<HTMLCanvasElement>(null)
  const fabricRef = useRef<typeof Fabric | null>(null)
  const canvasRef = useRef<Fabric.Canvas | null>(null)
  const leavesRef = useRef(new Map<string, Fabric.FabricObject>())
  const infoRef = useRef(new Map<string, LeafInfo>())
  const propsRef = useRef(props)
  propsRef.current = props
  const draftRef = useRef(draft)
  draftRef.current = draft
  const selectedRef = useRef(selectedIds)
  selectedRef.current = selectedIds
  const toolRef = useRef(tool)
  toolRef.current = tool
  const enteredRef = useRef(entered)
  enteredRef.current = entered
  const styleRef = useRef({ strokeColor, fillColor, strokeWidth })
  styleRef.current = { strokeColor, fillColor, strokeWidth }
  const lastJsonRef = useRef('')
  const rebuiltJsonRef = useRef('')
  const reportedSelectionRef = useRef('')
  const syncingRef = useRef(false)
  const urlsRef = useRef(new Map<string, string>())
  const clipboardRef = useRef<GraphicObject[]>([])
  const pendingEditRef = useRef('')
  const containerWidthRef = useRef(0)

  const commit = (mutate: (canvas: GraphicCanvasProps) => void, group?: string) => {
    // Record the expected result so the sync effect does not rebuild the
    // Fabric scene for a change it already shows.
    const preview = structuredClone(propsRef.current)
    mutate(preview)
    const previewJson = JSON.stringify(preview)
    // Fabric can report one gesture through both object:modified and
    // mouse:up before React re-renders; an identical result is a no-op and
    // must not become a second history entry.
    if (previewJson === lastJsonRef.current) return
    lastJsonRef.current = previewJson
    change((d) => {
      const block = find(d, blockId)
      if (block.content.type === 'graphic-canvas') mutate(block.content.props)
    }, group)
  }

  async function assetUrl(key: string): Promise<string> {
    const file = draftRef.current.files[key]
    if (!file) throw Error('Missing graphic asset')
    const id = `${version.session}:${version.revision}:${file.token}:${key}`
    const cached = urlsRef.current.get(id)
    if (cached) return cached
    const bytes = await invoke<ArrayBuffer>('example_image', { token: file.token, version, key })
    const url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
    urlsRef.current.set(id, url)
    return url
  }
  async function loadImage(key: string) {
    const url = await assetUrl(key)
    const image = new Image()
    await new Promise<void>((resolve, reject) => {
      image.onload = () => resolve()
      image.onerror = () => reject(Error('Image decode failed'))
      image.src = url
    })
    return image
  }

  function nodeForLeaf(leafId: string): string {
    const entry = findGraphic(propsRef.current, leafId)
    if (!entry) return leafId
    const enteredId = enteredRef.current
    if (enteredId) {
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

  function applySelection(canvas: Fabric.Canvas, fabric: typeof Fabric, ids: string[]) {
    reportedSelectionRef.current = ids.join(',')
    const objects = ids.flatMap((id) =>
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
          if (sequence === rebuildSequence.current) setError(String(e))
        }
      }),
    )
    if (sequence !== rebuildSequence.current || canvasRef.current !== canvas) return
    syncingRef.current = true
    try {
      canvas.clear()
      canvas.backgroundColor = '#ffffff'
      leavesRef.current.clear()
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
      for (const entry of entries) {
        const object = entry.object
        if (object.shape.type === 'group') continue
        const fabricObject = toFabric(fabric, object, images)
        if (!fabricObject) continue
        const bounds = localBounds(object)
        const center = { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2 }
        const info: LeafInfo = { nodeId: nodeForLeaf(object.id), world: entry.world, center }
        if (object.shape.type === 'image') {
          const image = images.get(object.shape.props.asset)
          if (image)
            info.imageScale = {
              x: image.naturalWidth / object.shape.props.width,
              y: image.naturalHeight / object.shape.props.height,
            }
        }
        const matrix = fabricMatrix(object, entry.world)
        const adjusted =
          object.shape.type === 'image' && info.imageScale
            ? multiplyMatrix(matrix, [1 / info.imageScale.x, 0, 0, 1 / info.imageScale.y, 0, 0])
            : matrix
        const decomposed = fabric.util.qrDecompose(adjusted as Fabric.TMat2D)
        const effectiveVisible = object.visible && entry.ancestors.every((a) => a.visible)
        const effectiveLocked = object.locked || entry.ancestors.some((a) => a.locked)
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
          opacity: entry.ancestors.reduce((value, a) => value * a.opacity, object.opacity),
          visible: effectiveVisible,
          selectable: effectiveVisible,
          evented: effectiveVisible,
          lockMovementX: effectiveLocked,
          lockMovementY: effectiveLocked,
          lockRotation: effectiveLocked,
          lockScalingX: effectiveLocked,
          lockScalingY: effectiveLocked,
          hasControls: !effectiveLocked,
        })
        fabricObject.set('data', { graphicId: object.id })
        leavesRef.current.set(object.id, fabricObject)
        infoRef.current.set(object.id, info)
        canvas.add(fabricObject)
      }
      canvas.requestRenderAll()
    } finally {
      syncingRef.current = false
    }
    applySelection(canvas, fabric, selectedRef.current)
    if (pendingEditRef.current) {
      const target = leavesRef.current.get(pendingEditRef.current)
      pendingEditRef.current = ''
      if (target && 'enterEditing' in target) {
        canvas.setActiveObject(target)
        ;(target as Fabric.Textbox).enterEditing()
        ;(target as Fabric.Textbox).selectAll()
      }
    }
  }
  const rebuildSequence = useRef(0)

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
        return new fabric.Textbox(shape.props.text, {
          width: shape.props.width,
          fontSize: shape.props.font_size,
          fill: shape.props.color,
          textAlign: (['left','center','right','justify'].includes(shape.props.alignment) ? shape.props.alignment : 'left') as 'left' | 'center' | 'right' | 'justify',
          fontWeight: shape.props.bold ? 'bold' : 'normal',
          fontStyle: shape.props.italic ? 'italic' : 'normal',
        })
      case 'image': {
        const image = images.get(shape.props.asset)
        return image ? new fabric.FabricImage(image) : null
      }
      case 'group':
        return null
    }
  }

  function commitTransforms() {
    const canvas = canvasRef.current
    if (!canvas || syncingRef.current) return
    const active = canvas.getActiveObjects()
    if (!active.length) return
    const updates = new Map<string, Matrix>()
    for (const fabricObject of active) {
      const leafId = (fabricObject.get('data') as { graphicId?: string } | undefined)?.graphicId
      if (!leafId) continue
      const info = infoRef.current.get(leafId)
      const entry = findGraphic(propsRef.current, leafId)
      if (!info || !entry) continue
      const nodeId = nodeForLeaf(leafId)
      if (updates.has(nodeId)) continue
      const nodeEntry = findGraphic(propsRef.current, nodeId)
      if (!nodeEntry) continue
      const parentWorld = nodeEntry.ancestors.reduce<Matrix>(
        (world, ancestor) => multiplyMatrix(world, ancestor.transform),
        identityMatrix(),
      )
      const newWorld = modelWorldMatrix(info, fabricObject.calcTransformMatrix() as Matrix)
      const delta = multiplyMatrix(newWorld, invertMatrix(info.world))
      const local = multiplyMatrix(
        invertMatrix(parentWorld),
        multiplyMatrix(delta, multiplyMatrix(parentWorld, nodeEntry.object.transform)),
      )
      if (local.some((value) => !Number.isFinite(value) || Math.abs(value) > 1_000_000)) continue
      updates.set(nodeId, local)
    }
    if (!updates.size) return
    const preview = structuredClone(propsRef.current)
    for (const [id, transform] of updates) {
      const entry = findGraphic(preview, id)
      if (entry) entry.object.transform = transform
    }
    if (JSON.stringify(preview) === JSON.stringify(propsRef.current)) return
    commit((canvasProps) => {
      for (const [id, transform] of updates) {
        const entry = findGraphic(canvasProps, id)
        if (entry) entry.object.transform = transform
      }
    })
  }

  function fitCanvas() {
    const canvas = canvasRef.current
    const wrap = wrapRef.current
    if (!canvas || !wrap) return
    const width = wrap.clientWidth
    if (!width) return
    containerWidthRef.current = width
    const scale = (width / propsRef.current.width) * zoomRef.current
    canvas.setDimensions({ width: propsRef.current.width * scale, height: propsRef.current.height * scale })
    canvas.setZoom(scale)
    canvas.requestRenderAll()
  }
  const zoomRef = useRef(zoom)
  zoomRef.current = zoom

  useEffect(() => {
    let disposed = false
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
        const ids = [
          ...new Set(
            canvas!
              .getActiveObjects()
              .map((o) => (o.get('data') as { graphicId?: string } | undefined)?.graphicId)
              .filter((id): id is string => !!id)
              .map((id) => nodeForLeaf(id)),
          ),
        ]
        // Expand a partially selected group to all of its leaves.
        const activeCount = canvas!.getActiveObjects().length
        const expected = ids.reduce((sum, id) => sum + leavesOfNode(id).length, 0)
        if (expected !== activeCount) applySelection(canvas!, fabric, ids)
        reportedSelectionRef.current = ids.join(',')
        if (JSON.stringify(ids) !== JSON.stringify(selectedRef.current)) onSelect(ids)
      }
      canvas.on('selection:created', onSelection)
      canvas.on('selection:updated', onSelection)
      canvas.on('selection:cleared', () => {
        if (syncingRef.current) return
        reportedSelectionRef.current = ''
        if (selectedRef.current.length) onSelect([])
      })
      canvas.on('object:modified', commitTransforms)
      canvas.on('mouse:up', () => {
        if (toolRef.current === 'select') commitTransforms()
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
          setEntered(next.id)
          onSelect([nodeForLeafWith(leafId, next.id)])
        }
      })
      canvas.on('text:editing:exited', (event) => {
        const target = event.target as Fabric.Textbox | undefined
        const leafId = (target?.get('data') as { graphicId?: string } | undefined)?.graphicId
        if (!target || !leafId) return
        const entry = findGraphic(propsRef.current, leafId)
        if (!entry || entry.object.shape.type !== 'text') return
        const text = target.text ?? ''
        if (text === entry.object.shape.props.text) return
        commit((canvasProps) => {
          const found = findGraphic(canvasProps, leafId)
          if (found && found.object.shape.type === 'text') found.object.shape.props.text = text
        })
      })
      canvas.on('path:created', (event) => {
        const path = event.path as Fabric.Path
        canvas!.remove(path)
        const raw: Point[] = []
        for (const command of path.path as unknown[][]) {
          const numbers = command.filter((value): value is number => typeof value === 'number')
          if (numbers.length >= 2) raw.push({ x: numbers[numbers.length - 2], y: numbers[numbers.length - 1] })
        }
        if (raw.length < 2) return
        const stride = Math.max(1, Math.ceil(raw.length / 2000))
        const points = raw.filter((_, i) => i % stride === 0 || i === raw.length - 1)
        const { strokeColor: color, strokeWidth: width } = styleRef.current
        addObject(
          makeGraphicObject({ type: 'freehand', props: { points, stroke: { color, width } } }),
        )
      })
      setupDrawing(canvas, fabric)
      fitCanvas()
      await rebuild()
      if (!disposed) setReady(true)
    })().catch((e) => setError(String(e)))
    const observer = new ResizeObserver(() => fitCanvas())
    if (wrapRef.current) observer.observe(wrapRef.current)
    return () => {
      disposed = true
      observer.disconnect()
      rebuildSequence.current++
      void canvas?.dispose()
      canvasRef.current = null
      for (const url of urlsRef.current.values()) URL.revokeObjectURL(url)
      urlsRef.current.clear()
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

  function addObject(object: GraphicObject) {
    if (graphicCount(propsRef.current.objects) >= 1000) {
      setError(t('graphicLimit'))
      return
    }
    commit((canvasProps) => {
      const enteredEntry = enteredRef.current ? findGraphic(canvasProps, enteredRef.current) : undefined
      if (enteredEntry && enteredEntry.object.shape.type === 'group')
        enteredEntry.object.shape.props.children.push(object)
      else canvasProps.objects.push(object)
    })
    onSelect([object.id])
  }

  function setupDrawing(canvas: Fabric.Canvas, fabric: typeof Fabric) {
    let start: Point | null = null
    let preview: Fabric.FabricObject | null = null
    canvas.on('mouse:down', (event) => {
      const currentTool = toolRef.current
      if (currentTool === 'select' || currentTool === 'freehand' || currentTool === 'image') return
      const point = canvas.getScenePoint(event.e)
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
      const { strokeColor: color, fillColor: fill, strokeWidth: width } = styleRef.current
      const dx = point.x - origin.x
      const dy = point.y - origin.y
      const dragged = Math.abs(dx) > 4 || Math.abs(dy) > 4
      let object: GraphicObject
      if (currentTool === 'rectangle' || currentTool === 'ellipse') {
        const w = dragged ? Math.abs(dx) : 160
        const h = dragged ? Math.abs(dy) : 100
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
      addObject(object)
      setTool('select')
    })
  }

  // Sync every model change into Fabric. Own commits are not exempt: adding
  // or removing objects is not yet reflected in the scene, and rebuilding
  // from the model keeps one source of truth for geometry and selection.
  const propsJson = JSON.stringify(props)
  useEffect(() => {
    if (!ready) return
    if (propsJson === rebuiltJsonRef.current) return
    rebuiltJsonRef.current = propsJson
    void rebuild()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [propsJson, ready])
  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas || !ready) return
    canvas.isDrawingMode = tool === 'freehand'
    canvas.selection = tool === 'select'
    if (tool === 'freehand') {
      const fabric = fabricRef.current!
      const brush = new fabric.PencilBrush(canvas)
      brush.color = strokeColor
      brush.width = strokeWidth
      canvas.freeDrawingBrush = brush
    }
    canvas.requestRenderAll()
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
    if (canvas && fabric && ready && selectedIds.join(',') !== reportedSelectionRef.current)
      applySelection(canvas, fabric, selectedIds)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedIds.join(','), ready, entered])

  useEffect(() => {
    if (entered && !findGraphic(props, entered)) setEntered('')
  }, [entered, props])
  const entries = graphicEntries(props.objects)
  const selectedEntries = selectedIds
    .map((id) => findGraphic(props, id))
    .filter((e): e is NonNullable<typeof e> => !!e)
  const canGroup = selectedEntries.length >= 2 && selectedEntries.every((e) => !e.parent)
  const canUngroup = selectedEntries.length === 1 && selectedEntries[0].object.shape.type === 'group'

  function duplicateSelected() {
    if (!selectedEntries.length) return
    const copies = selectedEntries.map((entry) => ({ after: entry.object.id, copy: duplicateGraphic(entry.object) }))
    commit((canvasProps) => {
      for (const { after, copy } of copies) {
        const found = findGraphic(canvasProps, after)
        if (!found) continue
        const list = found.parent?.shape.type === 'group' ? found.parent.shape.props.children : canvasProps.objects
        list.splice(list.findIndex((o) => o.id === after) + 1, 0, structuredClone(copy))
      }
    })
    onSelect(copies.map(({ copy }) => copy.id))
  }
  function deleteSelected() {
    if (!selectedIds.length) return
    commit((canvasProps) => removeGraphics(canvasProps, selectedIds))
    onSelect([])
  }
  function copySelected() {
    clipboardRef.current = selectedEntries.map((e) => structuredClone(e.object))
  }
  function pasteObjects() {
    if (!clipboardRef.current.length) return
    const pasted = clipboardRef.current.map((object) => {
      const copy = structuredClone(object)
      reidentifyGraphics([copy])
      copy.transform = multiplyMatrix(translateMatrix(16, 16), copy.transform)
      return copy
    })
    commit((canvasProps) => {
      const enteredEntry = entered ? findGraphic(canvasProps, entered) : undefined
      const list =
        enteredEntry && enteredEntry.object.shape.type === 'group'
          ? enteredEntry.object.shape.props.children
          : canvasProps.objects
      list.push(...pasted)
    })
    onSelect(pasted.map((o) => o.id))
  }
  async function addExistingImage(key: string) {
    if (!key) return
    try {
      const image = await loadImage(key)
      const scale = Math.min(1, 320 / image.naturalWidth, 320 / image.naturalHeight)
      addObject(
        makeGraphicObject(
          {
            type: 'image',
            props: { asset: key, width: image.naturalWidth * scale, height: image.naturalHeight * scale },
          },
          translateMatrix(24, 24),
        ),
      )
    } catch (e) {
      setError(String(e))
    }
  }

  const layerRows = [...entries].reverse()
  return (
    <div
      className="ex-graphic-editor"
      data-graphic-editor={blockId}
      onClick={(e) => e.stopPropagation()}
      onContextMenu={(e) => e.stopPropagation()}
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.preventDefault()
        e.stopPropagation()
        const file = e.dataTransfer.files[0]
        if (file) onImportFile(file)
      }}
      onKeyDown={(e) => {
        const target = e.target as Element
        if (target.closest('input,textarea,select,[contenteditable=true]')) return
        const mod = e.ctrlKey || e.metaKey
        const key = e.key.toLowerCase()
        if ((e.key === 'Delete' || e.key === 'Backspace') && selectedIds.length) {
          e.preventDefault()
          e.stopPropagation()
          deleteSelected()
        } else if (mod && key === 'd' && selectedIds.length) {
          e.preventDefault()
          e.stopPropagation()
          duplicateSelected()
        } else if (mod && key === 'c' && selectedIds.length) {
          e.preventDefault()
          e.stopPropagation()
          copySelected()
        } else if (mod && key === 'v' && clipboardRef.current.length) {
          e.preventDefault()
          e.stopPropagation()
          pasteObjects()
        } else if (e.key === 'Escape') {
          e.stopPropagation()
          if (entered) setEntered('')
          else setTool('select')
        } else if (e.key.startsWith('Arrow') && selectedIds.length) {
          e.preventDefault()
          e.stopPropagation()
          const step = e.shiftKey ? 10 : 1
          const dx = e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0
          const dy = e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0
          commit((canvasProps) => {
            for (const id of selectedIds) {
              const entry = findGraphic(canvasProps, id)
              if (entry && !entry.object.locked)
                entry.object.transform = multiplyMatrix(translateMatrix(dx, dy), entry.object.transform)
            }
          }, 'graphic-nudge-' + selectedIds.join(','))
        }
      }}
    >
      <div className="ex-bar ex-graphic-tools" data-example-search-exclude>
        {tools.map((name) => (
          <button
            key={name}
            aria-pressed={tool === name}
            className={tool === name ? 'ex-primary' : undefined}
            onClick={() => {
              if (name === 'image') onPickImage()
              else setTool(name)
            }}
          >
            {t('graphicTool-' + name)}
          </button>
        ))}
        <label>
          {t('graphicFill')}
          <input type="color" value={fillColor} onChange={(e) => setFillColor(e.target.value)} />
        </label>
        <label>
          {t('graphicStroke')}
          <input type="color" value={strokeColor} onChange={(e) => setStrokeColor(e.target.value)} />
        </label>
        <label>
          {t('thickness')}
          <input
            type="number"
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
        <button onClick={onPickBackground}>{t('graphicSetBackground')}</button>
        <select
          aria-label={t('graphicExistingImage')}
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
      <div className="ex-bar ex-graphic-tools" data-example-search-exclude>
        <button disabled={!canGroup} onClick={() => {
          const groupId = 'g-' + crypto.randomUUID()
          commit((canvasProps) => { groupGraphics(canvasProps, selectedIds, groupId) })
          onSelect([groupId])
        }}>
          {t('graphicGroup')}
        </button>
        <button disabled={!canUngroup} onClick={() => {
          let childIds: string[] = []
          commit((canvasProps) => { childIds = ungroupGraphic(canvasProps, selectedIds[0]) })
          onSelect(childIds)
        }}>
          {t('graphicUngroup')}
        </button>
        {(['left', 'center', 'right', 'top', 'middle', 'bottom'] as AlignMode[]).map((mode) => (
          <button
            key={mode}
            disabled={selectedEntries.filter((e) => !e.parent).length < 2}
            onClick={() => commit((canvasProps) => alignGraphics(canvasProps, selectedIds, mode))}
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
        {entered && <button onClick={() => setEntered('')}>{t('graphicExitGroup')}</button>}
      </div>
      {error && <div role="alert">{error}</div>}
      <div className="ex-graphic-stage" ref={wrapRef}>
        <canvas ref={canvasElRef} />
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
                const entry = findGraphic(props, object.id)
                if (entry?.parent && entered !== entry.parent.id) setEntered(entry.parent.id)
                onSelect([object.id])
              }}
              onDoubleClick={() => {
                if (object.shape.type === 'group') setEntered(object.id)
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
