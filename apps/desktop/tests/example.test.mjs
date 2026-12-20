import test from 'node:test'
import { reconcileIdentities, stepEntries, resolveTarget, referenceTargets } from '../src/example/referenceModel.ts'
import { addChartPanel, ensureChartIds } from '../src/chartPanels.ts'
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
  acceptApplied,
  executionFingerprint,
  pasteAsset,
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
    headings([top, group]).map((h) => [h.id, h.parents]),
    [
      [top.id, []],
      [nested.id, [top.id]],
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
          mode: 'annotation',
          width: 800,
          height: 600,
          background: { asset: key, fit: 'contain', locked: true },
          objects: [
            {
              id: 'g-group',
              transform: [1, 0, 0, 1, 0, 0],
              visible: true,
              locked: false,
              opacity: 1,
              shape: {
                type: 'group',
                props: {
                  children: [
                    {
                      id: 'g-image',
                      transform: [1, 0, 0, 1, 0, 0],
                      visible: true,
                      locked: false,
                      opacity: 1,
                      shape: { type: 'image', props: { asset: key, width: 100, height: 80 } },
                    },
                  ],
                },
              },
            },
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
  const candidate = structuredClone(h.current)
  candidate.files['assets/Group/data.bin'] = { token: 16, size: 1, binding: null }
  candidate.files['assets/item'] = { token: 17, size: 1, binding: null }
  const before = structuredClone(candidate)
  for (const invalid of ['../outside.png', 'Group', 'group/new.png', 'item/pic.png', 'CON.png', 'a./pic.png', 'a.jpg']) {
    assert.throws(() => renameAsset(candidate, name, 'assets/' + invalid))
    assert.deepEqual(candidate, before)
  }
  renameAsset(candidate, name, 'assets/B.PNG')
  assert.equal(candidate.manifest.cover, 'assets/B.PNG')
  assert.equal(references(candidate, 'assets/B.PNG').length, 4)
})

test('headings use actual parents even when levels are skipped and revisited', () => {
  const blocks = [1, 3, 2, 3, 3, 1, 3, 2].map((level) => {
    const b = make('heading')
    b.content.props.level = level
    return b
  })
  assert.deepEqual(headings(blocks).map(h => h.parents), [[], [blocks[0].id], [blocks[0].id],
    [blocks[0].id, blocks[2].id], [blocks[0].id, blocks[2].id], [], [blocks[5].id], [blocks[5].id]])
  assert.deepEqual(headings(blocks).map((h) => h.parents.length), [0, 1, 1, 2, 2, 0, 1, 1])
})
test('applying newly introduced Workflow dependencies cannot restore an obsolete teaching draft', () => {
  const original = empty()
  const h = edit(start(original), (d) => d.document.components.push(make('heading')))
  const applied = structuredClone(h.current)
  applied.files['resources/send.bin'] = { token: 42, size: 3, binding: 42 }
  const safe = acceptApplied(h, applied, original)
  assert.equal(travel(safe, false).current.files['resources/send.bin'].token, 42)
  assert.equal(safe.past.length, 0)
  const teaching = edit(safe, (d) => d.document.components.push(make('spacer')))
  const next = acceptApplied(teaching, teaching.current, applied)
  assert.deepEqual(travel(next, false).current, applied)
  assert.throws(() => renameAsset(applied, 'resources/send.bin', 'assets/send.bin'))
  const renamed = structuredClone(applied)
  renameAsset(renamed, 'resources/send.bin', 'resources/new.bin')
  assert.notEqual(executionFingerprint(renamed), executionFingerprint(applied))
  assert.equal(acceptApplied(teaching, renamed, applied).past.length, teaching.past.length)
  assert.deepEqual(references(renamed, 'resources/new.bin', undefined, { 42: ['FG / send', 'BG / send2'] }), ['FG / send', 'BG / send2'])
})

