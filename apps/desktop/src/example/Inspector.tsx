import { useId, useState } from 'react'
import { useText, isImage } from './bridge'
import { find, make, place, referenceFieldOrder, validExampleLanguage, type Draft, type Block, type Common, type Table, type Rich, type ReferenceView } from './model'
import { formerTarget, referenceTargets, readableReference, overviewStepText, overviewBranches, overviewSections, stepSummaries, teachingTitle, type ReadableContext, type StepEntry } from './referenceModel'
import { useI18n } from '../i18n/I18nProvider'
import { stepLabel } from '../stepPresets'
import RichEditor from './RichEditor'
import { clampGraphicNumber, clampGraphicRadius, findGraphic, graphicNodeLocked, type GraphicCanvasProps } from './graphic'

export type Change = (fn: (draft: Draft) => void, group?: string) => void

function DocumentLanguage({ language, change }: { language: string; change: Change }) {
  const t = useText()
  const id = useId()
  const [editing, setEditing] = useState(false)
  const preset = language === 'en' || language === 'zh-TW'
  const custom = editing || !preset
  const invalid = custom && !validExampleLanguage(language)
  return <>
    <label>{t('language')}
      <select data-example-history value={custom ? 'custom' : language} aria-describedby={id} onChange={event => {
        const next = event.target.value
        setEditing(false)
        change(d => { d.manifest.language = next === 'custom' ? '' : next })
      }}>
        <option value="en">English</option>
        <option value="zh-TW">繁體中文</option>
        <option value="custom">{t('customLanguage')}</option>
      </select>
    </label>
    <p id={id} className="ex-field-help">{t('help.document.language')}</p>
    {custom && <>
      <label>{t('languageCode')}
        <input data-example-history aria-invalid={invalid} aria-describedby={id + '-code'} value={language}
          onFocus={() => setEditing(true)} onBlur={() => setEditing(false)}
          onChange={event => {
            const value = event.target.value
            change(d => { d.manifest.language = value }, 'metaLanguage')
          }} />
      </label>
      <p id={id + '-code'} className="ex-field-help">{t(invalid ? 'invalidLanguage' : 'help.languageCode')}</p>
    </>}
  </>
}

