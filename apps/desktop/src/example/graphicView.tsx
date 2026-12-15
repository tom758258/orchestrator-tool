import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { Draft, Version } from './model'
import {
  arrowHead,
  backgroundRect,
  matrixText,
  wrapGraphicText,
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
  const { url } = useAssetUrl(file?.token, version, asset)
  if (!url) return null
  return <image href={url} x={x} y={y} width={width} height={height} preserveAspectRatio="none" />
}

function Background({ props, draft, version }: { props: GraphicCanvasProps; draft: Draft; version: Version }) {
  const background = props.background
  const file = background ? draft.files[background.asset] : undefined
  const { url } = useAssetUrl(file?.token, version, background?.asset)
  const [natural, setNatural] = useState<{ width: number; height: number }>()
  useEffect(() => {
    setNatural(undefined)
    if (!url) return
    let closed = false
    const image = new Image()
    image.onload = () => {
      if (!closed) setNatural({ width: image.naturalWidth, height: image.naturalHeight })
    }
    image.src = url
    return () => {
      closed = true
      image.onload = null
    }
  }, [url])
  if (!background || !url) return null
  const rect = backgroundRect(props.width, props.height, natural?.width ?? 0, natural?.height ?? 0, background.fit)
  return (
    <image href={url} x={rect.x} y={rect.y} width={rect.width} height={rect.height} preserveAspectRatio="none" />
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
    case 'text': {
      const { text, width, font_size, color, alignment, bold, italic } = shape.props
      const anchor = alignment === 'center' ? 'middle' : alignment === 'right' ? 'end' : 'start'
      const x = alignment === 'center' ? width / 2 : alignment === 'right' ? width : 0
      // Wrap to the stored width like the editor's text box. Justify
      // stretches every wrapped line except the last line of a paragraph
      // to the full width by distributing the extra space between glyphs.
      const lines = text
        .split('\n')
        .flatMap((paragraph) =>
          wrapGraphicText(paragraph, width, font_size).map((line, i, wrapped) => ({
            line,
            justify: alignment === 'justify' && i < wrapped.length - 1 && line.trim().length > 1,
          })),
        )
      return (
        <text
          {...common}
          x={x}
          y={font_size}
          fontSize={font_size}
          fill={color}
          textAnchor={anchor}
          fontWeight={bold ? 'bold' : undefined}
          fontStyle={italic ? 'italic' : undefined}
          style={{ whiteSpace: 'pre-wrap' }}
        >
          {lines.map(({ line, justify }, i) => (
            <tspan
              key={i}
              x={justify ? 0 : x}
              dy={i ? font_size * 1.2 : 0}
              textLength={justify ? width : undefined}
              lengthAdjust={justify ? 'spacing' : undefined}
            >
              {line}
            </tspan>
          ))}
        </text>
      )
    }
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
      style={{ aspectRatio: `${props.width} / ${props.height}` }}
      role="img"
      aria-label={label}
    >
      <Background props={props} draft={draft} version={version} />
      {props.objects.map((object) => (
        <ShapeView key={object.id} object={object} draft={draft} version={version} />
      ))}
    </svg>
  )
}
