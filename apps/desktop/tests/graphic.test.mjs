import test from 'node:test'
import assert from 'node:assert/strict'
import {
  alignGraphics,
  applyMatrix,
  backgroundRect,
  canAddGraphicObjects,
  clampGraphicRadius,
  duplicateGraphic,
  graphicAssets,
  graphicEntries,
  graphicGroupDepth,
  graphicImageInitialSize,
  graphicViewport,
  graphicScopeTransform,
  sampleFreehand,
  groupGraphics,
  invertMatrix,
  isValidGraphicMatrix,
  isValidNewGraphicGeometry,
  localBounds,
  makeGraphicObject,
  multiplyMatrix,
  remapGraphicAssets,
  removeGraphics,
  reorderGraphic,
  translateMatrix,
  ungroupGraphic,
  wrapGraphicText,
  worldBounds,
} from '../src/example/graphic.ts'
import { duplicate, make, references, renameAsset } from '../src/example/model.ts'

const rect = (x, y, w = 100, h = 50) =>
  makeGraphicObject(
    { type: 'rectangle', props: { width: w, height: h, radius: 0, paint: { fill: '#93c5fd' } } },
    translateMatrix(x, y),
  )
const canvas = (objects) => ({ mode: 'diagram', width: 800, height: 600, objects })
const near = (a, b) => Math.abs(a - b) < 1e-9

test('affine matrices compose, invert and preserve skew geometry', () => {
  const skew = [2, 0.5, -0.75, 1.25, 30, -12]
  const point = { x: 40, y: 20 }
  const roundTrip = applyMatrix(invertMatrix(skew), applyMatrix(skew, point))
  assert.ok(near(roundTrip.x, point.x) && near(roundTrip.y, point.y))
  const composed = multiplyMatrix(translateMatrix(10, 5), skew)
  const direct = applyMatrix(composed, point)
  const staged = applyMatrix(translateMatrix(10, 5), applyMatrix(skew, point))
  assert.ok(near(direct.x, staged.x) && near(direct.y, staged.y))
  assert.throws(() => invertMatrix([1, 2, 2, 4, 0, 0]))
})

test('group and ungroup preserve world geometry, opacity and visibility', () => {
  const a = rect(10, 20)
  const b = rect(200, 40)
  b.opacity = 0.5
  const props = canvas([a, b])
  const groupId = groupGraphics(props, [a.id, b.id])
  assert.ok(groupId)
  assert.equal(props.objects.length, 1)
  let entries = graphicEntries(props.objects)
  assert.deepEqual(entries.find((e) => e.object.id === a.id).world, translateMatrix(10, 20))
  const group = props.objects[0]
  group.transform = [0, 1, -1, 0, 500, 0] // rotate 90 degrees about the origin
  group.opacity = 0.8
  group.visible = false
  const childIds = ungroupGraphic(props, groupId)
  assert.deepEqual(childIds, [a.id, b.id])
  entries = graphicEntries(props.objects)
  const worldA = entries.find((e) => e.object.id === a.id)
  // Local (0,0) of a was at (10,20); the group rotation maps it to (480,10).
  const origin = applyMatrix(worldA.world, { x: 0, y: 0 })
  assert.ok(near(origin.x, 480) && near(origin.y, 10))
  assert.equal(worldA.object.visible, false)
  assert.ok(near(entries.find((e) => e.object.id === b.id).object.opacity, 0.4))
})

test('align, reorder and removal keep layer order and drop empty groups', () => {
  const a = rect(50, 10)
  const b = rect(200, 90)
  const props = canvas([a, b])
  alignGraphics(props, [a.id, b.id], 'left')
  assert.equal(a.transform[4], 50)
  assert.equal(b.transform[4], 50)
  alignGraphics(props, [a.id, b.id], 'bottom')
  assert.equal(a.transform[5], b.transform[5])
  reorderGraphic(props, a.id, 1)
  assert.deepEqual(props.objects.map((o) => o.id), [b.id, a.id])
  const groupId = groupGraphics(props, [a.id, b.id])
  removeGraphics(props, [a.id, b.id])
  assert.equal(props.objects.length, 0)
  assert.ok(groupId)
})

