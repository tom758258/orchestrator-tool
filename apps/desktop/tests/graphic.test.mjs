import test from 'node:test'
import assert from 'node:assert/strict'
import {
  alignGraphics,
  applyMatrix,
  backgroundRect,
  duplicateGraphic,
  graphicAssets,
  graphicEntries,
  groupGraphics,
  invertMatrix,
  makeGraphicObject,
  multiplyMatrix,
  remapGraphicAssets,
  removeGraphics,
  reorderGraphic,
  translateMatrix,
  ungroupGraphic,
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
