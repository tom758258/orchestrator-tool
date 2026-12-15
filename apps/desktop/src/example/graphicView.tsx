import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { Draft, Version } from './model'
import { useText } from './bridge'
import { graphicTextLayout, type GraphicTextLayout } from './graphicText'
import {
  arrowHead,
  backgroundRect,
  matrixText,
  type GraphicTextProps,
  type GraphicCanvasProps,
  type GraphicObject,
} from './graphic'

// Controlled PNG preview bytes for one package asset. The same asset can be
// referenced by the background and several image objects, so URLs are shared
// per token/key/version and revoked as soon as the last user leaves or the
// token/version is superseded, never accumulated until the editor unmounts.
// A reply that arrives after the last user left is revoked on arrival.
const cache = new Map<string, { promise: Promise<string>; users: number; url?: string }>()
export function useAssetUrl(token: number | undefined, version: Version, key: string | undefined) {
  const [url, setUrl] = useState('')
  const [error, setError] = useState('')
  useEffect(() => {
    setUrl('')
    setError('')
    if (token === undefined || !key) return
    const id = `${version.session}:${version.revision}:${token}:${key}`
    let entry = cache.get(id)
    if (!entry) {
      const created: { promise: Promise<string>; users: number; url?: string } = {
        users: 0,
        promise: invoke<ArrayBuffer>('example_image', { token, version, key }).then((bytes) => {
          created.url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
          return created.url
        }),
      }
      entry = created
      cache.set(id, entry)
    }
    entry.users++
    let closed = false
    entry.promise
      .then((value) => {
        if (!closed) setUrl(value)
      })
      .catch((e) => {
        if (!closed) setError(String(e))
      })
    return () => {
      closed = true
      entry!.users--
      if (entry!.users <= 0) {
        if (cache.get(id) === entry) cache.delete(id)
        if (entry!.url) URL.revokeObjectURL(entry!.url)
        else void entry!.promise.then((value) => URL.revokeObjectURL(value)).catch(() => {})
      }
    }
  }, [token, key, version.session, version.revision])
  return { url, error }
}

function GraphicImageError({ asset, x, y, height }: { asset: string; x: number; y: number; height: number }) {
  const t = useText()
  const size = Math.min(16, height)
  return (
    <text role="alert" data-example-search-exclude x={x} y={y + size} fontSize={size} fill="#b91c1c">
      {t('graphicImageRenderError')}: {asset}
    </text>
  )
}

function GraphicImage({
  asset,
  draft,
  version,
  x,
  y,
  width,
  height,
}: {
  asset: string
  draft: Draft
  version: Version
  x: number
  y: number
  width: number
  height: number
}) {
  const file = draft.files[asset]
  const { url, error } = useAssetUrl(file?.token, version, asset)
  const [failedUrl, setFailedUrl] = useState('')
  if (!file || error || (url && failedUrl === url))
    return <GraphicImageError asset={asset} x={x} y={y} height={height} />
  if (!url) return null
  return <image href={url} x={x} y={y} width={width} height={height} preserveAspectRatio="none"
    onError={() => setFailedUrl(url)} />
}

function Background({ props, draft, version }: { props: GraphicCanvasProps; draft: Draft; version: Version }) {
  const background = props.background
  const file = background ? draft.files[background.asset] : undefined
  const { url, error } = useAssetUrl(file?.token, version, background?.asset)
  const [natural, setNatural] = useState<{ width: number; height: number }>()
  const [failedUrl, setFailedUrl] = useState('')
  useEffect(() => {
    setNatural(undefined)
    if (!url) return
    let closed = false
    const image = new Image()
    image.onload = () => {
      if (!closed) setNatural({ width: image.naturalWidth, height: image.naturalHeight })
    }
    image.onerror = () => {
      if (!closed) setFailedUrl(url)
    }
    image.src = url
    return () => {
      closed = true
      image.onload = null
      image.onerror = null
    }
  }, [url])
  if (!background) return null
  if (!file || error || (url && failedUrl === url))
    return <GraphicImageError asset={background.asset} x={0} y={0} height={props.height} />
  if (!url) return null
  const rect = backgroundRect(props.width, props.height, natural?.width ?? 0, natural?.height ?? 0, background.fit)
  return (
    <image href={url} x={rect.x} y={rect.y} width={rect.width} height={rect.height} preserveAspectRatio="none"
      onError={() => setFailedUrl(url)} />
  )
}