test('graphic assets are collected recursively, remapped and renamed with references', () => {
  const image = makeGraphicObject({
    type: 'image',
    props: { asset: 'assets/1-photo.png', width: 100, height: 80 },
  })
  const group = makeGraphicObject({ type: 'group', props: { children: [image] } })
  const props = {
    mode: 'annotation',
    width: 800,
    height: 600,
    background: { asset: 'assets/2-bg.png', fit: 'contain', locked: true },
    objects: [group],
  }
  assert.deepEqual(graphicAssets(props), ['assets/2-bg.png', 'assets/1-photo.png'])
  remapGraphicAssets(props, new Map([['assets/1-photo.png', 'assets/9-copy.png']]))
  assert.equal(image.shape.props.asset, 'assets/9-copy.png')

  const block = make('graphic-canvas')
  block.content.props = props
  const draft = {
    manifest: {},
    document: { components: [block] },
    files: {
      'assets/2-bg.png': { token: 1, size: 1, binding: null },
      'assets/9-copy.png': { token: 2, size: 1, binding: null },
    },
  }
  assert.deepEqual(references(draft, 'assets/2-bg.png'), [block.id])
  renameAsset(draft, 'assets/9-copy.png', 'assets/renamed.png')
  assert.equal(image.shape.props.asset, 'assets/renamed.png')
})

test('duplicating a canvas or object allocates fresh graphic IDs', () => {
  const block = make('graphic-canvas')
  block.content.props.objects.push(rect(0, 0))
  const copy = duplicate(block)
  assert.notEqual(copy.id, block.id)
  assert.notEqual(copy.content.props.objects[0].id, block.content.props.objects[0].id)
  const objectCopy = duplicateGraphic(block.content.props.objects[0])
  assert.notEqual(objectCopy.id, block.content.props.objects[0].id)
  assert.equal(objectCopy.transform[4], 16)
})

test('background fit centers contain and cover, stretch fills the viewBox', () => {
  assert.deepEqual(backgroundRect(800, 600, 400, 400, 'contain'), { x: 100, y: 0, width: 600, height: 600 })
  assert.deepEqual(backgroundRect(800, 600, 400, 400, 'cover'), { x: 0, y: -100, width: 800, height: 800 })
  assert.deepEqual(backgroundRect(800, 600, 400, 400, 'stretch'), { x: 0, y: 0, width: 800, height: 600 })
})

test('a new graphic canvas is an empty diagram with a fixed logical size', () => {
  const block = make('graphic-canvas')
  assert.deepEqual(block.content.props, { mode: 'diagram', width: 800, height: 600, objects: [] })
})

test('graphic matrix validity enforces finiteness, range and determinant', () => {
  assert.equal(isValidGraphicMatrix([1, 0, 0, 1, 0, 0]), true)
  assert.equal(isValidGraphicMatrix([1_000_000, 0, 0, 1, -1_000_000, 1_000_000]), true)
  assert.equal(isValidGraphicMatrix([1_000_001, 0, 0, 1, 0, 0]), false)
  assert.equal(isValidGraphicMatrix([1, 0, 0, 1, 0, -1_000_001]), false)
  assert.equal(isValidGraphicMatrix([Number.NaN, 0, 0, 1, 0, 0]), false)
  assert.equal(isValidGraphicMatrix([1, 0, 0, 1, Number.POSITIVE_INFINITY, 0]), false)
  assert.equal(isValidGraphicMatrix([1, 2, 2, 4, 0, 0]), false)
  assert.equal(isValidGraphicMatrix([1e-12, 0, 0, 1, 0, 0]), false)
  assert.equal(isValidGraphicMatrix([1.1e-12, 0, 0, 1, 0, 0]), true)
  assert.equal(isValidGraphicMatrix([-2, 0, 0, 3, 0, 0]), true)
})

