// Differential verification between the Desktop reader and the Rust
// HTML export. Both sides render the same shared fixture
// (fixtures/reference-differential.json) probe by probe and must
// produce the same canonical text per locale; the Rust twin is
// html_export_reference_differential in
// crates/orchestrator-tool-cli/tests/example.rs. A probe is
// one cell of entity x field selection x presentation, rendered in
// both languages, so the cell count is probes x 2.
//
// Canonicalization only removes presentation format that carries no
// semantics, identically on both sides: full-width punctuation,
// separator spacing, the Position field's "Step N" wrapper, and the
// overview title separator. Control characters are made visible with
// <CR>/<LF>/<TAB>/<U+XXXX> markers so author text that keeps its exact
// characters still compares byte for byte. Anything else that differs
// is a defect to fix on one side, or an entry in the fixture's
// allowedDifferences with its reason.
//
// To inspect actual output while reconciling, run with
// DIFF_DUMP=/tmp/fe.json; the Rust test accepts the same variable.
// @ts-expect-error node type definitions are not installed; vitest
// provides node:fs at runtime.
import { readFileSync, writeFileSync } from 'node:fs'
import { test, expect } from 'vitest'
import { readableReference, overviewStepText, overviewBranches, stepEntries } from '../src/example/referenceModel'
import { translate } from '../src/i18n'
import { stepLabel } from '../src/stepPresets'

type Probe = { id: string; kind: string; target: string | null; fields?: string[] }
const fixture = JSON.parse(readFileSync(
  'tests/fixtures/reference-differential.json', 'utf8'))

type Node = { text: string; children: Node[] }
// Group headers one side prints and the other flattens away; the
// children carry the semantics, so the header is format only.
const DROP_HEADERS = new Set(['Arguments', '參數', 'Range', '範圍', 'Fields', '欄位',
  'Combo', '組合圖', 'Selection', '選取範圍', 'Box & Whisker', '盒鬚圖'])
// The export repeats the interaction kind as an Operation row; the
// reader's Name/Type fields already carry it and its Arguments omit it.
const DROP_LINES = new Set(['Operation:BG Command', '操作:背景命令',
  'Operation:Get Latest', '操作:取得最新資料', 'Operation:Wait Next', '操作:等待下一筆',
  'Operation:Get Buffer Data', '操作:取得 Buffer 資料(Get Buffer Data)',
  'Operation:Get Buffer Status', '操作:取得 Buffer 狀態(Get Buffer Status)',
  'Operation:Get Command Result', '操作:取得命令結果',
  'Kind:Count', '種類:筆數'])
const RENAME: Record<string, string> = {
  'Kind:All': 'Get Mode:All', '種類:全部': '取得模式:全部',
}
function canonicalLine(raw: string): string {
  const line = raw
    .replaceAll('\r', '<CR>').replaceAll('\t', '<TAB>')
    .replace(/[\u0000-\u001f\u007f-\u009f]/g,
      ch => '<U+' + ch.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0') + '>')
    .replaceAll('：', ':').replaceAll('（', '(').replaceAll('）', ')')
    .replaceAll('、', ',').replaceAll('／', '/').replaceAll('；', ';')
    .replace(/:\s+/g, ':').replace(/,\s+/g, ',')
    .replace(/^(\s*)Step ([\d.A-Z]+)$/, '$1$2')
    .replace(/^(\s*)第 ([\d.A-Z]+) 步$/, '$1$2')
    .replace(/^(\s*)([\d.A-Z]+) · /, '$1$2. ')
    .replaceAll(' · ', ',')
    .replaceAll(' (', '(')
    .replaceAll('開啟(ON)', '開啟').replaceAll('關閉(OFF)', '關閉')
    .replace(/the value of variable "([^"]*)"/g, 'Variable $1')
    .replace(/變數「([^」]*)」的值/g, '變數 $1')
    .replace(/^(\s*)筆數:/, '$1Count(組數):')
    .replace(/:$/, '')
    .replace(/\s+$/, '')
  const indent = line.match(/^\s*/)![0]
  const body = line.slice(indent.length)
  return indent + (RENAME[body] ?? body)
}
export function canonical(text: string): string {
  return text.split('\n').map(canonicalLine)
    .filter(line => line.trim() !== '')
    // Overview summary segment order is presentation (stored order in
    // the reader, editor rank in the export); the title stays first.
    .map(line => {
      const at = line.indexOf(' — ')
      if (at < 0) return line
      return line.slice(0, at + 3) + line.slice(at + 3).split(',').sort().join(',')
    }).join('\n')
}
// Reference fields: field order is the author's selection and stays;
// within a field, parameter order is presentation (stored order in
// the reader, editor rank in the export), so sibling lines sort.
export function canonicalFields(fields: { label: string; lines: string[] }[]): string {
  const out: string[] = []
  for (const field of fields) {
    const roots: Node[] = []
    const stack: Node[] = []
    for (const raw of field.lines.join('\n').split('\n')) {
      const line = canonicalLine(raw)
      if (!line.trim()) continue
      const depth = Math.floor(line.match(/^\s*/)![0].length / 2)
      const node: Node = { text: line.trim(), children: [] }
      while (stack.length > depth) stack.pop()
      if (stack.length) stack[stack.length - 1].children.push(node)
      else roots.push(node)
      stack.push(node)
    }
    const transform = (nodes: Node[]): Node[] => nodes.flatMap(node => {
      node.children = transform(node.children)
      if (DROP_LINES.has(node.text)) return node.children
      if (DROP_HEADERS.has(node.text)) return node.children
      if (/^(Operation|操作):/.test(node.text) && node.children.length)
        return [{ text: node.text, children: [] }, ...node.children]
      return [node]
    })
    const sort = (nodes: Node[]) => {
      for (const node of nodes) sort(node.children)
      nodes.sort((a, b) => a.text < b.text ? -1 : a.text > b.text ? 1 : 0)
    }
    const content = transform(roots)
    if (!content.length) continue
    sort(content)
    out.push(canonicalLine(field.label + ':'))
    const emit = (nodes: Node[], depth: number) => {
      for (const node of nodes) {
        out.push('  '.repeat(depth) + node.text)
        emit(node.children, depth + 1)
      }
    }
    emit(content, 0)
  }
  return out.join('\n')
}

