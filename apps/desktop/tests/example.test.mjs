import test from 'node:test'
import assert from 'node:assert/strict'
import {
  make,
  place,
  duplicate,
  flatten,
  children,
  headings,
  renameAsset,
  references,
  edit,
  start,
  travel,
} from '../src/example/model.ts'

const empty = () => ({ document: { components: [] }, manifest: {}, files: {} })
test('moving preserves row ratios and IDs, copying a subtree allocates new IDs and cycles are rejected', () => {
  const d = empty(),
    row = make('row'),
    panel = make('panel'),
    heading = make('heading')
  d.document.components.push(row, panel)
  place(d, heading, { parent: row.id, index: 0 })
  place(d, make('spacer'), { parent: row.id, index: 1 })
  row.content.props.widths = [2, 3]
  place(d, heading.id, { parent: row.id, index: 2 })
  assert.deepEqual(row.content.props.widths, [3, 2])
  place(d, row.id, { parent: panel.id, index: 0 })
  assert.throws(() => place(d, panel.id, { parent: row.id, index: 0 }))
  assert.equal(children(row)[1].id, heading.id)
  const ids = flatten([panel, duplicate(panel)]).map((n) => n.block.id)
  assert.equal(new Set(ids).size, 8)
  place(d, heading.id, { parent: '', index: 0 })
  assert.deepEqual(row.content.props.widths, [3])
  let parent = panel
  for (let depth = 2; depth <= 20; depth++) {
    const col = make('column')
    place(d, col, { parent: parent.id, index: 0 })
    parent = col
  }
  assert.throws(() => place(d, make('divider'), { parent: parent.id, index: 0 }))
})
test('contents follows visible headings and maintains hierarchy through nested layout edits', () => {
  const top = make('heading'),
    nested = make('heading'),
    group = make('grid')
  nested.content.props.level = 3
  children(group).push(nested)
  assert.deepEqual(
    headings([top, group]).map((h) => [h.id, h.number, h.parents]),
    [
      [top.id, '1', []],
      [nested.id, '1.1', [top.id]],
    ],
  )
  group.common = { visible: false }
  assert.deepEqual(
    headings([top, group]).map((h) => h.id),
    [top.id],
  )
})
test('undo and redo keep the correct file across grouped text edits, renaming and graphic references', () => {
  const d = empty(),
    key = 'assets/a.png',
    name = 'assets/b.png'
  d.files[key] = { token: 15, size: 100, binding: null }
  d.manifest.cover = key
  d.document.components = [
    { id: 'chart', content: { type: 'chart-reference', props: { expected_image: key } } },
    {
      id: 'graphic',
      content: {
        type: 'graphic-canvas',
        props: {
          background: { asset: key },
          objects: [
            { shape: { type: 'group', props: { children: [{ shape: { type: 'image', props: { asset: key } } }] } } },
          ],
        },
      },
    },
  ]
  let h = edit(start(d), (d) => (d.manifest.title = '甲'), 'title')
  h = edit(h, (d) => (d.manifest.title = '甲乙'), 'title')
  h = edit(h, (d) => renameAsset(d, key, name))
  assert.deepEqual(references(h.current, name), ['cover', 'chart', 'graphic', 'graphic'])
  const previous = travel(h, false)
  assert.equal(previous.current.files[key].token, 15)
  assert.equal(travel(previous, true).current.files[name].token, 15)
  assert.deepEqual(travel(previous, false).current, d)
  assert.throws(() => renameAsset(h.current, name, 'assets/../outside.png'))
})