test('new graphic geometry accepts the Core coordinate boundary and rejects invalid coordinates', () => {
  const stroke = { color: '#123456', width: 2 }
  for (const type of ['line', 'arrow']) {
    const shape = { type, props: { start: { x: -1_000_000, y: 0 }, end: { x: 1_000_000, y: 0 }, stroke, head_size: 16 } }
    assert.equal(isValidNewGraphicGeometry(shape), true)
    shape.props.end.x = 1_000_001
    assert.equal(isValidNewGraphicGeometry(shape), false)
    shape.props.end.x = NaN
    assert.equal(isValidNewGraphicGeometry(shape), false)
  }
  const freehand = { type: 'freehand', props: { points: [{ x: 0, y: 0 }, { x: 0, y: -1_000_000 }], stroke } }
  assert.equal(isValidNewGraphicGeometry(freehand), true)
  freehand.props.points[1].y = -1_000_001
  assert.equal(isValidNewGraphicGeometry(freehand), false)
  freehand.props.points[1].y = Infinity
  assert.equal(isValidNewGraphicGeometry(freehand), false)
})

test('text wrapping breaks English at spaces, CJK per character and long words by force', () => {
  // At font size 10 an ASCII character is about 5.5 wide and a space 3.
  assert.deepEqual(wrapGraphicText('hello world hello', 60, 10), ['hello world', 'hello'])
  assert.deepEqual(wrapGraphicText('hello world', 200, 10), ['hello world'])
  // At font size 16 each Traditional Chinese character is 16 wide.
  assert.deepEqual(wrapGraphicText('繁體中文測試換行', 64, 16), ['繁體中文', '測試換行'])
  assert.deepEqual(wrapGraphicText('中文 hello 中文', 64, 16), ['中文', 'hello', '中文'])
  // Manual newlines and empty lines are preserved.
  assert.deepEqual(wrapGraphicText('第一行\n\n第三行', 200, 16), ['第一行', '', '第三行'])
  assert.deepEqual(wrapGraphicText('', 200, 16), [''])
  assert.deepEqual(wrapGraphicText('one\ntwo three four', 60, 10), ['one', 'two three', 'four'])
  // A single word wider than the box is broken character by character.
  assert.deepEqual(wrapGraphicText('abcdefghij', 33, 10), ['abcdef', 'ghij'])
  assert.deepEqual(wrapGraphicText('hi abcdefghij', 33, 10), ['hi', 'abcdef', 'ghij'])
})

test('text local bounds height follows the wrapped line count', () => {
  const text = makeGraphicObject({
    type: 'text',
    props: { text: '繁體中文測試換行', width: 64, font_size: 16, color: '#000000', alignment: 'start', bold: false, italic: false },
  })
  assert.deepEqual(localBounds(text), { x: 0, y: 0, width: 64, height: 16 * 1.2 * 2 })
})

const nestedGroup = (depth) => {
  let object = rect(0, 0)
  for (let i = 0; i < depth; i++) object = makeGraphicObject({ type: 'group', props: { children: [object] } })
  return object
}

test('group depth is measured and grouping beyond 20 levels is refused', () => {
  assert.equal(graphicGroupDepth([]), 0)
  assert.equal(graphicGroupDepth([rect(0, 0)]), 0)
  assert.equal(graphicGroupDepth([nestedGroup(1)]), 1)
  assert.equal(graphicGroupDepth([nestedGroup(3), rect(0, 0)]), 3)

  const deep19 = nestedGroup(19)
  const partner = rect(200, 0)
  const allowed = canvas([deep19, partner])
  assert.ok(groupGraphics(allowed, [deep19.id, partner.id]))
  assert.equal(graphicGroupDepth(allowed.objects), 20)

  const deep20 = nestedGroup(20)
  const other = rect(200, 0)
  const refused = canvas([deep20, other])
  const before = JSON.stringify(refused)
  assert.equal(groupGraphics(refused, [deep20.id, other.id]), undefined)
  assert.equal(JSON.stringify(refused), before)
})

