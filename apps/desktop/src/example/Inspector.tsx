import { useText, isImage } from './bridge'
import { find, kinds, type Draft, type Block, type Common, type Table, type Rich } from './model'
import RichEditor from './RichEditor'

export type Change = (fn: (draft: Draft) => void, group?: string) => void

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
      return (
        <textarea
          data-example-history
          aria-label={t(c.type)}
          rows={c.type === 'heading' ? 1 : 5}
          value={c.props.text}
          onChange={(e) => patch({ text: e.target.value }, 'text')}
        />
      )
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
export function Inspector({ draft, block, change }: { draft: Draft; block?: Block; change: Change }) {
  const t = useText()
  const input = (
    name: string,
    value: string | number | undefined,
    onChange: (value: string) => void,
    options?: string[],
    type = 'text',
  ) => (
    <label key={name}>
      {t(name)}
      {options ? (
        <select data-example-history value={value ?? ''} onChange={(e) => onChange(e.target.value)}>
          {options.map((k) => (
            <option key={k} value={k}>
              {k.includes('/') || /^\d+$/.test(k) ? k : t(k || 'auto')}
            </option>
          ))}
        </select>
      ) : (
        <input
          data-example-history
          type={type}
          step={type === 'number' ? 'any' : undefined}
          value={value ?? ''}
          onChange={(e) => onChange(e.target.value)}
        />
      )}
    </label>
  )
  const number = (name: string, value: number | undefined, fn: (v: number | undefined) => void) =>
    input(name, value, (v) => fn(v === '' ? undefined : Number(v)), undefined, 'number')
  const color = (name: string, value: string | undefined, fn: (v: string | undefined) => void) => (
    <div key={name} className="ex-color">
      {input(name, value ?? '#334155', fn, undefined, 'color')}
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
          (field) =>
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
            ),
        )}
        {input('tags', m.tags.join(','), (v) =>
          change((d) => {
            d.manifest.tags = v ? v.split(',') : []
          }, 'tags'),
        )}
      </>
    )
  }
  const c = block.content
  const p = block.common ?? {}
  if (!kinds.includes(c.type as (typeof kinds)[number])) return <p>{t('retained')}</p>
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
      {c.type === 'heading' && (
        <>
          {input('level', c.props.level, (v) => prop('level', Number(v)), ['1', '2', '3'])}
          {input('alignment', c.props.alignment, (v) => prop('alignment', v), ['left', 'center', 'right', 'justify'])}
          {number('font_size', c.props.font_size, (v) => prop('font_size', v))}
          {color('color', c.props.color, (v) => prop('color', v))}
        </>
      )}
      {c.type === 'image' && (
        <>
          {input('asset', c.props.asset, (v) => prop('asset', v), images)}
          {input('caption', c.props.caption, (v) => prop('caption', v))}
          {input('alignment', c.props.alignment, (v) => prop('alignment', v), ['start', 'center', 'end', 'stretch'])}
          <label>
            <input
              data-example-history
              type="checkbox"
              checked={c.props.preserve_aspect}
              onChange={(e) => prop('preserve_aspect', e.target.checked)}
            />
            {t('preserve')}
          </label>
        </>
      )}
      {c.type === 'file-attachment' && (
        <>
          {input('file', c.props.file, (v) => prop('file', v), keys)}
          {input('label', c.props.label, (v) => prop('label', v))}
        </>
      )}
      {c.type === 'code-block' && input('language', c.props.language, (v) => prop('language', v))}
      {(c.type === 'callout' || c.type === 'panel') && input('title', c.props.title, (v) => prop('title', v))}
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
      {c.type === 'grid' && number('columns', c.props.columns, (v) => prop('columns', v ?? 1))}
      {c.type === 'divider' && (
        <>
          {number('thickness', c.props.thickness, (v) => prop('thickness', v ?? 1))}
          {input('color', c.props.color, (v) => prop('color', v), undefined, 'color')}
        </>
      )}
      {c.type === 'spacer' && number('size', c.props.size, (v) => prop('size', v ?? 0))}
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
              number(side, edges[side], (v) => common(field, { ...edges, [side]: v ?? 0 }, side)),
            )}
          </details>
        )
      })}
      <details>
        <summary>{t('border')}</summary>
        {number('width', border.width, (v) => common('border', { ...border, width: v ?? 0 }, 'width'))}
        {number('radius', border.radius, (v) => common('border', { ...border, radius: v ?? 0 }, 'radius'))}
        {input('color', border.color, (v) => common('border', { ...border, color: v }, 'color'), undefined, 'color')}
        <button onClick={() => common('border', undefined)}>{t('reset')}</button>
      </details>
    </>
  )
}
