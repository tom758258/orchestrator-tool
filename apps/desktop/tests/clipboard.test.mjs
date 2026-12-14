import test from 'node:test'
import assert from 'node:assert/strict'
import { clipboardMarker, isClipboardMarker, pasteIntent } from '../src/example/clipboard.ts'

test('clipboard routing keeps text, images and internal component identifiers distinct', () => {
  const marker = clipboardMarker('6fd6bdbb-43c6-4a46-a4a7-d086cd834722')
  assert.equal(isClipboardMarker(marker), true)
  assert.equal(isClipboardMarker(marker + ' suffix'), false)
  assert.equal(isClipboardMarker('external text'), false)
  for (const [scope, marker, text, image, probe, expected] of [
    ['component', true, false, false, false, 'component'],
    ['rich', true, false, false, false, 'ignore'],
    ['native', true, false, false, false, 'ignore'],
    ['rich', false, true, false, true, 'native'],
    ['rich', false, true, true, false, 'native'],
    ['rich', false, false, true, false, 'image'],
    ['component', false, true, true, false, 'image'],
    ['component', false, true, false, false, 'native'],
    ['component', false, false, false, true, 'probe'],
    ['rich', false, false, false, true, 'probe'],
    ['native', false, true, false, false, 'native'],
    ['native', false, false, false, true, 'native'],
  ]) assert.equal(pasteIntent(scope, marker, text, image, probe), expected)
})