function TableEditor({ table, onChange }: { table: Table; onChange: (table: Table, cell?: string) => void }) {
  const t = useText()
  const cols = (table.headers ?? table.rows[0]).length
  const { headers, rows } = table
  function update(fn: (next: Table) => void, cell?: string) {
    const next = structuredClone(table)
    fn(next)
    onChange(next, cell)
  }
  const cells = (row: string[], i: number) =>
    row.map((v, j) => (
      <td key={j}>
        <input
          data-example-history
          aria-label={(i < 0 ? t('headers') : String(i + 1)) + ' / ' + (j + 1)}
          value={v}
          onChange={(e) =>
            update(
              (next) => {
                ;(i < 0 ? next.headers! : next.rows[i])[j] = e.target.value
              },
              i + '-' + j,
            )
          }
        />
      </td>
    ))
  return (
    <div className="ex-scroll">
      <div className="ex-bar">
        <label>
          <input
            data-example-history
            type="checkbox"
            checked={!!headers}
            disabled={!!headers && !rows.length}
            onChange={() =>
              update((next) => {
                next.headers = headers ? undefined : Array(cols).fill('')
              })
            }
          />
          {t('headers')}
        </label>
        <button disabled={rows.length >= 1000} onClick={() => update((next) => next.rows.push(Array(cols).fill('')))}>
          {t('addRow')}
        </button>
        <button
          disabled={cols >= 100}
          onClick={() =>
            update((next) => {
              next.headers?.push('')
              next.rows.forEach((r) => r.push(''))
            })
          }
        >
          {t('addColumn')}
        </button>
      </div>
      <p className="ex-field-help">{t('help.table')}</p>
      <table>
        <tbody>
          <tr>
            {Array.from({ length: cols }, (_, j) => (
              <td key={j}>
                <button
                  disabled={cols <= 1}
                  onClick={() =>
                    update((next) => {
                      next.headers?.splice(j, 1)
                      next.rows.forEach((r) => r.splice(j, 1))
                    })
                  }
                >
                  {t('removeColumn')} {j + 1}
                </button>
              </td>
            ))}
          </tr>
          {headers && <tr>{cells(headers, -1)}</tr>}
          {rows.map((row, i) => (
            <tr key={i}>
              {cells(row, i)}
              <td>
                <button
                  disabled={!headers && rows.length === 1}
                  onClick={() => update((next) => next.rows.splice(i, 1))}
                >
                  {t('removeRow')}
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

export function Inline({ block, change }: { block: Block; change: Change }) {
  const c = block.content
  const t = useText()
  function patch(values: object, group?: string) {
    change((d) => Object.assign(find(d, block.id).content.props, values), group && block.id + group)
  }
  switch (c.type) {
    case 'heading':
    case 'code-block':
      return <>
        <textarea
          data-example-history
          aria-label={t(c.type)}
          rows={c.type === 'heading' ? 1 : 5}
          value={c.props.text}
          onChange={(e) => patch({ text: e.target.value }, 'text')}
        />
        <p className="ex-field-help">{t(c.type === 'heading' ? 'help.headingText' : 'help.codeText')}</p>
      </>
    case 'table':
      return <TableEditor table={c.props} onChange={patch} />
    case 'rich-text':
    case 'callout':
      return (
        <RichEditor
          value={c.type === 'callout' ? c.props.text : c.props}
          onChange={(r: Rich, separate) => patch(c.type === 'callout' ? { text: r } : r, separate ? undefined : 'rich')}
        />
      )
  }
}
export function Inspector({ draft, block, change, references, graphicSelection = [] }: { draft: Draft; block?: Block; change: Change; references?: ReferenceView | null; graphicSelection?: string[] }) {
  const t = useText()
  const { t: translate } = useI18n()
  const helpId = useId()
  const help = (key: string) => <p className="ex-field-help">{t('help.' + key)}</p>
  const input = (
    name: string,
    value: string | number | undefined,
    onChange: (value: string) => void,
    options?: string[],
    type = 'text',
    disabled = false,
    hint: string | null = name,
  ) => (
    <div className="ex-field" key={name}>
      <label>
        {t(name)}
        {options ? (
          <select data-example-history aria-describedby={hint ? helpId + hint : undefined} disabled={disabled} value={value ?? ''} onChange={(e) => onChange(e.target.value)}>
            {options.map((k) => (
              <option key={k} value={k}>
                {k.includes('/') || /^\d+$/.test(k) ? k : t(k || 'auto')}
              </option>
            ))}
          </select>
        ) : (
          <input
            data-example-history
            aria-describedby={hint ? helpId + hint : undefined}
            type={type}
            disabled={disabled}
            step={type === 'number' ? 'any' : undefined}
            value={value ?? ''}
            onChange={(e) => onChange(e.target.value)}
          />
        )}
      </label>
      {hint && <p id={helpId + hint} className="ex-field-help">{t('help.' + hint)}</p>}
    </div>
  )
  const number = (name: string, value: number | undefined, fn: (v: number | undefined) => void, disabled = false, hint: string | null = name) =>
    input(name, value, (v) => fn(v === '' ? undefined : Number(v)), undefined, 'number', disabled, hint)
  const color = (name: string, value: string | undefined, fn: (v: string | undefined) => void, hint = name) => (
    <div key={name} className="ex-color">
      {input(name, value ?? '#334155', fn, undefined, 'color', false, hint)}
      <button onClick={() => fn(undefined)}>{t('reset')}</button>
    </div>
  )
  const keys = Object.keys(draft.files)
  const images = keys.filter(isImage)
  if (!block) {
    const m = draft.manifest
    return (
      <>
        {(['title', 'id', 'author', 'description', 'category', 'language', 'difficulty', 'cover'] as const).map(
          (field) => field === 'language' ? <DocumentLanguage key={field} language={m.language} change={change} /> :
            input(
              field,
              m[field],
              (v) =>
                change(
                  (d) => Object.assign(d.manifest, { [field]: field === 'cover' && !v ? undefined : v }),
                  'meta' + field,
                ),
              field === 'cover'
                ? ['', ...images]
                : field === 'difficulty'
                  ? ['beginner', 'intermediate', 'advanced']
                  : undefined,
              'text', false, 'document.' + field,
            ),
        )}
        {input('tags', m.tags.join(','), (v) =>
          change((d) => {
            d.manifest.tags = v ? v.split(',') : []
          }, 'tags'), undefined, 'text', false, 'document.tags',
        )}
      </>
    )
  }
  const c = block.content
  const p = block.common ?? {}
  const common = (field: keyof Common, v: unknown, part?: string) =>
    change(
      (d) => {
        const b = find(d, block.id)
        b.common = { ...b.common, [field]: v }
      },
      block.id + '-common-' + field + (part ? ':' + part : ''),
    )
  const prop = (field: string, v: unknown, part?: string) =>
    change((d) => Object.assign(find(d, block.id).content.props, { [field]: v }), block.id + '-' + field + (part ? ':' + part : ''))
  const border = p.border ?? { color: '#94a3b8', width: 0, radius: 0 }
  return (
    <>
      <h4>{t(c.type)}</h4>
      {input('name', p.name, (v) => common('name', v))}
      <label>
        <input data-example-history type="checkbox" checked={p.visible !== false} onChange={(e) => common('visible', e.target.checked)} />
        {t('visible')}
      </label>
      {help('visible')}
      {(c.type === 'step-reference' || c.type === 'tool-reference' || c.type === 'chart-reference' || c.type === 'workflow-overview') && (() => {
        const kind = c.type === 'tool-reference' ? 'tool' : c.type === 'chart-reference' ? 'chart' : 'step'
        const readable: ReadableContext = {
          t: translate,
          labelStep: step => stepLabel(step, references?.template.tool_instances ?? [], translate),
          fileSizes: Object.fromEntries(Object.entries(draft.files).map(([key, file]) => [key, file.size])),
        }
        const choices = referenceTargets(references, kind, readable)
        const current = c.type === 'chart-reference' ? c.props.chart_id : c.type === 'workflow-overview' ? '' : c.props.identity
        const fields = c.type === 'workflow-overview' ? [] : referenceFieldOrder[c.type]
        const convert = () => {
          const unavailable = (id: string) => t('referenceUnavailable') + ': ' + id
          const summaries = stepSummaries(draft.document.components, references)
          const overviewText = (entry: StepEntry, indent = ''): string[] => [
            indent + overviewStepText(entry, references, readable).text,
            ...(summaries.get(entry.step.id) ? [indent + '  ' + summaries.get(entry.step.id)] : []),
            ...overviewBranches(entry).flatMap(branch => [
              ...(branch.label ? [indent + '  ' + t(branch.label)] : []),
              ...branch.entries.flatMap(child => overviewText(child, indent + '  ')),
            ]),
          ]
          const configuration = c.type === 'workflow-overview'
            ? overviewSections(references, c.props.roots).flatMap(section => 'entry' in section ? overviewText(section.entry) : [unavailable(section.unavailable)])
            : (() => {
              const details = readableReference(c, references, readable)
              if ('unavailable' in details) return [unavailable(details.unavailable)]
              // The readable target title replaces the raw identifier;
              // selected fields keep their labels, order and nesting.
              return [details.title, ...details.fields.flatMap(({ label, lines }) =>
                lines.length === 1 && lines[0].depth === 0
                  ? [label + ': ' + lines[0].text]
                  : [label + ':', ...lines.map(item => '  '.repeat(item.depth + 1) + item.text)])]
            })()
          // Same teaching order as the reader: custom title, author
          // note, configuration or overview, expected result. The
          // localized component name is not author content, so only a
          // custom title is converted.
          const customTitle = teachingTitle(c.props.teaching_title, '')
          const text = [customTitle || undefined,
            c.props.note.trim() ? c.props.note : undefined,
            // The summary is author content; converting the reference
            // must not silently drop it even though the detailed
            // reader view does not repeat it.
            c.type === 'step-reference' && c.props.step_summary?.trim()
              ? c.props.step_summary.trim() : undefined,
            ...configuration,
            c.type === 'chart-reference' && c.props.expected_text?.trim() ? c.props.expected_text : undefined]
            .filter(Boolean).join('\n')
          change(d => {
            const target = find(d, block.id)
            const rich = make('rich-text')
            rich.content = { type: 'rich-text', props: { blocks: text.split('\n').map(line => ({ type: 'paragraph', props: { alignment: 'left', spans: [{ text: line }] } })) } }
            if (c.type === 'chart-reference' && c.props.expected_image) {
              const image = make('image')
              image.content = { type: 'image', props: { asset: c.props.expected_image, preserve_aspect: true, alignment: 'center', caption: t('expectedResult') } }
              target.content = { type: 'column', props: { gap: 12, children: [rich, image] } }
            } else target.content = rich.content
          })
        }
        return <>
          {input('teachingTitle', c.props.teaching_title, v => prop('teaching_title', v || undefined))}
          {c.type === 'workflow-overview' ? <fieldset><legend>{t('overviewRoots')}</legend><p>{t('overviewAll')}</p>
            {[...choices, ...c.props.roots.filter(id => !choices.some(item => item.id === id)).map(id => ({ id, label: t('referenceUnavailable') + ': ' + formerTarget(references, 'step', id) }))].map(item => <label key={item.id}><input type="checkbox" data-example-history checked={c.props.roots.includes(item.id)} onChange={e => prop('roots', e.target.checked ? [...c.props.roots, item.id] : c.props.roots.filter(id => id !== item.id))} />{item.label}</label>)}
          </fieldset> : <>
            <label>{t('relink')}<select data-example-history value={current} onChange={e => prop(c.type === 'chart-reference' ? 'chart_id' : 'identity', e.target.value)}>
              {!choices.some(item => item.id === current) && <option value={current} disabled>{t('referenceUnavailable')}: {c.type === 'chart-reference' ? current : formerTarget(references, kind === 'tool' ? 'tool' : 'step', current)}</option>}
              {choices.map(item => <option key={item.id} value={item.id}>{item.label}</option>)}
            </select></label>
            {help('relink')}
            {c.type === 'chart-reference' && choices.length === 0 && <p className="ex-field-help">{t('noChartReferenceTarget')}</p>}
            <fieldset><legend>{t('referenceFields')}</legend>{fields.map(field => <label key={field}><input data-example-history type="checkbox" checked={c.props.fields.includes(field)} onChange={e => prop('fields', fields.filter(value => value === field ? e.target.checked : c.props.fields.includes(value)))} />{t(field)}</label>)}{help('referenceFields')}</fieldset>
          </>}
          <label>{t('authorNote')}<textarea data-example-history value={c.props.note} onChange={e => prop('note', e.target.value)} /></label>
          {help('authorNote')}
          {c.type === 'step-reference' && <>
            <label>{t('stepSummary')}<textarea data-example-history value={c.props.step_summary ?? ''} onChange={e => prop('step_summary', e.target.value || undefined)} /></label>
            {help('stepSummary')}
          </>}
          {c.type === 'chart-reference' && <><label>{t('expectedResult')}<textarea data-example-history value={c.props.expected_text ?? ''} onChange={e => prop('expected_text', e.target.value)} /></label>{help('expectedResult')}{input('expectedImage', c.props.expected_image, v => prop('expected_image', v || undefined), ['', ...images])}</>}
          <button type="button" onClick={convert}>{t('convertToText')}</button>
          <button type="button" onClick={() => change(d => place(d, block.id))}>{t('removeReference')}</button>
        </>
      })()}
      {c.type === 'heading' && (
        <>
          {input('level', c.props.level, (v) => prop('level', Number(v)), ['1', '2', '3'])}
          {input('alignment', c.props.alignment, (v) => prop('alignment', v), ['left', 'center', 'right', 'justify'], 'text', false, 'headingAlignment')}
          {number('font_size', c.props.font_size, (v) => prop('font_size', v))}
          {color('color', c.props.color, (v) => prop('color', v))}
        </>
      )}
      {c.type === 'image' && (
        <>
          {input('asset', c.props.asset, (v) => prop('asset', v), images)}
          {input('caption', c.props.caption, (v) => prop('caption', v))}
          {input('alignment', c.props.alignment, (v) => prop('alignment', v), ['start', 'center', 'end', 'stretch'], 'text', false, 'imageAlignment')}
          <label>
            <input
              data-example-history
              type="checkbox"
              checked={c.props.preserve_aspect}
              onChange={(e) => prop('preserve_aspect', e.target.checked)}
            />
            {t('preserve')}
          </label>
          {help('preserve')}
        </>
      )}
      {c.type === 'file-attachment' && (
        <>
          {input('file', c.props.file, (v) => prop('file', v), keys)}
          {input('label', c.props.label, (v) => prop('label', v))}
        </>
      )}
      {c.type === 'code-block' && input('language', c.props.language, (v) => prop('language', v))}
      {(c.type === 'callout' || c.type === 'panel') && input('title', c.props.title, (v) => prop('title', v), undefined, 'text', false, 'componentTitle')}
      {c.type === 'callout' &&
        input('tone', c.props.tone, (v) => prop('tone', v), ['information', 'tip', 'warning', 'danger'])}
      {'gap' in c.props && number('gap', c.props.gap, (v) => prop('gap', v ?? 0))}
      {c.type === 'row' &&
        c.props.widths.map((v, i) => (
          <label key={i}>
            {t('ratio')} {i + 1}
            <input
              data-example-history
              type="number"
              step="any"
              value={v}
              onChange={(e) =>
                prop(
                  'widths',
                  c.props.widths.map((w, j) => (i === j ? Number(e.target.value) : w)),
                  String(i),
                )
              }
            />
          </label>
        ))}
      {c.type === 'row' && c.props.widths.length > 0 && help('ratio')}
      {c.type === 'grid' && number('columns', c.props.columns, (v) => prop('columns', v ?? 1))}
      {c.type === 'divider' && (
        <>
          {number('thickness', c.props.thickness, (v) => prop('thickness', v ?? 1))}
          {input('color', c.props.color, (v) => prop('color', v), undefined, 'color', false, 'dividerColor')}
        </>
      )}
      {c.type === 'spacer' && number('size', c.props.size, (v) => prop('size', v ?? 0))}

      {c.type === 'graphic-canvas' && (() => {
        const canvas = c.props as GraphicCanvasProps
        const patchCanvas = (fn: (props: GraphicCanvasProps) => void, part: string) =>
          change((d) => {
            const target = find(d, block.id)
            if (target.content.type === 'graphic-canvas') fn(target.content.props)
          }, block.id + '-graphic-' + part)
        const selectedEntry = graphicSelection.length === 1 ? findGraphic(canvas, graphicSelection[0]) : undefined
        const selected = selectedEntry?.object
        const geometryLocked = !!selectedEntry && graphicNodeLocked(selectedEntry)
        const patchObject = (fn: (object: NonNullable<typeof selected>) => void, part: string) => {
          const geometry = ['x', 'y', 'width', 'height', 'radius', 'head', 'font-size'].includes(part)
          if (!selected || (geometry && geometryLocked)) return
          patchCanvas((props) => {
            const entry = findGraphic(props, selected.id)
            if (!entry) return
            if (geometry && graphicNodeLocked(entry)) throw Error(t('graphicTransformRejected'))
            fn(entry.object)
          }, 'object-' + selected.id + '-' + part)
        }
        const bounded = (name: string, value: number, min: number, max: number, fn: (v: number) => void, disabled = false, hint = name) =>
          number(name, value, (v) => fn(clampGraphicNumber(v ?? value, min, max, value)), disabled, hint)
        const geometryNumber = (name: string, value: number, min: number, max: number, fn: (v: number) => void, hint = name) =>
          bounded(name, value, min, max, fn, geometryLocked, hint)
        const paintColor = (name: string, value: string | undefined, fn: (v: string | undefined) => void, hint = name) => (
          <div key={name} className="ex-color">
            {input(name, value?.slice(0, 7) ?? '#93c5fd', (v) => fn(v + (value?.length === 9 ? value.slice(7) : '')), undefined, 'color', false, hint)}
            <button onClick={() => fn(undefined)}>{t('reset')}</button>
          </div>
        )
        return <>
          {/* A locked background cannot be replaced, removed or refitted
              until it is unlocked; switching to Diagram would remove it. */}
          <label>{t('graphicMode')}
            <select data-example-history value={canvas.mode} disabled={canvas.background?.locked}
              onChange={(e) => patchCanvas((props) => {
                if (props.background?.locked) return
                if (e.target.value === 'diagram') { props.mode = 'diagram'; props.background = undefined }
                else if (props.background) props.mode = 'annotation'
              }, 'mode')}>
              <option value="diagram">{t('diagram')}</option>
              <option value="annotation">{t('annotation')}</option>
            </select>
          </label>
          {help('graphicMode')}
          {bounded('graphicWidth', canvas.width, 10, 100000, (v) => patchCanvas((props) => { props.width = v }, 'width'))}
          {bounded('graphicHeight', canvas.height, 10, 100000, (v) => patchCanvas((props) => { props.height = v }, 'height'))}
          <label>{t('graphicBackground')}
            <select data-example-history value={canvas.background?.asset ?? ''} disabled={canvas.background?.locked}
              onChange={(e) => patchCanvas((props) => {
                if (props.background?.locked) return
                const v = e.target.value
                if (!v) { props.background = undefined; props.mode = 'diagram' }
                else {
                  props.background = { asset: v, fit: props.background?.fit ?? 'contain', locked: props.background?.locked ?? true }
                  props.mode = 'annotation'
                }
              }, 'background')}>
              <option value="">{t('auto')}</option>
              {images.map((key) => <option key={key} value={key}>{key}</option>)}
            </select>
          </label>
          {help('graphicBackground')}
          {canvas.background && <>
            <label>{t('graphicFit')}
              <select data-example-history value={canvas.background.fit} disabled={canvas.background.locked}
                onChange={(e) => patchCanvas((props) => {
                  if (props.background && !props.background.locked)
                    props.background.fit = e.target.value as typeof props.background.fit
                }, 'fit')}>
                <option value="contain">{t('graphicContain')}</option>
                <option value="cover">{t('graphicCover')}</option>
                <option value="stretch">{t('stretch')}</option>
              </select>
            </label>
            {help('graphicFit')}
            <label>
              <input data-example-history type="checkbox" checked={canvas.background.locked}
                onChange={(e) => patchCanvas((props) => { if (props.background) props.background.locked = e.target.checked }, 'background-locked')} />
              {t('graphicBackgroundLocked')}
            </label>
            {help('graphicBackgroundLocked')}
          </>}
          {selected && <>
            <h4>{t('graphicShape-' + selected.shape.type)}</h4>
            {bounded('graphicOpacity', selected.opacity, 0, 1, (v) => patchObject((o) => { o.opacity = v }, 'opacity'))}
            <label>
              <input data-example-history type="checkbox" checked={selected.visible}
                onChange={(e) => patchObject((o) => { o.visible = e.target.checked }, 'visible')} />
              {t('visible')}
            </label>
            {help('graphicVisible')}
            <label>
              <input data-example-history type="checkbox" checked={selected.locked}
                onChange={(e) => patchObject((o) => { o.locked = e.target.checked }, 'locked')} />
              {t('graphicLock')}
            </label>
            {help('graphicLock')}
            {geometryNumber('graphicX', selected.transform[4], -1000000, 1000000, (v) => patchObject((o) => { o.transform[4] = v }, 'x'))}
            {geometryNumber('graphicY', selected.transform[5], -1000000, 1000000, (v) => patchObject((o) => { o.transform[5] = v }, 'y'))}
            {(selected.shape.type === 'rectangle' || selected.shape.type === 'ellipse' || selected.shape.type === 'image') && <>
              {/* Shrinking a rectangle also clamps its corner radius to
                  half the smaller side, as the contract requires. */}
              {geometryNumber('width', selected.shape.props.width, 0.01, 100000, (v) => patchObject((o) => {
                if ('width' in o.shape.props) o.shape.props.width = v
                if (o.shape.type === 'rectangle')
                  o.shape.props.radius = clampGraphicRadius(o.shape.props.width, o.shape.props.height, o.shape.props.radius)
              }, 'width'), 'graphicObjectWidth')}
              {geometryNumber('height', selected.shape.props.height, 0.01, 100000, (v) => patchObject((o) => {
                if ('height' in o.shape.props) o.shape.props.height = v
                if (o.shape.type === 'rectangle')
                  o.shape.props.radius = clampGraphicRadius(o.shape.props.width, o.shape.props.height, o.shape.props.radius)
              }, 'height'), 'graphicObjectHeight')}
            </>}
            {selected.shape.type === 'rectangle' && geometryNumber('radius', selected.shape.props.radius, 0,
              Math.min(selected.shape.props.width, selected.shape.props.height) / 2,
              (v) => patchObject((o) => {
                if (o.shape.type === 'rectangle')
                  o.shape.props.radius = clampGraphicRadius(o.shape.props.width, o.shape.props.height, v)
              }, 'radius'), 'graphicRadius')}
            {(selected.shape.type === 'rectangle' || selected.shape.type === 'ellipse') && <>
              {paintColor('graphicFill', selected.shape.props.paint.fill, (v) => patchObject((o) => {
                if (o.shape.type === 'rectangle' || o.shape.type === 'ellipse') o.shape.props.paint.fill = v
              }, 'fill'))}
              {paintColor('graphicStroke', selected.shape.props.paint.stroke?.color, (v) => patchObject((o) => {
                if (o.shape.type === 'rectangle' || o.shape.type === 'ellipse')
                  o.shape.props.paint.stroke = v ? { color: v, width: o.shape.props.paint.stroke?.width ?? 2 } : undefined
              }, 'stroke'))}
              {selected.shape.props.paint.stroke && bounded('thickness', selected.shape.props.paint.stroke.width, 0.01, 100000,
                (v) => patchObject((o) => {
                  if ((o.shape.type === 'rectangle' || o.shape.type === 'ellipse') && o.shape.props.paint.stroke)
                    o.shape.props.paint.stroke.width = v
                }, 'stroke-width'), false, 'graphicStrokeWidth')}
            </>}
            {(selected.shape.type === 'line' || selected.shape.type === 'arrow' || selected.shape.type === 'freehand') && <>
              {paintColor('graphicStroke', selected.shape.props.stroke.color, (v) => patchObject((o) => {
                if (o.shape.type === 'line' || o.shape.type === 'arrow' || o.shape.type === 'freehand')
                  o.shape.props.stroke.color = v ?? o.shape.props.stroke.color
              }, 'stroke'))}
              {bounded('thickness', selected.shape.props.stroke.width, 0.01, 100000, (v) => patchObject((o) => {
                if (o.shape.type === 'line' || o.shape.type === 'arrow' || o.shape.type === 'freehand')
                  o.shape.props.stroke.width = v
              }, 'stroke-width'), false, 'graphicStrokeWidth')}
            </>}
            {selected.shape.type === 'arrow' && geometryNumber('graphicHeadSize', selected.shape.props.head_size, 0.01, 100000,
              (v) => patchObject((o) => { if (o.shape.type === 'arrow') o.shape.props.head_size = v }, 'head'))}
            {selected.shape.type === 'image' && input('asset', selected.shape.props.asset,
              (v) => patchObject((o) => { if (o.shape.type === 'image') o.shape.props.asset = v }, 'asset'), images)}
            {selected.shape.type === 'text' && <>
              {geometryNumber('width', selected.shape.props.width, 0.01, 100000,
                (v) => patchObject((o) => { if (o.shape.type === 'text') o.shape.props.width = v }, 'width'), 'graphicTextWidth')}
              {geometryNumber('font_size', selected.shape.props.font_size, 0.01, 100000,
                (v) => patchObject((o) => { if (o.shape.type === 'text') o.shape.props.font_size = v }, 'font-size'), 'graphicFontSize')}
              {paintColor('color', selected.shape.props.color,
                (v) => patchObject((o) => { if (o.shape.type === 'text' && v) o.shape.props.color = v }, 'color'), 'graphicTextColor')}
              {input('alignment', selected.shape.props.alignment,
                (v) => patchObject((o) => { if (o.shape.type === 'text') o.shape.props.alignment = v }, 'alignment'),
                ['left', 'center', 'right', 'justify'], 'text', false, 'graphicTextAlignment')}
              <label>
                <input data-example-history type="checkbox" checked={selected.shape.props.bold}
                  onChange={(e) => patchObject((o) => { if (o.shape.type === 'text') o.shape.props.bold = e.target.checked }, 'bold')} />
                {t('bold')}
              </label>
              {help('bold')}
              <label>
                <input data-example-history type="checkbox" checked={selected.shape.props.italic}
                  onChange={(e) => patchObject((o) => { if (o.shape.type === 'text') o.shape.props.italic = e.target.checked }, 'italic')} />
                {t('italic')}
              </label>
              {help('italic')}
            </>}
          </>}
        </>
      })()}
      <h4>{t('layout')}</h4>
      {number('width', p.width, (v) => common('width', v))}
      {number('height', p.height, (v) => common('height', v))}
      {input('alignment', p.alignment, (v) => common('alignment', v || undefined), [
        '',
        'start',
        'center',
        'end',
        'stretch',
      ])}
      {color('background', p.background, (v) => common('background', v))}
      {(['margin', 'padding'] as const).map((field) => {
        const edges = p[field] ?? { top: 0, bottom: 0, right: 0, left: 0 }
        return (
          <details key={field}>
            <summary>{t(field)}</summary>
            {(['top', 'right', 'bottom', 'left'] as const).map((side) =>
              number(side, edges[side], (v) => common(field, { ...edges, [side]: v ?? 0 }, side), false, null),
            )}
            {help(field)}
          </details>
        )
      })}
      <details>
        <summary>{t('border')}</summary>
        {number('width', border.width, (v) => common('border', { ...border, width: v ?? 0 }, 'width'), false, 'borderWidth')}
        {number('radius', border.radius, (v) => common('border', { ...border, radius: v ?? 0 }, 'radius'), false, 'borderRadius')}
        {input('color', border.color, (v) => common('border', { ...border, color: v }, 'color'), undefined, 'color', false, 'borderColor')}
        <button onClick={() => common('border', undefined)}>{t('reset')}</button>
      </details>
    </>
  )
}