test('ungroup is refused without changes when a folded transform leaves the contract range', () => {
  const child = rect(0, 0)
  child.transform = [10_000, 0, 0, 10_000, 0, 0]
  const group = makeGraphicObject({ type: 'group', props: { children: [child] } }, [10_000, 0, 0, 10_000, 0, 0])
  const props = canvas([group])
  const before = JSON.stringify(props)
  assert.deepEqual(ungroupGraphic(props, group.id), [])
  assert.equal(JSON.stringify(props), before)

  const tiny = rect(0, 0)
  const flat = makeGraphicObject({ type: 'group', props: { children: [tiny] } }, [1e-7, 0, 0, 1e-7, 0, 0])
  const flatProps = canvas([flat])
  assert.deepEqual(ungroupGraphic(flatProps, flat.id), [])
  assert.equal(flatProps.objects[0], flat)
})

test('align moves only unlocked objects toward a target from all selected', () => {
  const locked = rect(10, 0)
  locked.locked = true
  const a = rect(200, 0)
  const b = rect(300, 0)
  const props = canvas([locked, a, b])
  alignGraphics(props, [locked.id, a.id, b.id], 'left')
  assert.equal(locked.transform[4], 10)
  assert.equal(a.transform[4], 10)
  assert.equal(b.transform[4], 10)

  const only = rect(200, 0)
  const pair = canvas([locked, only])
  assert.equal(alignGraphics(pair, [locked.id, only.id], 'left'), 'rejected')
  assert.equal(only.transform[4], 200)

  const child = rect(0, 0)
  child.locked = true
  const group = makeGraphicObject({ type: 'group', props: { children: [child] } }, translateMatrix(10, 0))
  const x = rect(200, 0), y = rect(300, 0)
  const nested = canvas([group, x, y])
  assert.equal(alignGraphics(nested, [group.id, x.id, y.id], 'right'), 'changed')
  assert.equal(group.transform[4], 10)
  assert.equal(x.transform[4], 300)

  const left = rect(-1_000_000, 0), right = rect(1_000_000, 0, 200)
  const edge = canvas([left, right])
  const before = JSON.stringify(edge)
  assert.equal(alignGraphics(edge, [left.id, right.id], 'right'), 'rejected')
  assert.equal(JSON.stringify(edge), before)
})

test('align uses transformed shape geometry, including nested groups', () => {
  const c = Math.SQRT1_2
  const matrix = [c, -c, c, c, 100, 100]
  const start = { x: 0, y: 0 }, end = { x: 100, y: 100 }
  const stroke = { color: '#111827', width: 2 }
  const line = makeGraphicObject({ type: 'line', props: { start, end, stroke } }, matrix)
  const box = rect(0, 50)
  const props = canvas([line, box])
  assert.ok(near(worldBounds(line, matrix).height, 0))
  assert.equal(alignGraphics(props, [line.id, box.id], 'top'), 'changed')
  assert.ok(near(applyMatrix(line.transform, start).y, 50))
  assert.ok(near(applyMatrix(line.transform, end).y, 50))
  assert.equal(box.transform[5], 50)

  const free = makeGraphicObject({ type: 'freehand', props: { points: [start, { x: 50, y: 50 }, end], stroke } })
  const group = makeGraphicObject({ type: 'group', props: { children: [free] } }, matrix)
  const bounds = worldBounds(group, matrix)
  assert.ok(near(bounds.y, 100) && near(bounds.height, 0))

  const ellipse = makeGraphicObject({ type: 'ellipse', props: { width: 100, height: 40, paint: {} } }, matrix)
  const ellipseBounds = worldBounds(ellipse, matrix)
  assert.ok(near(ellipseBounds.height, 2 * Math.hypot(c * 50, c * 20)))
  const arrow = makeGraphicObject({ type: 'arrow', props: { start, end, stroke, head_size: 10 } }, matrix)
  const arrowBounds = worldBounds(arrow, matrix)
  assert.ok(arrowBounds.height > 0 && arrowBounds.height < 20)
  assert.ok(near(arrowBounds.y + arrowBounds.height / 2, 100))
})

