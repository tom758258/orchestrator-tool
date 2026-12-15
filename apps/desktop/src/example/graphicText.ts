import type * as Fabric from 'fabric'
import type { Bounds, GraphicTextProps } from './graphic'

// The editor and read-only renderer construct the same Fabric textbox, so
// wrapping, font metrics, alignment and style all follow one implementation.
export function createGraphicTextbox(fabric: typeof Fabric, props: GraphicTextProps): Fabric.Textbox {
  return new fabric.Textbox(props.text, {
    width: props.width,
    fontSize: props.font_size,
    fill: props.color,
    textAlign: (['left', 'center', 'right', 'justify'].includes(props.alignment) ? props.alignment : 'left') as 'left' | 'center' | 'right' | 'justify',
    fontWeight: props.bold ? 'bold' : 'normal',
    fontStyle: props.italic ? 'italic' : 'normal',
  })
}

export function graphicTextboxBounds(box: Fabric.Textbox): Bounds {
  return { x: 0, y: 0, width: box.width, height: box.height }
}

export type GraphicTextLayout = {
  width: number
  height: number
  fontFamily: string
  spans: { x: number; y: number; text: string }[]
}

// Fabric's public SVG exporter provides the exact wrapped text and glyph
// positions used by the textbox. Extract only finite positions and plain
// text from its generated spans; never insert arbitrary SVG or HTML.
export function graphicTextLayout(fabric: typeof Fabric, props: GraphicTextProps): GraphicTextLayout {
  const box = createGraphicTextbox(fabric, props)
  // XML 1.0 cannot represent certain control characters or lone
  // surrogates. Omit only those from the generated presentation markup;
  // keep the original model string, measurement and searchable title.
  const svg = box.toSVG().replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F\uD800-\uDFFF\uFFFE\uFFFF]/gu, '')
  const doc = new DOMParser().parseFromString(svg, 'image/svg+xml')
  const text = doc.querySelector('text')
  if (!text || doc.querySelector('parsererror')) throw Error('Invalid graphic text layout')
  const spans = Array.from(text.querySelectorAll('tspan'), (span) => {
    const x = span.getAttribute('x')
    const y = span.getAttribute('y')
    if (x === null || y === null || !Number.isFinite(Number(x)) || !Number.isFinite(Number(y)))
      throw Error('Invalid graphic text position')
    return { x: Number(x), y: Number(y), text: span.textContent ?? '' }
  })
  return { width: box.width, height: box.height, fontFamily: box.fontFamily, spans }
}
