import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { flushSync } from 'react-dom'
import { attachment, useText } from './bridge'
import { useI18n } from '../i18n/I18nProvider'
import { stepLabel } from '../stepPresets'
import { formerTarget, resolveTarget, stepEntries } from './referenceModel'
import type { WorkflowStep } from '../workflow'
import {
  children,
  headings,
  flatten,
  type ReferenceView,
  type Locate,
  type FollowRequest,
  type Block,
  type Draft,
  type Edges,
  type Paragraph,
  type Rich,
  type Version,
  readingKey,
} from './model'

function Picture({ token, version, alt, assetKey, priority, onBeforeLayout, onSettled }: {
  token: number; version: Version; alt: string; assetKey: string
  priority?: boolean; onBeforeLayout?: () => void; onSettled?: (loaded: boolean) => void
}) {
  const ref = useRef<HTMLSpanElement>(null)
  const [src, setSrc] = useState('')
  const [decoded, setDecoded] = useState(false)
  const [error, setError] = useState('')
  const loadNow = useRef<() => void>(() => {})
  const settled = useRef(onSettled)
  settled.current = onSettled
  const beforeLayout = useRef(onBeforeLayout)
  beforeLayout.current = onBeforeLayout
  useLayoutEffect(() => {
    if (error) settled.current?.(false)
    else if (decoded) settled.current?.(true)
  }, [error, decoded])
  useEffect(() => {
    setError('')
    setSrc('')
    setDecoded(false)
    let url = '',
      closed = false,
      started = false
    const load = () => {
      if (started || closed) return
      started = true
      observer.disconnect()
      void invoke<ArrayBuffer>('example_image', { token, version, key: assetKey })
        .then((bytes) => {
          if (!closed) {
            url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
            setSrc(url)
          }
        })
        .catch((e) => {
          if (!closed) {
            beforeLayout.current?.()
            flushSync(() => setError(String(e)))
          }
        })
    }
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (entry.isIntersecting) load()
      },
      { rootMargin: '500px' },
    )
    loadNow.current = load
    observer.observe(ref.current!)
    return () => {
      closed = true
      loadNow.current = () => {}
      observer.disconnect()
      if (url) URL.revokeObjectURL(url)
    }
  }, [token, assetKey, version.session, version.revision])
  // A reading anchor may be outside the initial placeholder viewport.
  useEffect(() => {
    if (priority) loadNow.current()
  }, [priority, token, assetKey, version.session, version.revision])
  return (
    <span ref={ref} data-example-picture>
      {error ? <span role="alert">{error}</span> : <>
        {!decoded && <span data-example-search-exclude>{alt}</span>}
        {src && <img src={src} alt={alt}
          style={decoded ? undefined : { position: 'absolute', width: 0, height: 0, opacity: 0 }}
          onLoad={() => {
            if (decoded) return
            beforeLayout.current?.()
            // Measure and compensate in the same layout turn, before paint
            // or another user navigation can invalidate the captured anchor.
            flushSync(() => setDecoded(true))
          }}
          onError={() => settled.current?.(false)} />}
      </>}
    </span>
  )
}

function Text({ paragraph: p }: { paragraph: Paragraph }) {
  return (
    <p style={{ textAlign: p.alignment as CSSProperties['textAlign'] }}>
      {p.spans.map(({ text, style: s }, i) => {
        const content = (
          <span
            style={{
              whiteSpace: 'pre-wrap',
              fontSize: s?.font_size,
              fontWeight: s?.bold ? 'bold' : undefined,
              fontStyle: s?.italic ? 'italic' : undefined,
              color: s?.color,
              backgroundColor: s?.highlight,
              verticalAlign: s?.script === 'superscript' ? 'super' : s?.script === 'subscript' ? 'sub' : undefined,
              textDecoration: [s?.strike ? 'line-through' : '', s?.underline ? 'underline' : ''].join(' '),
            }}
          >
            {text}
          </span>
        )
        return s?.link && /^https?:\/\//.test(s.link) ? (
          <button className="ex-link" key={i} onClick={() => navigator.clipboard.writeText(s.link!)} title={s.link}>
            {content}
          </button>
        ) : (
          <span key={i}>{content}</span>
        )
      })}
    </p>
  )
}
function RichView({ value }: { value: Rich }) {
  return value.blocks.map((block, i) => {
    if (block.type === 'paragraph') return <Text key={i} paragraph={block.props} />
    const Tag = block.type === 'bullet-list' ? 'ul' : 'ol'
    return (
      <Tag key={i}>
        {block.props.items.map((p, j) => (
          <li key={j}>
            <Text paragraph={p} />
          </li>
        ))}
      </Tag>
    )
  })
}
function edges(e?: Edges) {
  return e ? [e.top, e.right, e.bottom, e.left].map((n) => n + 'px').join(' ') : undefined
}