test('scope conversion rejects missing groups and out-of-range local transforms', () => {
  const group = makeGraphicObject({ type: 'group', props: { children: [rect(0, 0)] } }, [0, 2, -1, 0, 200, 100])
  const props = canvas([group])
  const world = translateMatrix(24, 24)
  const local = graphicScopeTransform(props, group.id, world)
  assert.ok(local)
  assert.deepEqual(multiplyMatrix(group.transform, local), world)
  assert.equal(graphicScopeTransform(props, 'missing', world), null)
  group.transform = [0.00001, 0, 0, 1, 0, 0]
  assert.equal(graphicScopeTransform(props, group.id, world), null)

  // World products are not persisted local transforms. Both a large
  // product and a small determinant can still have a valid local result.
  for (const scales of [[1000, 1000, 10], [0.01, 0.01, 0.001]]) {
    let child = rect(0, 0)
    let enteredId
    for (const scale of [...scales].reverse()) {
      child = makeGraphicObject({ type: 'group', props: { children: [child] } }, [scale, 0, 0, scale, 0, 0])
      enteredId ??= child.id
      assert.ok(isValidGraphicMatrix(child.transform))
    }
    const nested = canvas([child])
    const entered = graphicEntries(nested.objects).find((entry) => entry.object.id === enteredId)
    assert.ok(!isValidGraphicMatrix(entered.world))
    const local = graphicScopeTransform(nested, enteredId, entered.world)
    assert.ok(local && local.every((v, i) => near(v, [1, 0, 0, 1, 0, 0][i])))
  }
  assert.throws(() => invertMatrix([Infinity, 0, 0, 1, 0, 0]))
})

test('freehand sampling preserves both endpoints without exceeding the contract', () => {
  assert.deepEqual(sampleFreehand([['M', 0, 0], ['L', 0.1, 0]]), [{ x: 0, y: 0 }, { x: 0.1, y: 0 }])
  const curved = sampleFreehand([['M', 0, 0], ['Q', 5, 3, 10, 0], ['C', 11, 1, 12, 1, 13, 0], ['L', 13.1, 0]])
  assert.deepEqual(curved.at(-1), { x: 13.1, y: 0 })
  assert.ok(curved.some((point) => point.y > 0))
  for (const length of [2, 10_000, 10_001, 20_000]) {
    const commands = Array.from({ length }, (_, i) => [i ? 'L' : 'M', i, 0])
    const points = sampleFreehand(commands)
    assert.equal(points.length, Math.min(length, 10_000))
    assert.deepEqual(points[0], { x: 0, y: 0 })
    assert.deepEqual(points.at(-1), { x: length - 1, y: 0 })
    const withShortEnd = sampleFreehand([...commands, ['L', length - 0.9, 0]])
    assert.equal(withShortEnd.length, Math.min(length + 1, 10_000))
    assert.deepEqual(withShortEnd[0], { x: 0, y: 0 })
    assert.deepEqual(withShortEnd.at(-1), { x: length - 0.9, y: 0 })
  }
})

test('adding objects respects the recursive 1000 object cap', () => {
  const almostFull = canvas(Array.from({ length: 998 }, () => rect(0, 0)))
  assert.equal(canAddGraphicObjects(almostFull, [rect(0, 0), rect(0, 0)]), true)
  assert.equal(canAddGraphicObjects(almostFull, [rect(0, 0), rect(0, 0), rect(0, 0)]), false)
  const groupOfTwo = makeGraphicObject({ type: 'group', props: { children: [rect(0, 0)] } })
  assert.equal(canAddGraphicObjects(almostFull, [groupOfTwo]), true)
  assert.equal(canAddGraphicObjects(almostFull, [groupOfTwo, rect(0, 0)]), false)
  assert.equal(canAddGraphicObjects(canvas([]), []), true)
})

test('rectangle radius is clamped to half the smaller side', () => {
  assert.equal(clampGraphicRadius(100, 50, 80), 25)
  assert.equal(clampGraphicRadius(20, 100, 50), 10)
  assert.equal(clampGraphicRadius(100, 50, 12), 12)
  assert.equal(clampGraphicRadius(100, 50, -5), 0)
  assert.equal(clampGraphicRadius(0, 50, 10), 0)
})

