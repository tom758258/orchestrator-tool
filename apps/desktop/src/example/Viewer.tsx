import { Fragment, useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { flushSync } from 'react-dom'
import { attachment, useText } from './bridge'
import { useI18n } from '../i18n/I18nProvider'
import { stepLabel } from '../stepPresets'
import { readableReference, overviewStepText, overviewBranches, overviewSections, stepSummaries, teachingTitle, trimReferenceText, type ReadableContext, type StepEntry } from './referenceModel'
import { GraphicView } from './graphicView'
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
          onError={() => {
            // A decode failure is a settled picture, not a pending one:
            // record it so later restores do not wait for a load that
            // already finished.
            beforeLayout.current?.()
            flushSync(() => setError(alt))
          }} />}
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

function readableContext(view: View, t: ReadableContext['t']): ReadableContext {
  return {
    t,
    labelStep: step => stepLabel(step, view.references?.template.tool_instances ?? [], t),
    fileSizes: Object.fromEntries(Object.entries(view.draft.files).map(([key, file]) => [key, file.size])),
  }
}

function WorkflowTree({ entries, view, summaries }: { entries: readonly StepEntry[]; view: View; summaries: Map<string, string> }) {
  const { t } = useI18n()
  const label = useText()
  const references = view.references
  if (!references) return null
  const readable = readableContext(view, t)
  // The position in the text is the only numbering; a list marker would
  // renumber a selected section from 1 and duplicate the real position.
  return <ul style={{ listStyle: 'none', paddingLeft: 16 }}>{entries.map(entry => {
    const { step } = entry
    const identity = references.identities.find(item => item.kind === 'step' && item.target === step.id)
    const { text } = overviewStepText(entry, references, readable)
    const summary = summaries.get(step.id)
    return <li key={step.id}>
      {identity && view.locate
        ? <button aria-label={label('goToStep') + ': ' + text}
            onClick={() => view.locate?.({ kind: 'step', id: identity.id })}><strong>{text}</strong></button>
        : <strong>{text}</strong>}
      {summary && <p style={{ whiteSpace: 'pre-wrap' }}>{summary}</p>}
      {overviewBranches(entry).map(branch => <Fragment key={branch.label ?? 'body'}>
        {branch.label && <p>{label(branch.label)}</p>}
        <WorkflowTree entries={branch.entries} view={view} summaries={summaries} />
      </Fragment>)}
    </li>
  })}</ul>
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
  // Teaching order: title, author note, selected configuration or
  // overview, navigation, then the chart's expected result. Unfilled
  // parts are omitted instead of leaving empty sections.
  let body: ReactNode = null
  if (c.type === 'workflow-overview') {
    if (refs) {
      const sections = overviewSections(refs, c.props.roots)
      const summaries = stepSummaries(view.draft.document.components, refs)
      body = c.props.roots.length ? sections.map(section =>
        <div key={section.key}>{'entry' in section ? <WorkflowTree entries={[section.entry]} view={view} summaries={summaries} /> : unavailable(section.unavailable)}</div>)
        : <WorkflowTree entries={sections.flatMap(section => 'entry' in section ? [section.entry] : [])} view={view} summaries={summaries} />
    }
  } else {
    const details = readableReference(c, refs, readableContext(view, translate))
    const target: Locate = c.type === 'chart-reference' ? { kind: 'chart', id: c.props.chart_id }
      : { kind: c.type === 'step-reference' ? 'step' : 'tool', id: c.props.identity }
    const configuration = 'unavailable' in details ? unavailable(details.unavailable) : <>
      {details.fields.length > 0 && <dl>{details.fields.map(({ key, label, lines }) => <div key={key}><dt>{label}</dt>
        <dd>{lines.map((item, index) =>
          <div key={index} style={{ marginLeft: item.depth * 16, whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>{item.text}</div>)}</dd></div>)}</dl>}
      {locate(target, target.kind === 'step' ? 'goToStep' : target.kind === 'tool' ? 'goToTool' : 'goToChart')}
    </>
    body = configuration
    if (c.type === 'chart-reference') {
      const file = c.props.expected_image ? view.draft.files[c.props.expected_image] : undefined
      const expectedText = trimReferenceText(c.props.expected_text) ? c.props.expected_text : undefined
      body = <>{configuration}
        {(expectedText || file) && <section><strong>{t('expectedResult')}</strong>
          {expectedText && <p style={{ whiteSpace: 'pre-wrap' }}>{expectedText}</p>}
          {file && c.props.expected_image && <figure><Picture key={file.token + ':' + c.props.expected_image + ':' + view.version.revision} token={file.token} version={view.version} assetKey={c.props.expected_image} alt={t('expectedResult')} priority={priorityImage === block.id} onBeforeLayout={() => onBeforeImageLayout?.(block.id)} onSettled={loaded => onImageSettled?.(block.id, loaded)} /></figure>}</section>}
      </>
    }
  }
  return <section className="ex-panel">
    <strong style={{ whiteSpace: 'pre-wrap' }}>{teachingTitle(c.props.teaching_title, t(c.type))}</strong>
    {trimReferenceText(c.props.note) && <p style={{ whiteSpace: 'pre-wrap' }}>{c.props.note}</p>}
    {body}
  </section>
}
// The selected graphic editor and read-only blocks share document layout.
export function blockCommonStyle(block: Block): CSSProperties {
  const p = block.common
  const border = p?.border
  return {
    width: p?.width,
    minHeight: p?.height,
    justifySelf: p?.alignment,
    alignSelf: p?.alignment,
    margin: edges(p?.margin),
    padding: edges(p?.padding),
    backgroundColor: p?.background,
    border: border && border.width + 'px solid ' + border.color,
    borderRadius: border?.radius,
  }
}

export function BlockView({
  block,
  view,
  inside,
  inline,
  editing,
  priorityImage,
  onImageSettled,
  onBeforeImageLayout,
}: {
  block: Block
  view: View
  inside?: ReactNode
  editing?: boolean
  inline?: ReactNode
  priorityImage?: string
  onImageSettled?: (id: string, loaded: boolean) => void
  onBeforeImageLayout?: (id: string) => void
}) {
  const c = block.content,
    p = block.common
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
      case 'graphic-canvas':
        return <GraphicView props={c.props} draft={view.draft} version={view.version} label={t(c.type)} />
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
      style={blockCommonStyle(block)}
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
  // Content anchor for the reading position: the fraction through the
  // anchor block and, when measurable, the character index of the text
  // at the viewport top. Pixel offsets alone do not survive a width
  // change: a long block reflows shorter and the same pixel offset
  // lands in the next block.
  fraction?: number
  charIndex?: number
  lineOffset?: number
  imageFraction?: number
  collapsed: string[]
  toc: boolean
  autoFollow?: boolean
  followIdentity?: string
  followKind?: Locate['kind']
}
// `tools` are the window operations for the current mode (docked:
// library/undock/collapse, detached: dock). Reading settings are shared:
// the width choice only exists while docked (the detached window is
// resized natively), Auto Follow exists in both reader modes, and the
// editor preview gets neither.
export function Viewer({ view, preview = false, tools, readingId, follow, readerWidth, onReaderWidth }: {
  view: View; preview?: boolean; tools?: ReactNode; readingId?: string | null; follow?: FollowRequest | null
  readerWidth?: number; onReaderWidth?: (width: number) => void
}) {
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
    return { query: '', anchor: '', offset: 0, collapsed: [], toc: true, autoFollow: true }
  })
  const { query, collapsed, toc } = reading
  const [active, setActive] = useState(reading.chapter ?? '')
  const chapter = useRef(reading.chapter ?? '')
  const navigationTop = useRef<number | null>(null)
  const navigationTarget = useRef('')
  const blocks = view.draft.document.components
  const seenFollow = useRef<number | undefined>(undefined)
  // Each successful opening gets a fresh reading session, so an absent
  // choice means the default for this opening: follow. Only an explicit
  // opt-out during this same opening turns it off; editing, collapsing,
  // docking and detaching restore that stored choice unchanged.
  const autoFollow = reading.autoFollow !== false
  const followMatches = (kind: Locate['kind'] | undefined, identity: string | undefined) => {
    if (kind === 'chart' && !view.references?.template.output_views?.charts.some(chart => chart.id === identity)) return []
    return flatten(blocks, true).filter(({ block }) => {
      const c = block.content
      return kind === 'chart'
        ? c.type === 'chart-reference' && c.props.chart_id === identity
        : c.type === (kind === 'tool' ? 'tool-reference' : 'step-reference') &&
          'identity' in c.props && c.props.identity === identity
    })
  }
  const matches = followMatches(reading.followKind, reading.followIdentity)
  const titles = headings(blocks)
  const nodes = () => Array.from(doc.current!.querySelectorAll<HTMLElement>('[data-component]'))
  const searchBox = useRef<HTMLInputElement>(null)
  type Position = Pick<Reading, 'anchor' | 'offset' | 'fraction' | 'charIndex' | 'lineOffset' | 'imageFraction'>
  const position = useRef<Position>({ anchor: reading.anchor, offset: reading.offset, fraction: reading.fraction, charIndex: reading.charIndex, lineOffset: reading.lineOffset, imageFraction: reading.imageFraction })
  const [priorityImage, setPriorityImage] = useState(reading.anchor)
  const pendingImage = useRef<Position | null>(null)
  // A capture taken while the anchor block's picture is still a
  // placeholder: 'image' means the viewport top is inside the
  // placeholder (imageFraction is the fraction through it, applied to
  // the real image on settle); 'block' means the top is elsewhere in
  // the block without measurable text, so the fraction is provisional
  // and is recaptured once at the settled geometry. Neither may be
  // overwritten by a placeholder-geometry capture in between.
  const provisionalImage = useRef<{ anchor: string; kind: 'image' | 'block' } | null>(null)
  const layoutAnchor = useRef<{ top: () => number | null; contentTop: number; targetId: string; recapture: boolean } | null>(null)
  // Last scroll position and limit a scroll event reported. A layout
  // change (width reflow, taller viewport, shrinking picture) can move
  // the viewport without the reader: the browser clamps scrollTop to
  // the new, smaller limit, and that scroll event can arrive before
  // any resize callback runs. Its geometry is the signature — the
  // limit shrank below the previous position and the viewport now sits
  // exactly at the new limit. A reader scrolling to the bottom leaves
  // the limit unchanged, so the two never look alike.
  const lastScroll = useRef<{ top: number; max: number } | null>(null)
  // A pending picture restore is cancelled only by an actual vertical
  // displacement or explicit navigation, never by input that cannot
  // move the viewport (horizontal wheel, End or wheel-down at the
  // scroll limit, a touch tap, pressing the scrollbar without
  // dragging): the reader has not chosen a new position, so the
  // settled picture must still restore the anchor. Input handlers
  // therefore only record an intent when displacement in that
  // direction is possible; the scroll event that actually displaces
  // the viewport performs the cancellation in remember(). The intent
  // itself matters for one ordering: genuine input immediately
  // followed by a layout shrink, where the only scroll event is the
  // clamp landing in the intent's direction — that displacement is
  // the reader's, not the layout's. It expires quickly, because a
  // real displacement begins within a frame or two; a later clamp
  // after a no-displacement input must not inherit a stale intent.
  const scrollIntent = useRef<{ dir: -1 | 1; top: number; at: number } | null>(null)
  const touchY = useRef<number | null>(null)
  function noteScrollIntent(dir: -1 | 1) {
    if (!pendingImage.current || !doc.current) return
    const viewport = doc.current
    const max = Math.max(0, viewport.scrollHeight - viewport.clientHeight)
    if (dir < 0 && viewport.scrollTop <= 0.5) return
    if (dir > 0 && viewport.scrollTop >= max - 0.5) return
    scrollIntent.current = { dir, top: viewport.scrollTop, at: performance.now() }
  }
  const pictureOf = (target: HTMLElement) =>
    target.querySelector(':scope > figure [data-example-picture], :scope > .ex-panel > section > figure [data-example-picture]')
  const picturePending = (picture: Element | null) => {
    if (!picture || picture.querySelector('[role="alert"]')) return false
    const image = picture.querySelector('img')
    return !image?.complete || image.style.position === 'absolute'
  }
  const docTop = (rect: DOMRect) => rect.top - doc.current!.getBoundingClientRect().top + doc.current!.scrollTop
  function persist() {
    try {
      if (key) localStorage.setItem(key, JSON.stringify({ ...reading, ...position.current, chapter: chapter.current }))
    } catch {
      /* Reading still works without storage. */
    }
  }
  function scrollTo(target: HTMLElement) {
    const viewport = doc.current!
    viewport.scrollTop += target.getBoundingClientRect().top - viewport.getBoundingClientRect().top - 6
  }
  function selectChapter(id: string) {
    chapter.current = id
    setActive(id)
  }
  // Text that stays in the block across picture decode: the placeholder
  // alt text and action labels are excluded so a character index
  // captured before decode still names the same character after it.
  const textWalker = (block: HTMLElement) => document.createTreeWalker(block, NodeFilter.SHOW_TEXT, {
    acceptNode: (node) => node.parentElement?.closest('[data-example-search-exclude], [role="alert"]')
      ? NodeFilter.FILTER_REJECT
      : NodeFilter.FILTER_ACCEPT,
  })
  // Character index of the text at the viewport top inside `block`, so
  // the same words return to the top after the block reflows at another
  // width. Undefined when the top edge is not over text (image, table
  // chrome, margins); the block fraction then carries the position.
  function topCharIndex(block: HTMLElement): { index: number; lineOffset: number } | undefined {
    const viewport = doc.current!
    const bounds = viewport.getBoundingClientRect()
    const docAny = document as Document & {
      caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null
      caretRangeFromPoint?: (x: number, y: number) => Range | null
    }
    for (const y of [bounds.top + 10, bounds.top + 2, bounds.top + 20]) {
      for (const x of [bounds.left + bounds.width / 2, bounds.left + 40, bounds.right - 40]) {
        let node: Node | null = null
        let offset = 0
        const pos = docAny.caretPositionFromPoint?.(x, y)
        if (pos) { node = pos.offsetNode; offset = pos.offset }
        else {
          const range = docAny.caretRangeFromPoint?.(x, y)
          if (range) { node = range.startContainer; offset = range.startOffset }
        }
        if (!node || node.nodeType !== 3 || !block.contains(node)) continue
        if (node.parentElement?.closest('[data-example-search-exclude], [role="alert"]')) continue
        let index = offset
        const walker = textWalker(block)
        for (let text = walker.nextNode(); text; text = walker.nextNode()) {
          if (text === node) {
            const range = document.createRange()
            range.setStart(node, offset)
            range.setEnd(node, Math.min(offset + 1, node.textContent?.length ?? offset))
            return { index, lineOffset: range.getBoundingClientRect().top - bounds.top }
          }
          index += text.textContent?.length ?? 0
        }
      }
    }
    return undefined
  }
  function charRange(block: HTMLElement, charIndex: number): Range | null {
    const walker = textWalker(block)
    let remaining = charIndex
    for (let text = walker.nextNode(); text; text = walker.nextNode()) {
      const length = text.textContent?.length ?? 0
      if (remaining <= length) {
        const range = document.createRange()
        range.setStart(text, Math.min(remaining, length))
        range.setEnd(text, Math.min(remaining + 1, length))
        return range
      }
      remaining -= length
    }
    return null
  }
  function restorePosition(target: HTMLElement, saved: Position) {
    const image = target.querySelector<HTMLImageElement>('img')
    const viewport = doc.current!
    if (image && saved.imageFraction !== undefined && image.style.position !== 'absolute') {
      const rect = image.getBoundingClientRect()
      if (rect.height > 0) {
        viewport.scrollTop += rect.top - viewport.getBoundingClientRect().top + saved.imageFraction * rect.height
        return
      }
    }
    if (saved.charIndex !== undefined) {
      const range = charRange(target, saved.charIndex)
      const rect = range?.getBoundingClientRect()
      if (rect && (rect.height > 0 || rect.top !== 0)) {
        viewport.scrollTop += rect.top - viewport.getBoundingClientRect().top - (saved.lineOffset ?? 0)
        return
      }
    }
    // One assignment: stepping through the block top first would let
    // an intermediate scroll clamp shift the final position.
    const rect = target.getBoundingClientRect()
    viewport.scrollTop += rect.top - viewport.getBoundingClientRect().top +
      (saved.fraction !== undefined && rect.height > 0 ? saved.fraction * rect.height : saved.offset)
  }
  // Capture the content anchor at the viewport top. This runs only for
  // a genuine user scroll (or once at settled picture geometry): the
  // stored anchor is canonical, and a programmatic restore must never
  // recapture over it, because capture is not the exact inverse of
  // restore at another width or under a scroll clamp, so each
  // recapture drifts the position a line at a time.
  function capturePosition() {
    const top = doc.current!.getBoundingClientRect().top
    const measured = nodes().map((n) => ({ n, rect: n.getBoundingClientRect() }))
    // The block containing the top edge; in a gap between blocks, the
    // next block with a negative offset, so the gap itself is the
    // position instead of the next block's first line.
    const current = measured.filter(({ rect }) => rect.top <= top && rect.bottom > top).at(-1)
      ?? measured.find(({ rect }) => rect.top > top)
      ?? measured.at(-1)
    if (!current) {
      position.current = { anchor: '', offset: 0, fraction: undefined, charIndex: undefined, lineOffset: undefined, imageFraction: undefined }
      provisionalImage.current = null
      persist()
      return
    }
    const { n, rect } = current
    const offset = top - rect.top
    const inside = offset >= 0 && offset <= rect.height
    const picture = pictureOf(n)
    const pending = picturePending(picture)
    let imageFraction: number | undefined
    if (picture) {
      const image = picture.querySelector('img')
      const area = !pending && image ? image.getBoundingClientRect() : picture.getBoundingClientRect()
      if (area.height > 0 && top >= area.top && top < area.bottom)
        imageFraction = (top - area.top) / area.height
    }
    const caret = inside && imageFraction === undefined ? topCharIndex(n) : undefined
    position.current = {
      anchor: n.dataset.component ?? '',
      offset,
      fraction: inside && rect.height > 0 ? offset / rect.height : undefined,
      charIndex: caret?.index,
      lineOffset: caret?.lineOffset,
      imageFraction,
    }
    provisionalImage.current = pending && imageFraction !== undefined
      ? { anchor: position.current.anchor, kind: 'image' }
      : pending && inside && caret === undefined
        ? { anchor: position.current.anchor, kind: 'block' }
        : null
    persist()
  }
  function deriveChapter() {
    const top = doc.current!.getBoundingClientRect().top
    selectChapter(
      nodes().filter((n) => n.getBoundingClientRect().top <= top + 24).reverse()
        .find((n) => n.querySelector(':scope > h1,:scope > h2,:scope > h3'))?.dataset.component ??
        titles[0]?.id ??
        '',
    )
  }
  function remember() {
    const viewport = doc.current!
    const max = Math.max(0, viewport.scrollHeight - viewport.clientHeight)
    const previous = lastScroll.current
    lastScroll.current = { top: viewport.scrollTop, max }
    // A browser clamp after the document shrank is not the reader
    // moving: keep the canonical anchor (and any pending picture
    // restore) for when the layout has room again, instead of
    // recapturing whatever the clamp left at the top. Mark the clamped
    // position programmatic; the resize/width path restores the anchor
    // when the viewport returns to a size that can reach it.
    const intent = scrollIntent.current
    if (intent && performance.now() - intent.at > 250) scrollIntent.current = null
    if (previous && viewport.scrollTop >= max - 0.5 &&
      previous.top > max + 0.5 && max < previous.max - 0.5) {
      // Unless the reader had just asked to move this way and the
      // clamp is the displacement that resulted: then the new
      // position is theirs, the pending restore is cancelled and the
      // visible content is captured like any genuine scroll.
      if (pendingImage.current && scrollIntent.current &&
        Math.sign(viewport.scrollTop - scrollIntent.current.top) === scrollIntent.current.dir &&
        Math.abs(viewport.scrollTop - scrollIntent.current.top) > 0.5) {
        cancelImageRestore()
        navigationTop.current = null
        navigationTarget.current = ''
        capturePosition()
        deriveChapter()
        persist()
        return
      }
      scrollIntent.current = null
      navigationTop.current = viewport.scrollTop
      persist()
      return
    }
    // Do not publish the placeholder position while restoring an image.
    if (pendingImage.current) {
      if (Math.abs(doc.current!.scrollTop - (navigationTop.current ?? 0)) <= 0.5) return
      cancelImageRestore()
    }
    // A scroll event at the exact programmatic position (restore,
    // navigation, image compensation, or a clamped restore that could
    // not reach the anchor) is not the user moving: keep the canonical
    // anchor and chapter instead of recapturing what happens to be at
    // the top, which under a clamp is different content entirely.
    if (navigationTop.current !== null &&
      Math.abs(doc.current!.scrollTop - navigationTop.current) <= 0.5) {
      persist()
      return
    }
    navigationTop.current = null
    navigationTarget.current = ''
    scrollIntent.current = null
    capturePosition()
    deriveChapter()
    persist()
  }
  // Put the canonical anchor back at the top after a remount, revision,
  // contents toggle, width change or native resize. The anchor itself
  // is never rewritten here, so same-geometry restores are exact,
  // width round trips return to the original content, and a restore
  // clamped by the scroll limit keeps the anchor for when there is
  // room again.
  function restoreCanonical() {
    const saved = position.current
    provisionalImage.current = null
    const target = nodes().find((n) => n.dataset.component === saved.anchor)
    if (!target) {
      if (!saved.anchor) {
        doc.current!.scrollTop = 0
      } else {
        // The anchor block was deleted or hidden by this revision: the
        // visible content is the only position left to keep.
        capturePosition()
        deriveChapter()
      }
      navigationTop.current = doc.current!.scrollTop
      navigationTarget.current = position.current.anchor
      if (!titles.some((h) => h.id === chapter.current)) deriveChapter()
      persist()
      return
    }
    const picture = pictureOf(target)
    if (picturePending(picture)) {
      // Preserve the actual anchor until its real layout is available.
      pendingImage.current = saved
      doc.current!.style.overflowAnchor = 'none'
      setPriorityImage(saved.anchor)
      scrollTo(target)
    } else if (picture && !picture.querySelector('img')?.naturalHeight) {
      scrollTo(target)
    } else {
      restorePosition(target, saved)
    }
    navigationTop.current = doc.current!.scrollTop
    navigationTarget.current = saved.anchor
    if (!titles.some((h) => h.id === chapter.current)) {
      const all = nodes()
      const index = all.findIndex((n) => n.dataset.component === saved.anchor)
      selectChapter(all.slice(0, index + 1).reverse()
        .find((n) => n.querySelector(':scope > h1,:scope > h2,:scope > h3'))?.dataset.component ??
        titles[0]?.id ?? '')
    }
    persist()
  }
  const restoreRef = useRef(restoreCanonical)
  restoreRef.current = restoreCanonical
  function beforeImageLayout(id: string) {
    // The image is decoded out of flow until this point. Capture the
    // visible content, not the old reading position from another window.
    if (layoutAnchor.current || pendingImage.current?.anchor === id) return
    if (provisionalImage.current?.anchor === id && provisionalImage.current.kind === 'image') return
    const viewport = doc.current!
    const bounds = viewport.getBoundingClientRect()
    const explicit = navigationTop.current !== null &&
      Math.abs(viewport.scrollTop - navigationTop.current) <= 0.5
    const all = nodes()
    const imageNode = all.find((n) => n.dataset.component === id)
    const anchorNode = all.find((n) => n.dataset.component === position.current.anchor)
    const elementTop = (n: HTMLElement) => () =>
      viewport.contains(n) ? docTop(n.getBoundingClientRect()) : null
    let top: (() => number | null) | null = null
    let targetId = ''
    const choose = (n: HTMLElement) => { top = elementTop(n); targetId = n.dataset.component ?? '' }
    if (explicit && navigationTarget.current === id && imageNode) {
      // Navigated to the picture block itself: keep its top, do not let
      // the expansion pull the reader to the content below it.
      choose(imageNode)
    } else if (viewport.scrollTop <= 0.5 && !(anchorNode && imageNode &&
      (imageNode.compareDocumentPosition(anchorNode) & Node.DOCUMENT_POSITION_FOLLOWING))) {
      // An untouched page starts at the top, even when its first image
      // initially occupies only a short placeholder.
      return
    } else if (anchorNode && imageNode && anchorNode !== imageNode &&
      (imageNode.compareDocumentPosition(anchorNode) & Node.DOCUMENT_POSITION_FOLLOWING)) {
      // The reading anchor is below the picture: preserve it (or its
      // captured character when it is a panel containing the picture).
      if (anchorNode.contains(imageNode) && position.current.charIndex !== undefined) {
        const range = charRange(anchorNode, position.current.charIndex)
        if (range) {
          top = () => {
            const rect = range.getBoundingClientRect()
            return rect.height > 0 || rect.top !== 0 ? docTop(rect) : null
          }
          targetId = position.current.anchor
        }
      }
      if (!top && anchorNode.getBoundingClientRect().bottom > bounds.top &&
        anchorNode.getBoundingClientRect().top < bounds.bottom) choose(anchorNode)
    } else if (anchorNode && anchorNode === imageNode && position.current.offset < 0) {
      choose(anchorNode)
    } else if (anchorNode && imageNode && anchorNode !== imageNode && !anchorNode.contains(imageNode) &&
      anchorNode.getBoundingClientRect().top <= bounds.top &&
      anchorNode.getBoundingClientRect().bottom > bounds.top + bounds.height / 4) {
      // The anchor fills the reading edge; expansion below it must not
      // pull the reader to a block starting further down.
      choose(anchorNode)
    }
    if (!top) {
      const visible = all.filter((n) => {
        if (n.dataset.component === id || n.querySelector('[data-component]')) return false
        const rect = n.getBoundingClientRect()
        return rect.bottom > bounds.top && rect.top < bounds.bottom
      })
      const requested = explicit && visible.find((n) => n.dataset.component === navigationTarget.current)
      // When a short placeholder exposes both sides of the image, prefer
      // the start of content near the reading edge over a clipped tail
      // from above it. Otherwise preserve content crossing that edge.
      const nearStart = visible.find((n) => {
        const topEdge = n.getBoundingClientRect().top
        return topEdge >= bounds.top && topEdge <= bounds.top + bounds.height / 4
      })
      const crossing = visible.find((n) => n.getBoundingClientRect().top < bounds.top)
      const target = requested || nearStart || crossing || visible[0]
      if (target) choose(target)
    }
    if (top) layoutAnchor.current = {
      top,
      contentTop: top() ?? 0,
      targetId,
      // Compensation that preserved content other than the canonical
      // anchor after a user scroll updates the anchor to what the
      // reader now sees, once, at settled geometry. A clamped or
      // explicit position keeps its anchor instead.
      recapture: navigationTop.current === null && targetId !== position.current.anchor,
    }
  }
  function cancelImageRestore() {
    pendingImage.current = null
    scrollIntent.current = null
    if (doc.current) doc.current.style.overflowAnchor = ''
  }
  function imageSettled(id: string, loaded: boolean) {
    const saved = pendingImage.current
    if (saved && saved.anchor === id) {
      layoutAnchor.current = null
      if (provisionalImage.current?.anchor === id) provisionalImage.current = null
      const target = nodes().find((n) => n.dataset.component === id)
      cancelImageRestore()
      if (target) {
        if (loaded) restorePosition(target, saved)
        else scrollTo(target)
      }
      navigationTop.current = doc.current!.scrollTop
      navigationTarget.current = saved.anchor
      persist()
      return
    }
    if (provisionalImage.current?.anchor === id && provisionalImage.current.kind === 'image') {
      // The top was inside the placeholder: apply its fraction to the
      // real image instead of preserving the content below it, which
      // would land at the image's bottom edge.
      layoutAnchor.current = null
      provisionalImage.current = null
      const target = nodes().find((n) => n.dataset.component === id)
      if (target) {
        if (loaded) restorePosition(target, position.current)
        else scrollTo(target)
      }
      navigationTop.current = doc.current!.scrollTop
      navigationTarget.current = id
      persist()
      return
    }
    const anchor = layoutAnchor.current
    layoutAnchor.current = null
    const viewport = doc.current!
    if (anchor) {
      const now = anchor.top()
      if (now !== null) {
        const explicit = navigationTop.current !== null &&
          Math.abs(viewport.scrollTop - navigationTop.current) <= 0.5
        viewport.scrollTop += now - anchor.contentTop
        if (explicit) navigationTop.current = viewport.scrollTop
      }
    }
    if (provisionalImage.current?.anchor === id || anchor?.recapture) {
      if (provisionalImage.current?.anchor === id) provisionalImage.current = null
      capturePosition()
      deriveChapter()
      navigationTop.current = viewport.scrollTop
    } else if (anchor) {
      navigationTop.current = viewport.scrollTop
      persist()
    }
  }
  function go(id: string) {
    cancelImageRestore()
    layoutAnchor.current = null
    provisionalImage.current = null
    const all = nodes()
    const index = all.findIndex((n) => n.dataset.component === id)
    if (index < 0) return
    scrollTo(all[index])
    const heading = all.slice(0, index + 1).reverse()
      .find((n) => n.querySelector(':scope > h1,:scope > h2,:scope > h3'))
    selectChapter(heading?.dataset.component ?? titles[0]?.id ?? '')
    // The navigation target itself is the anchor (its top 6px below the
    // viewport top), even when the scroll is clamped or a following
    // block starts within a few pixels: recapturing here would anchor
    // that following block instead.
    position.current = { anchor: id, offset: -6, fraction: undefined, charIndex: undefined, lineOffset: undefined, imageFraction: undefined }
    // Scroll may be clamped, or may not generate an event at all.
    // Ignore the resulting scroll event until the viewport actually moves again.
    navigationTop.current = doc.current!.scrollTop
    navigationTarget.current = id
    persist()
  }
  useLayoutEffect(() => {
    cancelImageRestore()
    layoutAnchor.current = null
    restoreCanonical()
  }, [view.version.revision, toc, view.references])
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
    if (!preview && autoFollow && follow.version.session === view.version.session && follow.version.revision > view.version.revision) return
    // Mark every other request seen, including ones received while follow
    // is off, in preview, or from a stale session/revision, so none of
    // them can replay later. No visible match leaves the reader in place.
    seenFollow.current = follow.sequence
    if (preview || !autoFollow || follow.version.session !== view.version.session || follow.version.revision !== view.version.revision) return
    const matching = followMatches(follow.kind, follow.identity)
    set(old => ({ ...old, followIdentity: follow.identity, followKind: follow.kind }))
    if (matching.length) go(matching[0].block.id)
  }, [follow, autoFollow, view.version.session, view.version.revision, blocks])
  const selected = titles.findIndex((h) => h.id === active)
  const parentIds = new Set(titles.flatMap((h) => h.parents))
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
  }, [query, reading.match, view.version.revision, view.references])
  const [settingsOpen, setSettingsOpen] = useState(false)
  const settingsBox = useRef<HTMLDivElement>(null)
  const settingsButton = useRef<HTMLButtonElement>(null)
  const settingsPanelId = useId()
  const autoFollowHelpId = useId()
  useEffect(() => {
    if (!settingsOpen) return
    const outside = (event: PointerEvent) => {
      if (!settingsBox.current?.contains(event.target as Node)) setSettingsOpen(false)
    }
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      setSettingsOpen(false)
      settingsButton.current?.focus({ preventScroll: true })
    }
    document.addEventListener('pointerdown', outside)
    document.addEventListener('keydown', escape)
    return () => {
      document.removeEventListener('pointerdown', outside)
      document.removeEventListener('keydown', escape)
    }
  }, [settingsOpen])
  // Changing the docked width reflows the document; put the saved reading
  // anchor back at the same offset so chapter, search and position stay.
  // While a picture restore is pending (or the anchor is a provisional
  // placeholder capture), a layout change must not scroll to the
  // placeholder or recapture it: the settled picture applies the
  // canonical anchor at the final geometry. Only record where the
  // layout left the viewport, so the clamp's scroll event is not
  // mistaken for the reader abandoning the restore. Only an actual
  // displacement (its scroll event deviating from the recorded
  // position) or explicit navigation cancels the pending restore;
  // input that cannot move the viewport leaves it intact.
  const layoutMovedViewport = () => {
    if (pendingImage.current || provisionalImage.current) {
      if (doc.current) navigationTop.current = doc.current.scrollTop
      return true
    }
    return false
  }
  const previousWidth = useRef(readerWidth)
  useLayoutEffect(() => {
    if (previousWidth.current === readerWidth) return
    previousWidth.current = readerWidth
    if (!layoutMovedViewport()) restoreCanonical()
  }, [readerWidth])
  // Native resizing (detached window, panel constraint, window height)
  // reflows or re-clamps the document without a readerWidth change.
  // Any size change restores the canonical anchor: a width change
  // reflows the content, a taller viewport can clamp the position
  // above the anchor, and returning to the earlier size must find the
  // anchor again instead of staying at the clamped position. The
  // clamp's own scroll event may arrive before this callback; the
  // geometry check in remember() keeps it from overwriting the anchor
  // in the meantime.
  const previousSize = useRef<{ width: number; height: number } | null>(null)
  useEffect(() => {
    if (typeof ResizeObserver === 'undefined' || !doc.current) return
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect
      if (width <= 0 || height <= 0) return
      const previous = previousSize.current
      previousSize.current = { width, height }
      if (!previous) return
      if (Math.abs(width - previous.width) <= 0.5 &&
        Math.abs(height - previous.height) <= 0.5) return
      if (!layoutMovedViewport()) restoreRef.current()
    })
    observer.observe(doc.current)
    return () => observer.disconnect()
  }, [])
  return (
    <section className="ex-viewer">
      <div className="ex-head ex-reader-head">
        {(tools || !preview) && (
          <div className="ex-reader-row">
            {tools}
            {!preview && (
              <div className="ex-reader-settings" ref={settingsBox}
                onBlur={(e) => {
                  if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget as Node)) setSettingsOpen(false)
                }}>
                <button ref={settingsButton} type="button" aria-expanded={settingsOpen} aria-controls={settingsPanelId}
                  onClick={() => setSettingsOpen(!settingsOpen)}
                  onKeyDown={(e) => {
                    if (e.key !== 'ArrowDown') return
                    e.preventDefault()
                    flushSync(() => setSettingsOpen(true))
                    settingsBox.current?.querySelector<HTMLElement>('select, input')?.focus()
                  }}>
                  {t('readerSettings')} <span aria-hidden="true">▾</span>
                </button>
                {settingsOpen && (
                  <div className="ex-reader-settings-panel" id={settingsPanelId} role="group" aria-label={t('readerSettings')}>
                    {onReaderWidth && (
                      <label className="ex-reader-setting">{t('readerWidth')}
                        <select value={readerWidth} onChange={(e) => onReaderWidth(+e.target.value)}>
                          <option value={360}>{t('readerWidthNarrow')}</option>
                          <option value={440}>{t('readerWidthMedium')}</option>
                          <option value={720}>{t('readerWidthWide')}</option>
                        </select>
                      </label>
                    )}
                    <div className="ex-reader-setting">
                      <label className="ex-auto-follow">
                        <input type="checkbox" checked={autoFollow} aria-describedby={autoFollowHelpId}
                          onChange={(e) => set({ ...reading, autoFollow: e.target.checked })} />
                        {t('autoFollow')}
                      </label>
                      <p className="ex-reader-settings-help" id={autoFollowHelpId}>{t('autoFollowHelp')}</p>
                    </div>
                  </div>
                )}
              </div>
            )}
          </div>
        )}
        <div className="ex-reader-row">
          <button type="button" aria-pressed={toc} onClick={() => set({ ...reading, toc: !toc })}>{t('contents')}</button>
          <button type="button" className="ex-chapter-step" disabled={selected <= 0}
            aria-label={t('previous')} title={t('previous')} onClick={() => go(titles[selected - 1].id)}>
            <span aria-hidden="true">‹</span>
          </button>
          <button type="button" className="ex-chapter-step" disabled={selected + 1 >= titles.length}
            aria-label={t('next')} title={t('next')} onClick={() => go(titles[selected + 1].id)}>
            <span aria-hidden="true">›</span>
          </button>
          <input
            className="ex-reader-search"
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
          <button type="button" disabled={!query} onClick={() => search(false)}>
            {t('search')}
          </button>
          {hits && <span className="ex-search-count">{hits}</span>}
          {!preview && autoFollow && matches.length > 1 && <select className="ex-other-references" aria-label={t('otherReferences')} value="" onChange={e => { if (e.target.value) go(e.target.value) }}><option value="">{t('otherReferences')}</option>{matches.map(({ block }, index) => <option key={block.id} value={block.id}>{block.common?.name || t(block.content.type) + ' ' + (index + 1)}</option>)}</select>}
        </div>
      </div>
      <div className="ex-pages">
        {toc && (
          <nav>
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
                    {h.text}
                  </button>
                </div>
              ))}
          </nav>
        )}
        <div
          className="ex-document" ref={doc} onScroll={remember}
          onWheel={(e) => { if (!e.ctrlKey && e.deltaY) noteScrollIntent(e.deltaY < 0 ? -1 : 1) }}
          onTouchStart={(e) => { touchY.current = e.touches[0]?.clientY ?? null }}
          onTouchMove={(e) => {
            const y = e.touches[0]?.clientY
            if (y === undefined || touchY.current === null) return
            const dy = touchY.current - y
            touchY.current = y
            if (dy) noteScrollIntent(dy < 0 ? -1 : 1)
          }}
          onTouchEnd={() => { touchY.current = null }}
          onKeyDown={(e) => {
            if (['ArrowUp', 'PageUp', 'Home'].includes(e.key) || (e.key === ' ' && e.shiftKey))
              noteScrollIntent(-1)
            else if (['ArrowDown', 'PageDown', 'End', ' '].includes(e.key))
              noteScrollIntent(1)
          }}
        >
          <article>{tree(blocks)}</article>
        </div>
      </div>
    </section>
  )
}
