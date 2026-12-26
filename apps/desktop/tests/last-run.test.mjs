import assert from 'node:assert/strict'
import { test } from 'node:test'
import { translate } from '../src/i18n/index.ts'
import { failurePresentation } from '../src/failurePresentation.ts'

const invalidSettingsSummary = 'This operation was not valid or supported with the current settings.'

test('failure presentation matches real invalid and unsupported adapter errors', () => {
  for (const message of [
    'invalid Powers arguments: channel must be a positive integer',
    'invalid Meters arguments: unexpected argument field',
    'unsupported Powers action example',
    'unsupported Meters action example',
    'workflow execution failed: invalid Powers arguments: channel must be a positive integer',
  ]) {
    assert.equal(failurePresentation(message).summary, invalidSettingsSummary)
  }
  assert.equal(
    failurePresentation('instrument rejected command because device is busy').summary,
    'This operation failed while executing.',
  )
})

test('Assert failure presentation distinguishes a failed check from evaluation errors', () => {
  assert.equal(
    failurePresentation('Assertion failed.', { type: 'assert', message: '' }).summary,
    'This check did not pass.',
  )
  assert.equal(
    failurePresentation('Voltage must stay below limit.', {
      type: 'assert', message: 'Voltage must stay below limit.',
    }).summary,
    'This check did not pass.',
  )
  assert.equal(
    failurePresentation('unresolved variable foo', { type: 'assert', message: '' }).summary,
    'This check could not be evaluated.',
  )
  const longMessage = '😀'.repeat(513)
  const boundedMessage = Array.from(longMessage).slice(0, 512).join('')
  assert.equal(
    failurePresentation(boundedMessage, { type: 'assert', message: longMessage }).summary,
    'This check did not pass.',
  )
})

test('D04 Wavegen startup capability errors give settings guidance, not executable guidance', () => {
  for (const detail of ['Wavegen model only supports CH1', 'Wavegen dual-channel-status unavailable in simulate']) {
    const result = failurePresentation('fg Worker startup failed: invalid Worker v3 ready: ' + detail)
    assert.match(result.guidance, /channel/i)
    assert.doesNotMatch(result.guidance, /executable/i)
    const zh = failurePresentation('fg Worker startup failed: invalid Worker v3 ready: ' + detail, undefined, (key, params) => translate('zh-TW',key,params))
    assert.match(zh.guidance,/通道/)
    assert.doesNotMatch(zh.guidance,/執行檔/)
    assert.match(failurePresentation('fg Worker startup failed: invalid Worker v3 ready: ' + detail + '; safety cleanup failed').summary,/safety cleanup/i)
  }
})

test('D04 narrow capability classification preserves unrelated startup and tool failures', () => {
  for (const message of ['fg Worker startup failed: missing executable',
      'fg Worker startup failed: invalid Worker v3 ready: Wavegen invalid JSON',
      'fg Worker startup failed: invalid Worker v3 ready: Scopes dual-channel-status unavailable in simulate',
      'fg Worker startup failed: invalid Manifest: Wavegen model only supports CH1']) {
    assert.match(failurePresentation(message).guidance, /executable/i)
  }
})