test('duplicating near the transform limit keeps the original transform', () => {
  const edge = rect(0, 0)
  edge.transform = [1, 0, 0, 1, 999_999, 0]
  const copy = duplicateGraphic(edge)
  assert.notEqual(copy.id, edge.id)
  assert.deepEqual(copy.transform, edge.transform)
  const shifted = duplicateGraphic(rect(0, 0))
  assert.deepEqual([shifted.transform[4], shifted.transform[5]], [16, 16])
})

test('viewport caps physical drawing dimensions without changing logical geometry', () => {
  assert.deepEqual(graphicViewport(800, 600, 600, 1, 1),
    { width: 600, height: 450, scale: 0.75, limited: false })
  for (const [width, height] of [[10, 100000], [100000, 10], [0.01, 100000], [800, 600]]) {
    for (const dpr of [1, 1.25, 1.5, 2]) {
      const view = graphicViewport(width, height, 1200, 4, dpr)
      assert.ok(view)
      assert.ok(view.width > 0 && view.height > 0 && view.scale > 0)
      assert.ok(Math.ceil(view.width * dpr) <= 4096 && Math.ceil(view.height * dpr) <= 4096)
      assert.ok(view.width + 1e-9 >= width * view.scale && view.height + 1e-9 >= height * view.scale)
    }
  }
  assert.equal(graphicViewport(800, 600, 0, 1, 1), null)
  assert.deepEqual(graphicImageInitialSize(100, 80), { width: 100, height: 80 })
  assert.deepEqual(graphicImageInitialSize(100000, 1), { width: 320, height: 0.01 })
  assert.deepEqual(graphicImageInitialSize(1, 100000), { width: 0.01, height: 320 })
})

test('group and align same-parent children in world coordinates without crossing scope', () => {
  const a = rect(10, 20), b = rect(200, 100)
  const parent = makeGraphicObject({ type: 'group', props: { children: [a, b] } }, [0, 2, -3, 0, 500, 20])
  const outside = rect(700, 50)
  const props = canvas([parent, outside])
  const world = (id) => graphicEntries(props.objects).find((entry) => entry.object.id === id).world
  const before = [world(a.id), world(b.id)]
  const id = groupGraphics(props, [a.id, b.id])
  assert.ok(id)
  assert.deepEqual([world(a.id), world(b.id)], before)
  assert.deepEqual(ungroupGraphic(props, id), [a.id, b.id])
  assert.deepEqual([world(a.id), world(b.id)], before)
  for (const mode of ['left', 'center', 'right', 'top', 'middle', 'bottom']) {
    const first = graphicEntries(props.objects).find((entry) => entry.object.id === a.id).object
    const second = graphicEntries(props.objects).find((entry) => entry.object.id === b.id).object
    first.transform = translateMatrix(10, 20)
    second.transform = translateMatrix(200, 100)
    assert.equal(alignGraphics(props, [first.id, second.id], mode), 'changed')
    const aa = worldBounds(first, world(first.id)), bb = worldBounds(second, world(second.id))
    const edge = (box) => mode === 'left' ? box.x : mode === 'right' ? box.x + box.width
      : mode === 'center' ? box.x + box.width / 2 : mode === 'top' ? box.y
      : mode === 'bottom' ? box.y + box.height : box.y + box.height / 2
    assert.ok(near(edge(aa), edge(bb)))
  }
  const unchanged = JSON.stringify(props)
  assert.equal(groupGraphics(props, [a.id, outside.id]), undefined)
  assert.equal(alignGraphics(props, [a.id, outside.id], 'left'), 'rejected')
  assert.equal(JSON.stringify(props), unchanged)
  parent.locked = true
  assert.equal(alignGraphics(props, [a.id, b.id], 'left'), 'rejected')
  parent.locked = false
  let nested = parent
  for (let i = 1; i < 20; i++) nested = makeGraphicObject({ type: 'group', props: { children: [nested] } })
  const deep = canvas([nested])
  assert.equal(groupGraphics(deep, [a.id, b.id]), undefined)
  assert.equal(graphicGroupDepth(deep.objects), 20)
})