test('clipboard paste reuses renamed tokens and retains replaced bytes without a second execution binding', () => {
  const d = empty()
  const original = { token: 15, size: 100, binding: 15 }
  d.files['resources/a.png'] = original
  renameAsset(d, 'resources/a.png', 'resources/b.png')
  assert.equal(pasteAsset(d, 'resources/a.png', original), 'resources/b.png')
  assert.deepEqual(Object.keys(d.files), ['resources/b.png'])
  const replaced = { token: 16, size: 120, binding: 15 }
  d.files['resources/b.png'] = replaced
  d.files['resources/A.PNG'] = { token: 17, size: 10, binding: null }
  // The first generated name also conflicts with an existing directory.
  d.files['assets/1-a.png/child.bin'] = { token: 18, size: 1, binding: null }
  const key = pasteAsset(d, 'resources/a.png', original)
  assert.equal(key, 'assets/2-a.png')
  assert.notEqual(key.toLowerCase(), 'resources/a.png')
  assert.deepEqual(d.files[key], { ...original, binding: null })
  assert.deepEqual(d.files['resources/b.png'], replaced)
  assert.equal(new Set(Object.values(d.files).map((f) => f.token)).size, Object.keys(d.files).length)
  assert.equal(pasteAsset(d, 'resources/a.png', original), key)
})

test('Example identity continuity comes from edits, not reused Template IDs', () => {
  let n = 0
  const id = () => 'identity-' + ++n
  const workflow = steps => ({ tool_instances: [{ id: 'a' }], workflow: { steps } })
  const original = workflow([{ id: 'a', type: 'wait' }, { id: 'b', type: 'wait' }])
  const first = reconcileIdentities([], original, new Map(), id)
  const step = first.find(i => i.kind === 'step' && i.target === 'a')
  const tool = first.find(i => i.kind === 'tool')
  assert.notEqual(step.id, tool.id)
  const renamed = reconcileIdentities(first, workflow([{ id: 'renamed', type: 'wait' }, { id: 'b', type: 'wait' }]), new Map([[step.id, 'renamed']]), id)
  assert.equal(resolveTarget({ identities: renamed }, 'step', step.id), 'renamed')
  const deleted = reconcileIdentities(renamed, workflow([{ id: 'b', type: 'wait' }]), new Map(), id)
  assert.equal(deleted.find(i => i.id === step.id).deleted_target, 'renamed')
  const reused = reconcileIdentities(deleted, workflow([{ id: 'renamed', type: 'wait' }, { id: 'b', type: 'wait' }]), new Map(), id)
  assert.equal(resolveTarget({ identities: reused }, 'step', step.id), null)
  assert.notEqual(reused.find(i => i.kind === 'step' && i.target === 'renamed').id, step.id)
  const cut = reconcileIdentities(reused, workflow([{ id: 'renamed', type: 'wait' }]), new Map(), id)
  const b = reused.find(i => i.kind === 'step' && i.target === 'b')
  const pasted = reconcileIdentities(cut, workflow([{ id: 'renamed', type: 'wait' }, { id: 'b-copy', type: 'wait' }]), new Map([[b.id, 'b-copy']]), id)
  assert.equal(resolveTarget({ identities: pasted }, 'step', b.id), 'b-copy')
  assert.equal(resolveTarget({ identities: pasted }, 'tool', tool.id), 'a')
  const reordered = { template: workflow([{ id: 'b-copy', type: 'wait' }, { id: 'renamed', type: 'wait' }]), identities: pasted }
  const active = pasted.find(i => i.kind === 'step' && i.target === 'renamed')
  assert.deepEqual(referenceTargets(reordered, 'step'), [{ id: b.id, label: '1 · b-copy' }, { id: active.id, label: '2 · renamed' }])
  assert.deepEqual(referenceTargets(reordered, 'tool'), [{ id: tool.id, label: 'a' }])
  assert.deepEqual(stepEntries([{ id: 'root', type: 'if', then_steps: [{ id: 'child', type: 'wait' }], else_steps: [] }]).map(e => e.position), ['1', '1.IF.1'])
})

test('Example Chart IDs survive settings changes and are distinct for duplicates', () => {
  const panels = ensureChartIds(addChartPanel([], 'Results', ['value']))
  const original = panels[0]
  const edited = { ...original, title: 'Edited' }
  const duplicate = { ...edited, id: original.id + 1, persistentId: undefined }
  const both = ensureChartIds([duplicate, edited])
  assert.ok(original.persistentId)
  assert.notEqual(both[0].persistentId, original.persistentId)
  assert.equal(both[1].persistentId, original.persistentId)
  assert.equal(ensureChartIds(both), both)
})