// Load the existing browser-only Fabric chunk only for graphic text. The
// model's original string remains the searchable text, while the visible
// spans come from the same measured textbox used for editing.
function GraphicTextView({ object, props }: { object: GraphicObject; props: GraphicTextProps }) {
  const t = useText()
  const key = JSON.stringify(props)
  const [result, setResult] = useState<{ key: string; layout?: GraphicTextLayout }>()
  useEffect(() => {
    let closed = false
    void import('fabric').then((fabric) => {
      const layout = graphicTextLayout(fabric, props)
      if (!closed) setResult({ key, layout })
    }).catch(() => {
      if (!closed) setResult({ key })
    })
    return () => { closed = true }
    // The serialized props identify exactly the text being rendered.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key])
  const current = result?.key === key ? result : undefined
  const layout = current?.layout
  return (
    <g transform={matrixText(object.transform)} opacity={object.opacity}>
      <title>{props.text}</title>
      {layout ? (
        <text
          data-example-search-exclude
          transform={`translate(${layout.width / 2} ${layout.height / 2})`}
          fontFamily={layout.fontFamily}
          fontSize={props.font_size}
          fontWeight={props.bold ? 'bold' : 'normal'}
          fontStyle={props.italic ? 'italic' : 'normal'}
          fill={props.color}
          xmlSpace="preserve"
          style={{ whiteSpace: 'pre' }}
        >
          {layout.spans.map((span, i) => (
            <tspan key={i} x={span.x} y={span.y}>{span.text}</tspan>
          ))}
        </text>
      ) : current ? (
        <text role="alert" data-example-search-exclude x={0} y={props.font_size} fontSize={props.font_size}>
          {t('graphicTextRenderError')}
        </text>
      ) : null}
    </g>
  )
}

function ShapeView({ object, draft, version }: { object: GraphicObject; draft: Draft; version: Version }) {
  if (!object.visible) return null
  const shape = object.shape
  const common = { transform: matrixText(object.transform), opacity: object.opacity }
  switch (shape.type) {
    case 'group':
      // Group opacity composites the whole group, matching the editor;
      // it is not multiplied into each child.
      return (
        <g {...common}>
          {shape.props.children.map((child) => (
            <ShapeView key={child.id} object={child} draft={draft} version={version} />
          ))}
        </g>
      )
    case 'rectangle':
      return (
        <rect
          {...common}
          x={0}
          y={0}
          width={shape.props.width}
          height={shape.props.height}
          rx={shape.props.radius}
          fill={shape.props.paint.fill ?? 'none'}
          stroke={shape.props.paint.stroke?.color ?? 'none'}
          strokeWidth={shape.props.paint.stroke?.width}
        />
      )
    case 'ellipse':
      return (
        <ellipse
          {...common}
          cx={shape.props.width / 2}
          cy={shape.props.height / 2}
          rx={shape.props.width / 2}
          ry={shape.props.height / 2}
          fill={shape.props.paint.fill ?? 'none'}
          stroke={shape.props.paint.stroke?.color ?? 'none'}
          strokeWidth={shape.props.paint.stroke?.width}
        />
      )
    case 'line':
      return (
        <line
          {...common}
          x1={shape.props.start.x}
          y1={shape.props.start.y}
          x2={shape.props.end.x}
          y2={shape.props.end.y}
          stroke={shape.props.stroke.color}
          strokeWidth={shape.props.stroke.width}
          strokeLinecap="round"
        />
      )
    case 'arrow': {
      const [a, b] = arrowHead(shape.props.start, shape.props.end, shape.props.head_size)
      const { start, end } = shape.props
      return (
        <path
          {...common}
          d={`M ${start.x} ${start.y} L ${end.x} ${end.y} M ${a.x} ${a.y} L ${end.x} ${end.y} L ${b.x} ${b.y}`}
          fill="none"
          stroke={shape.props.stroke.color}
          strokeWidth={shape.props.stroke.width}
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      )
    }
    case 'freehand':
      return (
        <polyline
          {...common}
          points={shape.props.points.map((p) => `${p.x},${p.y}`).join(' ')}
          fill="none"
          stroke={shape.props.stroke.color}
          strokeWidth={shape.props.stroke.width}
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      )
    case 'image':
      return (
        <g {...common}>
          <GraphicImage
            asset={shape.props.asset}
            draft={draft}
            version={version}
            x={0}
            y={0}
            width={shape.props.width}
            height={shape.props.height}
          />
        </g>
      )
    case 'text':
      return <GraphicTextView object={object} props={shape.props} />
  }
}

// Read-only presentation shared by Editor Preview and the Docked/Undocked
// Viewer. Fixed logical viewBox; display size never changes stored geometry.
export function GraphicView({
  props,
  draft,
  version,
  label,
}: {
  props: GraphicCanvasProps
  draft: Draft
  version: Version
  label: string
}) {
  return (
    <svg
      className="ex-graphic-view"
      viewBox={`0 0 ${props.width} ${props.height}`}
      // Keep tall legal canvases from expanding the document by millions of
      // CSS pixels. The extra 2px accounts for the existing border-box border.
      // This is presentation only; the viewBox is unchanged.
      style={{ aspectRatio: `${props.width} / ${props.height}`,
        maxWidth: Math.max(1, 4096 * props.width / props.height) + 2 }}
      role="img"
      aria-label={label}
    >
      {/* The outer viewport may be rounded or letterboxed at extreme
          ratios; clip the scene to its logical bounds in either case. */}
      <svg width={props.width} height={props.height} overflow="hidden">
        <Background props={props} draft={draft} version={version} />
        {props.objects.map((object) => (
          <ShapeView key={object.id} object={object} draft={draft} version={version} />
        ))}
      </svg>
    </svg>
  )
}