const template = fixture.template
const collect = (steps: never[]): never[] => steps.flatMap((step: never) => [step,
  ...collect((step as { steps?: never[] }).steps ?? []),
  ...collect((step as { then_steps?: never[] }).then_steps ?? []),
  ...collect((step as { else_steps?: never[] }).else_steps ?? [])])
const view = {
  template,
  identities: [
    ...collect(template.workflow.steps).map((step: never) =>
      ({ id: 'id-' + (step as { id: string }).id, kind: 'step', target: (step as { id: string }).id })),
    ...template.tool_instances.map((tool: { id: string }) =>
      ({ id: 'id-' + tool.id, kind: 'tool', target: tool.id })),
  ],
} as never
const fileSizes = Object.fromEntries(Object.entries(fixture.resources as Record<string, string>)
  .map(([path, content]) => [path, new TextEncoder().encode(content).length]))

function render(probe: Probe, locale: 'en' | 'zh-TW'): string {
  const t = (key: string, params?: Record<string, string | number>) => translate(locale, key, params)
  const ctx = {
    t, fileSizes,
    labelStep: (step: never) => stepLabel(step, template.tool_instances, t),
  } as never
  if (probe.kind === 'overview') {
    const entries = stepEntries(template.workflow.steps)
    const lines: string[] = []
    const walk = (entry: (typeof entries)[number], depth: number) => {
      lines.push('  '.repeat(depth) + overviewStepText(entry, view, ctx).text)
      for (const branch of overviewBranches(entry)) {
        if (branch.label) lines.push('  '.repeat(depth + 1) + t('example.' + branch.label))
        for (const child of branch.entries) walk(
          entries.find(item => item.step.id === child.step.id) ?? child, depth + 1)
      }
    }
    if (probe.target) {
      const entry = entries.find(item => item.step.id === probe.target)!
      lines.push(overviewStepText(entry, view, ctx).text)
    } else {
      for (const step of template.workflow.steps)
        walk(entries.find(item => item.step.id === step.id)!, 0)
    }
    return canonical(lines.join('\n'))
  }
  const content = probe.kind === 'chart'
    ? { type: 'chart-reference', props: { chart_id: probe.target, fields: probe.fields, note: '' } }
    : { type: probe.kind + '-reference',
        props: { identity: 'id-' + probe.target, fields: probe.fields, note: '' } }
  // A template saves at most 8 charts, so chart probes render in the
  // legal group of 8 that contains the chart, matching the export.
  const charts = template.output_views.charts as { id: string }[]
  const group = charts.findIndex(chart => chart.id === probe.target) >= 8
    ? charts.slice(8) : charts.slice(0, 8)
  const probeView = probe.kind === 'chart'
    ? { ...(view as object), template: { ...template, output_views: { charts: group } } } as never
    : view
  const details = readableReference(content as never, probeView, ctx)
  if ('unavailable' in details) return canonical('UNAVAILABLE:' + details.unavailable)
  return canonicalFields(details.fields.map(field => ({
    label: field.label,
    lines: field.lines.map(entry => '  '.repeat(entry.depth) + entry.text),
  })))
}

test('reader matches the shared differential fixture in both languages', () => {
  const actual: Record<string, Record<string, string>> = {}
  for (const probe of fixture.probes as Probe[]) {
    actual[probe.id] = { en: render(probe, 'en'), 'zh-TW': render(probe, 'zh-TW') }
  }
  const dump = (globalThis as { process?: { env: Record<string, string | undefined> } })
    .process?.env.DIFF_DUMP
  if (dump) writeFileSync(dump, JSON.stringify(actual, null, 1))
  const allowed = new Map((fixture.allowedDifferences as
    { probe: string; locale: string; side: string; text: string }[])
    .filter(entry => entry.side === 'frontend')
    .map(entry => [entry.probe + '|' + entry.locale, entry.text]))
  const failures: string[] = []
  for (const probe of fixture.probes as Probe[]) {
    for (const locale of ['en', 'zh-TW'] as const) {
      const expected = allowed.get(probe.id + '|' + locale) ?? fixture.expected[probe.id]?.[locale]
      if (expected === undefined) failures.push(probe.id + ' ' + locale + ': no expected text')
      else if (actual[probe.id][locale] !== expected)
        failures.push(probe.id + ' ' + locale + ':\n--- expected ---\n' + expected +
          '\n--- actual ---\n' + actual[probe.id][locale])
    }
  }
  expect(failures.join('\n\n')).toBe('')
})