export type View = { draft: Draft; version: Version; references?: ReferenceView | null; locate?: (target: Locate) => void }

function Configuration({ value }: { value: unknown }) {
  return typeof value === 'string' ? <span>{value}</span> : <pre style={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>{JSON.stringify(value, null, 2)}</pre>
}

function WorkflowTree({ steps, view, prefix = '', rootPosition }: { steps: readonly WorkflowStep[]; view: View; prefix?: string; rootPosition?: string }) {
  const { t } = useI18n()
  const label = useText()
  const references = view.references
  if (!references) return null
  return <ol>{steps.map((step, index) => {
    const position = rootPosition ?? prefix + (index + 1)
    const identity = references.identities.find(item => item.kind === 'step' && item.target === step.id)
    return <li key={step.id}>
      <strong>{position} · {stepLabel(step, references.template.tool_instances, t)}</strong> <code>{step.id}</code>
      {identity && view.locate && <button data-example-search-exclude onClick={() => view.locate?.({ kind: 'step', id: identity.id })}>{label('locateStep')}</button>}
      {step.type === 'if' ? <><p>{label('thenBranch')}</p><WorkflowTree steps={step.then_steps} view={view} prefix={position + '.IF.'} />
        <p>{label('elseBranch')}</p><WorkflowTree steps={step.else_steps} view={view} prefix={position + '.ELSE.'} /></>
        : step.type === 'for' || step.type === 'while' ? <WorkflowTree steps={step.steps} view={view} prefix={position + '.'} /> : null}
    </li>
  })}</ol>
}

function ReferenceBody({ block, view, priorityImage, onImageSettled, onBeforeImageLayout }: {
  block: Block; view: View; priorityImage?: string;
  onImageSettled?: (id: string, loaded: boolean) => void; onBeforeImageLayout?: (id: string) => void
}) {
  const t = useText()
  const { t: translate } = useI18n()
  const c = block.content
  const refs = view.references
  if (c.type !== 'step-reference' && c.type !== 'tool-reference' && c.type !== 'chart-reference' && c.type !== 'workflow-overview') return null
  const unavailable = (id: string) => <p className="ex-note" role="status" data-example-search-exclude>{t('referenceUnavailable')}: {id}</p>
  const locate = (target: Locate, key: string) => view.locate && <button data-example-search-exclude onClick={() => view.locate?.(target)}>{t(key)}</button>
  const fields = (selected: string[], values: Record<string, unknown>) => <dl>{selected.map(field => values[field] === undefined ? null : <div key={field}><dt>{t(field)}</dt><dd><Configuration value={values[field]} /></dd></div>)}</dl>
  let body: ReactNode = null
  if (c.type === 'step-reference') {
    const target = resolveTarget(refs, 'step', c.props.identity)
    const entry = refs && stepEntries(refs.template.workflow.steps).find(item => item.step.id === target)
    if (entry && refs) {
      const step = entry.step
      const { id: _id, type: _type, steps: _steps, then_steps: _then, else_steps: _else, bindings, ...settings } = step as unknown as Record<string, unknown>
      const bindingSettings = bindings ?? (step.type === 'bg-interaction' && step.operation.kind === 'command' && 'bindings' in step.operation ? step.operation.bindings : undefined) ??
        (step.type === 'bg-interaction' && step.operation.kind === 'get-buffer-data' && step.operation.selection.kind === 'count' ? { count: step.operation.selection.count } : undefined) ??
        (step.type === 'show-message' && step.fields.some(field => field.kind === 'output') ? step.fields.filter(field => field.kind === 'output') : undefined) ??
        (step.type === 'output' || step.type === 'set-variable' ? step.value : step.type === 'if' || step.type === 'while' || step.type === 'assert' ? { left: step.left, right: step.right } :
          step.type === 'string-process' || step.type === 'byte-process' || step.type === 'array-process' ? step.arguments : undefined)
      body = <>{fields(c.props.fields, { name: stepLabel(step, refs.template.tool_instances, translate) + ' (' + step.id + ')', position: entry.position, type: step.type,
        target: 'target' in step ? step.target : 'background_id' in step ? step.background_id : undefined, arguments: step.type === 'tool-action' ? step.arguments : settings, bindings: bindingSettings })}{locate({ kind: 'step', id: c.props.identity }, 'locateStep')}</>
    } else body = unavailable(formerTarget(refs, 'step', c.props.identity))
  } else if (c.type === 'tool-reference') {
    const tool = refs?.template.tool_instances.find(item => item.id === resolveTarget(refs, 'tool', c.props.identity))
    body = tool ? <>{fields(c.props.fields, { name: tool.display_name ? tool.display_name + ' (' + tool.id + ')' : tool.id, tool: tool.tool, setup: tool.setup })}{locate({ kind: 'tool', id: c.props.identity }, 'locateTool')}</> : unavailable(formerTarget(refs, 'tool', c.props.identity))
  } else if (c.type === 'chart-reference') {
    const chart = refs?.template.output_views?.charts.find(item => item.id === c.props.chart_id)
    const file = c.props.expected_image ? view.draft.files[c.props.expected_image] : undefined
    let configuration: ReactNode = unavailable(c.props.chart_id)
    if (chart) {
      const { id, title, source, page, outputs, ...settings } = chart
      configuration = <>{fields(c.props.fields, { title: title || id, source: source ?? { page, outputs }, settings })}{locate({ kind: 'chart', id: c.props.chart_id }, 'locateChart')}</>
    }
    body = <>{configuration}
      {(c.props.expected_text || file) && <section><strong>{t('expectedResult')}</strong><p>{c.props.expected_text}</p>
        {file && c.props.expected_image && <figure><Picture key={file.token + ':' + c.props.expected_image + ':' + view.version.revision} token={file.token} version={view.version} assetKey={c.props.expected_image} alt={t('expectedResult')} priority={priorityImage === block.id} onBeforeLayout={() => onBeforeImageLayout?.(block.id)} onSettled={loaded => onImageSettled?.(block.id, loaded)} /></figure>}</section>}
    </>
  } else if (refs) {
    const entries = stepEntries(refs.template.workflow.steps)
    const roots = c.props.roots.map(root => ({
      root, index: entries.findIndex(item => item.step.id === resolveTarget(refs, 'step', root)),
    })).sort((a, b) => (a.index < 0 ? entries.length : a.index) - (b.index < 0 ? entries.length : b.index))
    body = roots.length ? roots.map(({ root, index }) => {
      const entry = entries[index]
      return <div key={root}>{entry ? <WorkflowTree steps={[entry.step]} view={view} rootPosition={entry.position} /> : unavailable(formerTarget(refs, 'step', root))}</div>
    }) : <WorkflowTree steps={refs.template.workflow.steps} view={view} />
  }
  return <section className="ex-panel"><strong>{t(c.type)}</strong>{body}<p style={{ whiteSpace: 'pre-wrap' }}>{c.props.note}</p></section>
}
export function BlockView({
  block,
  view,
  inside,
  inline,
  editing,
  number,
  priorityImage,
  onImageSettled,
  onBeforeImageLayout,
}: {
  block: Block
  view: View
  inside?: ReactNode
  editing?: boolean
  inline?: ReactNode
  number?: string
  priorityImage?: string
  onImageSettled?: (id: string, loaded: boolean) => void
  onBeforeImageLayout?: (id: string) => void
}) {
  const c = block.content,
    p = block.common,
    border = p?.border
  const t = useText()
  const [error, setError] = useState('')
  function body() {
    switch (c.type) {
      case 'heading': {
        const Tag = (['h1', 'h2', 'h3'] as const)[c.props.level - 1]
        return (
          <Tag
            style={{
              fontSize: c.props.font_size,
              color: c.props.color,
              textAlign: c.props.alignment as CSSProperties['textAlign'],
            }}
          >
            {number && number + ' '}
            {inline ?? c.props.text}
          </Tag>
        )
      }
      case 'rich-text':
        return inline ?? <RichView value={c.props} />
      case 'image': {
        const { asset, alignment, caption, preserve_aspect } = c.props
        const file = view.draft.files[asset]
        return (
          <figure
            style={
              {
                textAlign: alignment === 'stretch' ? 'center' : (alignment as CSSProperties['textAlign']),
                height: p?.height,
                '--image-height': p?.height ? '100%' : 'auto',
                '--fit': preserve_aspect ? 'contain' : 'fill',
                '--image-width': alignment === 'stretch' || p?.width ? '100%' : 'auto',
              } as CSSProperties
            }
          >
            {file && (
              <Picture
                key={file.token + ':' + asset + ':' + view.version.session + ':' + view.version.revision}
                token={file.token} assetKey={asset} version={view.version} alt={caption || asset}
                priority={priorityImage === block.id}
                onBeforeLayout={() => onBeforeImageLayout?.(block.id)}
                onSettled={(loaded) => onImageSettled?.(block.id, loaded)}
              />
            )}
            <figcaption>{caption}</figcaption>
          </figure>
        )
      }
      case 'callout':
        return (
          <aside className={'ex-note ' + c.props.tone}>
            <strong>{c.props.title || t(c.props.tone)}</strong>
            {inline ?? <RichView value={c.props.text} />}
          </aside>
        )
      case 'table':
        return (
          inline ?? (
            <div className="ex-scroll">
              <table>
                {c.props.headers && (
                  <thead>
                    <tr>
                      {c.props.headers.map((h, i) => (
                        <th key={i}>{h}</th>
                      ))}
                    </tr>
                  </thead>
                )}
                <tbody>
                  {c.props.rows.map((row, i) => (
                    <tr key={i}>
                      {row.map((cell, j) => (
                        <td key={j}>{cell}</td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )
        )
      case 'code-block':
        return (
          <div className="ex-code">
            <div className="ex-bar">
              {c.props.language}
              <button data-example-search-exclude onClick={() => navigator.clipboard.writeText(c.props.text).catch((e) => setError(String(e)))}>
                {t('copy')}
              </button>
            </div>
            {inline ?? <pre>{c.props.text}</pre>}
          </div>
        )
      case 'file-attachment': {
        const f = view.draft.files[c.props.file]
        return (
          <div className="ex-bar">
            <strong>{c.props.label}</strong>
            {c.props.file} · {f?.size} B{' '}
            <button data-example-search-exclude disabled={!f} onClick={() => attachment(view.version, f.token).catch((e) => setError(String(e)))}>
              {t('saveAs')}
            </button>
          </div>
        )
      }
      case 'column':
      case 'grid':
      case 'row': {
        let columns = '1fr'
        if (c.type === 'grid') columns = 'repeat(' + c.props.columns + ',minmax(0,1fr))'
        if (c.type === 'row') {
          const widths = c.props.widths.filter((_, i) => editing || c.props.children[i].common?.visible !== false)
          // CSS leaves space unclaimed when the sum of flex factors is below one.
          const largest = Math.max(...widths)
          columns = widths.map((w) => 'minmax(0,' + w / largest + 'fr)').join(' ')
        }
        return (
          <div className="ex-layout" style={{ gap: c.props.gap, gridTemplateColumns: columns }}>
            {inside ?? nested()}
          </div>
        )
      }
      case 'panel':
        return (
          <section className="ex-panel">
            <strong>{c.props.title}</strong>
            {inside ?? nested()}
          </section>
        )
      case 'divider':
        return <hr style={{ border: 0, borderTop: c.props.thickness + 'px solid ' + c.props.color }} />
      case 'spacer':
        return <div style={{ height: c.props.size }} />
      case 'step-reference':
      case 'workflow-overview':
      case 'tool-reference':
      case 'chart-reference':
        return <ReferenceBody block={block} view={view} priorityImage={priorityImage} onImageSettled={onImageSettled} onBeforeImageLayout={onBeforeImageLayout} />
      default:
        return (
          <aside className="ex-note">
            {t(c.type)} · {t('retained')} {c.props.note}
          </aside>
        )
    }
  }
  function nested() {
    return children(block)
      ?.filter((b) => b.common?.visible !== false)
      .map((b) => <BlockView key={b.id} view={view} block={b} />)
  }
  return (
    <div
      data-component={block.id}
      className="ex-block"
      style={{
        width: p?.width,
        minHeight: p?.height,
        justifySelf: p?.alignment,
        alignSelf: p?.alignment,
        margin: edges(p?.margin),
        padding: edges(p?.padding),
        backgroundColor: p?.background,
        border: border && border.width + 'px solid ' + border.color,
        borderRadius: border?.radius,
      }}
    >
      {body()}
      {error && <div role="alert">{error}</div>}
    </div>
  )
}

type Reading = {
  query: string
  match?: string
  chapter?: string
  anchor: string
  offset: number
  imageFraction?: number
  collapsed: string[]
  numbered: boolean
  toc: boolean
  autoFollow?: boolean
  followIdentity?: string
}
export function Viewer({ view, preview = false, tools, readingId, follow }: { view: View; preview?: boolean; tools?: ReactNode; readingId?: string | null; follow?: FollowRequest | null }) {
  const t = useText()
  const doc = useRef<HTMLDivElement>(null)
  const key = preview ? '' : readingKey(readingId)
  const [reading, set] = useState<Reading>(() => {
    try {
      const json = key && localStorage.getItem(key)
      if (json) return JSON.parse(json)
    } catch {
      /* Use defaults. */
    }
    return { query: '', anchor: '', offset: 0, collapsed: [], numbered: false, toc: true }
  })
  const { query, collapsed, numbered, toc } = reading
  const [active, setActive] = useState(reading.chapter ?? '')
  const chapter = useRef(reading.chapter ?? '')
  const navigationTop = useRef<number | null>(null)
  const navigationTarget = useRef('')
  const blocks = view.draft.document.components
  const seenFollow = useRef<number | undefined>(undefined)
  const matches = flatten(blocks, true).filter(({ block }) => block.content.type === 'step-reference' && block.content.props.identity === reading.followIdentity)
  const titles = headings(blocks)
  const nodes = () => Array.from(doc.current!.querySelectorAll<HTMLElement>('[data-component]'))
  const searchBox = useRef<HTMLInputElement>(null)
  type Position = Pick<Reading, 'anchor' | 'offset' | 'imageFraction'>
  const position = useRef<Position>({ anchor: reading.anchor, offset: reading.offset, imageFraction: reading.imageFraction })
  const [priorityImage, setPriorityImage] = useState(reading.anchor)
  const pendingImage = useRef<Position | null>(null)
  const layoutAnchor = useRef<{ target: HTMLElement; contentTop: number } | null>(null)
  function beforeImageLayout(id: string) {
    // The image is decoded out of flow until this point. Capture the
    // visible content, not the old reading position from another window.
    if (layoutAnchor.current || pendingImage.current?.anchor === id) return
    const viewport = doc.current!
    const bounds = viewport.getBoundingClientRect()
    const explicit = navigationTop.current !== null &&
      Math.abs(viewport.scrollTop - navigationTop.current) <= 0.5
    const visible = nodes().filter((n) => {
      if (n.dataset.component === id || n.querySelector('[data-component]')) return false
      const rect = n.getBoundingClientRect()
      return rect.bottom > bounds.top && rect.top < bounds.bottom
    })
    const requested = explicit && visible.find((n) => n.dataset.component === navigationTarget.current)
    // An untouched page starts at the top, even when its first image
    // initially occupies only a short placeholder.
    if (viewport.scrollTop <= 0.5 && !requested) return
    const inPicture = position.current.imageFraction !== undefined &&
      visible.find((n) => n.dataset.component === position.current.anchor)
    // When a short placeholder exposes both sides of the image, prefer
    // the start of content near the reading edge over a clipped tail
    // from above it. Otherwise preserve content crossing that edge.
    const nearStart = visible.find((n) => {
      const top = n.getBoundingClientRect().top
      return top >= bounds.top && top <= bounds.top + bounds.height / 4
    })
    const crossing = visible.find((n) => n.getBoundingClientRect().top < bounds.top)
    const target = requested || inPicture || nearStart || crossing || visible[0]
    if (target) layoutAnchor.current = {
      target,
      contentTop: target.getBoundingClientRect().top - bounds.top + viewport.scrollTop,
    }
  }
  function cancelImageRestore() {
    pendingImage.current = null
    if (doc.current) doc.current.style.overflowAnchor = ''
  }
  function restorePosition(target: HTMLElement, saved: Position) {
    const image = target.querySelector<HTMLImageElement>('img')
    const viewport = doc.current!
    if (image && saved.imageFraction !== undefined) {
      const rect = image.getBoundingClientRect()
      viewport.scrollTop += rect.top - viewport.getBoundingClientRect().top + saved.imageFraction * rect.height
    } else {
      scrollTo(target)
      viewport.scrollTop += saved.offset + 6
    }
  }
  function imageSettled(id: string, loaded: boolean) {
    const saved = pendingImage.current
    if (!saved || saved.anchor !== id) {
      const anchor = layoutAnchor.current
      layoutAnchor.current = null
      const viewport = doc.current!
      if (anchor && viewport.contains(anchor.target)) {
        const delta = anchor.target.getBoundingClientRect().top - viewport.getBoundingClientRect().top +
          viewport.scrollTop - anchor.contentTop
        const explicit = navigationTop.current !== null &&
          Math.abs(viewport.scrollTop - navigationTop.current) <= 0.5
        viewport.scrollTop += delta
        if (explicit) navigationTop.current = viewport.scrollTop
        remember()
      }
      return
    }
    layoutAnchor.current = null
    const target = nodes().find((n) => n.dataset.component === id)
    cancelImageRestore()
    if (target) {
      if (loaded) restorePosition(target, saved)
      else scrollTo(target)
    }
    navigationTop.current = doc.current!.scrollTop
    navigationTarget.current = saved.anchor
    remember()
  }
  function selectChapter(id: string) {
    chapter.current = id
    setActive(id)
  }
  function scrollTo(target: HTMLElement) {
    const viewport = doc.current!
    viewport.scrollTop += target.getBoundingClientRect().top - viewport.getBoundingClientRect().top - 6
  }
  function go(id: string) {
    cancelImageRestore()
    layoutAnchor.current = null
    const all = nodes()
    const index = all.findIndex((n) => n.dataset.component === id)
    if (index < 0) return
    scrollTo(all[index])
    const heading = all.slice(0, index + 1).reverse()
      .find((n) => n.querySelector(':scope > h1,:scope > h2,:scope > h3'))
    selectChapter(heading?.dataset.component ?? titles[0]?.id ?? '')
    // Scroll may be clamped, or may not generate an event at all.
    // Ignore the resulting scroll event until the viewport actually moves again.
    navigationTop.current = doc.current!.scrollTop
    navigationTarget.current = id
    remember()
  }
  function persist() {
    try {
      if (key) localStorage.setItem(key, JSON.stringify({ ...reading, ...position.current, chapter: chapter.current }))
    } catch {
      /* Reading still works without storage. */
    }
  }
  function remember() {
    // Do not publish the placeholder position while restoring an image.
    if (pendingImage.current) {
      if (Math.abs(doc.current!.scrollTop - (navigationTop.current ?? 0)) <= 0.5) return
      cancelImageRestore()
    }
    const top = doc.current!.getBoundingClientRect().top
    const above = nodes().filter((n) => n.getBoundingClientRect().top <= top + 24)
    const current = above.at(-1)
    const image = current?.querySelector<HTMLImageElement>(':scope > figure img, :scope > .ex-panel > section > figure img')
    const rect = image?.getBoundingClientRect()
    position.current = {
      anchor: current?.dataset.component ?? '',
      offset: current ? top - current.getBoundingClientRect().top : 0,
      imageFraction: rect && rect.height > 0 && top >= rect.top && top < rect.bottom
        ? (top - rect.top) / rect.height : undefined,
    }
    if (
      navigationTop.current === null ||
      Math.abs(doc.current!.scrollTop - navigationTop.current) > 0.5 ||
      !titles.some((h) => h.id === chapter.current)
    ) {
      navigationTop.current = null
      navigationTarget.current = ''
      selectChapter(
        above.reverse().find((n) => n.querySelector(':scope > h1,:scope > h2,:scope > h3'))?.dataset.component ??
          titles[0]?.id ??
          '',
      )
    }
    persist()
  }
  useLayoutEffect(() => {
    cancelImageRestore()
    layoutAnchor.current = null
    const saved = position.current
    navigationTarget.current = saved.anchor
    const target = nodes().find((n) => n.dataset.component === saved.anchor)
    if (target) {
      const picture = target.querySelector(':scope > figure [data-example-picture], :scope > .ex-panel > section > figure [data-example-picture]')
      const image = picture?.querySelector('img')
      if (picture && !picture.querySelector('[role="alert"]') && (!image?.complete || image.style.position === 'absolute')) {
        // Preserve the actual anchor until its real layout is available.
        pendingImage.current = saved
        doc.current!.style.overflowAnchor = 'none'
        setPriorityImage(saved.anchor)
        scrollTo(target)
        navigationTop.current = doc.current!.scrollTop
        return
      }
      if (image?.complete && !image.naturalHeight) scrollTo(target)
      else restorePosition(target, saved)
    }
    navigationTop.current = titles.some((h) => h.id === chapter.current) ? doc.current!.scrollTop : null
    remember()
  }, [view.version.revision, toc, numbered])
  useEffect(() => {
    persist()
  }, [reading])
  useEffect(() => {
    if (!preview && reading.query) searchBox.current?.focus({ preventScroll: true })
  }, [])
  useEffect(() => {
    if (!follow || follow.sequence <= (seenFollow.current ?? -1)) return
    // A detached reader can receive a selection before the matching
    // snapshot. Keep only that latest selection until its revision arrives.
    if (!preview && reading.autoFollow && follow.version.session === view.version.session && follow.version.revision > view.version.revision) return
    seenFollow.current = follow.sequence
    if (preview || !reading.autoFollow || follow.version.session !== view.version.session || follow.version.revision !== view.version.revision) return
    const matching = flatten(blocks, true).filter(({ block }) => block.content.type === 'step-reference' && block.content.props.identity === follow.identity)
    set(old => ({ ...old, followIdentity: follow.identity }))
    if (matching.length) go(matching[0].block.id)
  }, [follow, reading.autoFollow, view.version.session, view.version.revision, blocks])
  const selected = titles.findIndex((h) => h.id === active)
  const parentIds = new Set(titles.flatMap((h) => h.parents))
  const numberMap = new Map(titles.map((h) => [h.id, h.number]))
  function tree(items: Block[]): ReactNode {
    return items
      .filter((b) => b.common?.visible !== false)
      .map((block) => {
        const nested = children(block)
        return (
          <BlockView
            key={block.id}
            block={block}
            view={view}
            number={numbered ? numberMap.get(block.id) : undefined}
            priorityImage={priorityImage}
            onImageSettled={imageSettled}
            onBeforeImageLayout={beforeImageLayout}
            inside={nested ? tree(nested) : undefined}
          />
        )
      })
  }
  function matchingNodes() {
    if (!query) return []
    return nodes().filter((n) => {
      if (n.querySelector('[data-component]'))
        return n.querySelector(':scope > .ex-panel > strong')?.textContent?.toLowerCase().includes(query.toLowerCase())
      // Exclude action labels and operational errors, but keep link buttons
      // that contain the author's actual rich text.
      const walker = document.createTreeWalker(n, NodeFilter.SHOW_TEXT, {
        acceptNode: (node) => node.parentElement?.closest('[data-example-search-exclude], [role="alert"]')
          ? NodeFilter.FILTER_REJECT
          : NodeFilter.FILTER_ACCEPT,
      })
      let text = ''
      let group: Element | null = null
      while (walker.nextNode()) {
        const node = walker.currentNode
        const next = node.parentElement?.closest('p,li,td,th,pre,strong,figcaption,.ex-bar') ?? n
        if (group !== next) text += '\n'
        group = next
        text += node.textContent ?? ''
      }
      return text.toLowerCase().includes(query.toLowerCase())
    })
  }
  function search(back: boolean) {
    const matches = matchingNodes()
    if (!matches.length) {
      set((old) => ({ ...old, match: '' }))
      return
    }
    const found = matches.findIndex((n) => n.dataset.component === reading.match)
    const index = ((found < 0 && back ? 0 : found) + (back ? -1 : 1) + matches.length) % matches.length
    const match = matches[index].dataset.component!
    set((old) => ({ ...old, match }))
    go(match)
  }
  const [hits, setHits] = useState('')
  // Component IDs are stable across remount and Dock/Undock. Never persist
  // a DOM node or array index that can become invalid after a revision.
  useLayoutEffect(() => {
    nodes().forEach((n) => n.classList.remove('ex-hit'))
    if (!query || reading.match === undefined) {
      setHits('')
      return
    }
    const matches = matchingNodes()
    const index = matches.findIndex((n) => n.dataset.component === reading.match)
    if (index >= 0) matches[index].classList.add('ex-hit')
    else if (reading.match) set((old) => ({ ...old, match: '' }))
    setHits(matches.length ? index + 1 + ' / ' + matches.length : '0')
  }, [query, reading.match, view.version.revision, numbered, view.references])
  return (
    <section className="ex-viewer">
      <div className="ex-bar ex-head">
        {tools}
        {!preview && <label><input type="checkbox" checked={!!reading.autoFollow} onChange={e => set({ ...reading, autoFollow: e.target.checked })} />{t('autoFollow')}</label>}
        {!preview && reading.autoFollow && matches.length > 1 && <select aria-label={t('otherReferences')} value="" onChange={e => { if (e.target.value) go(e.target.value) }}><option value="">{t('otherReferences')}</option>{matches.map(({ block }, index) => <option key={block.id} value={block.id}>{block.common?.name || t('step-reference') + ' ' + (index + 1)}</option>)}</select>}
        <button onClick={() => set({ ...reading, toc: !toc })}>{t('contents')}</button>
        <button disabled={selected <= 0} onClick={() => go(titles[selected - 1].id)}>
          {t('previous')}
        </button>
        <button disabled={selected + 1 >= titles.length} onClick={() => go(titles[selected + 1].id)}>
          {t('next')}
        </button>
        <input
          aria-label={t('search')}
          ref={searchBox}
          type="search"
          placeholder={t('search')}
          value={query}
          onChange={(e) => {
            set({ ...reading, query: e.target.value, match: undefined })
          }}
          onKeyDown={(e) => {
            if (!e.nativeEvent.isComposing && e.key === 'Enter' && query) search(e.shiftKey)
          }}
        />
        <button disabled={!query} onClick={() => search(false)}>
          {t('search')}
        </button>
        {hits}
      </div>
      <div className="ex-pages">
        {toc && (
          <nav>
            <label>
              <input type="checkbox" checked={numbered} onChange={() => set({ ...reading, numbered: !numbered })} />
              {t('numbering')}
            </label>
            {titles
              .filter((h) => !h.parents.some((p) => collapsed.includes(p)))
              .map((h) => (
                <div key={h.id} style={{ paddingLeft: h.parents.length * 12 }}>
                  {parentIds.has(h.id) && (
                    <button
                      onClick={() =>
                        set({
                          ...reading,
                          collapsed: collapsed.includes(h.id)
                            ? collapsed.filter((x) => x !== h.id)
                            : [...collapsed, h.id],
                        })
                      }
                    >
                      {collapsed.includes(h.id) ? '▸' : '▾'}
                    </button>
                  )}
                  <button aria-current={active === h.id} onClick={() => go(h.id)}>
                    {numbered && h.number + ' '}
                    {h.text}
                  </button>
                </div>
              ))}
          </nav>
        )}
        <div
          className="ex-document" ref={doc} onScroll={remember}
          onWheel={cancelImageRestore} onTouchStart={cancelImageRestore}
          onPointerDown={(e) => { if (e.target === doc.current) cancelImageRestore() }}
          onKeyDown={(e) => {
            if (['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End', ' '].includes(e.key))
              cancelImageRestore()
          }}
        >
          <article>{tree(blocks)}</article>
        </div>
      </div>
    </section>
  )
}
