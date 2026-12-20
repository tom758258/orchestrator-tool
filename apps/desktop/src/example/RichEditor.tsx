import { useEffect, useId, useRef, useState } from 'react'
import { EditorContent, useEditor, useEditorState, type JSONContent } from '@tiptap/react'
import StarterKit from '@tiptap/starter-kit'
import { Extension, Node as TiptapNode } from '@tiptap/core'
import { TextStyle, Color, FontSize } from '@tiptap/extension-text-style'
import TextAlign from '@tiptap/extension-text-align'
import Highlight from '@tiptap/extension-highlight'
import Subscript from '@tiptap/extension-subscript'
import Superscript from '@tiptap/extension-superscript'
import Link from '@tiptap/extension-link'
import DOMPurify from 'dompurify'
import type { Font, Paragraph, Rich } from './model'
import { useText } from './bridge'
import { isClipboardMarker } from './clipboard'

export function validLink(url: string) {
  return /^https?:\/\/[^/?#]/.test(url) && !/[\s\\\p{Cc}]/u.test(url) && URL.canParse(url)
}
// Convert only concrete colors and dimensions to the wire model. CSS
// variables, relative sizes, URLs and other style values never cross it.
function hexColor(value: unknown, resolveName = true): string | undefined {
  if (typeof value !== 'string') return undefined
  const text = value.trim().toLowerCase()
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/.exec(text)?.[1]
  if (hex) return '#' + (hex.length < 5 ? [...hex].map((c) => c + c).join('') : hex)
  const rgb = /^rgba?\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})(?:\s*,\s*(\d*\.?\d+))?\s*\)$/.exec(text)
  if (rgb) {
    const channels = rgb.slice(1, 4).map(Number)
    const alpha = rgb[4] === undefined ? 1 : Number(rgb[4])
    if (channels.some((n) => n > 255) || alpha < 0 || alpha > 1) return undefined
    if (alpha !== 1) channels.push(Math.round(alpha * 255))
    return '#' + channels.map((n) => n.toString(16).padStart(2, '0')).join('')
  }
  // Resolve a simple CSS color name without inserting untrusted markup.
  if (resolveName && /^[a-z]+$/.test(text) &&
      !['inherit', 'initial', 'unset', 'revert', 'currentcolor'].includes(text)) {
    const sample = document.createElement('span')
    sample.style.color = text
    if (!sample.style.color) return undefined
    sample.hidden = true
    document.body.append(sample)
    try {
      return hexColor(getComputedStyle(sample).color, false)
    } finally {
      sample.remove()
    }
  }
}
function fontPixels(value: unknown): number | undefined {
  if (typeof value !== 'string') return undefined
  const m = /^(\d+(?:\.\d+)?|\.\d+)(px|pt)$/i.exec(value.trim())
  if (!m) return undefined
  const px = m[2].toLowerCase() === 'pt' ? Math.round(Number(m[1]) * 400 / 3) / 100 : Number(m[1])
  return px >= 0.01 && px <= 100_000 ? px : undefined
}
type PasteStyle = Font & { alignment?: string }

// The wire model contains flat lists of paragraphs. Normalize pasted
// hierarchy before parsing, preserving order, list kind and inline marks.
function flattenLists(root: HTMLElement) {
  const lists = [...root.querySelectorAll('ul,ol')].filter((list) => !list.parentElement?.closest('ul,ol'))
  for (const list of lists) {
    const output = document.createDocumentFragment()
    function append(tag: string, paragraph: HTMLElement) {
      let target = output.lastElementChild
      if (!target || target.tagName !== tag) {
        target = document.createElement(tag.toLowerCase())
        output.append(target)
      }
      const item = document.createElement('li')
      item.append(paragraph)
      target.append(item)
    }
    function visit(current: Element) {
      for (const item of [...current.children]) {
        // Some clipboard producers put the nested list beside its item.
        if (item.tagName === 'UL' || item.tagName === 'OL') {
          visit(item)
          continue
        }
        if (item.tagName !== 'LI') continue
        const alignment = (item as HTMLElement).style.textAlign
        const newParagraph = () => {
          const p = document.createElement('p')
          p.style.textAlign = alignment
          return p
        }
        let paragraph = newParagraph()
        let emitted = false
        function flush() {
          if (paragraph.textContent?.trim() || paragraph.querySelector('br')) {
            append(current.tagName, paragraph)
            emitted = true
          }
          paragraph = newParagraph()
        }
        for (const child of [...item.childNodes]) {
          if (child instanceof HTMLElement && (child.tagName === 'UL' || child.tagName === 'OL')) {
            flush()
            visit(child)
            emitted = true
          } else if (child instanceof HTMLElement && child.tagName === 'P') {
            flush()
            append(current.tagName, child)
            emitted = true
          } else {
            paragraph.append(child)
          }
        }
        flush()
        if (!emitted) append(current.tagName, paragraph)
      }
    }
    visit(list)
    list.replaceWith(output)
  }
}

export function sanitize(html: string) {
  // Template contents are inert, including image and frame requests.
  const template = document.createElement('template')
  template.innerHTML = html
  const fragment = DOMPurify.sanitize(template.content, {
    RETURN_DOM_FRAGMENT: true,
    ALLOWED_TAGS: ['span', 'b', 'strong', 'em', 'i', 's', 'del', 'u', 'p', 'ul', 'ol', 'li', 'a', 'mark', 'sub', 'sup', 'br'],
    ALLOWED_ATTR: ['href', 'style'],
    ALLOW_DATA_ATTR: false,
  })
  if (!fragment) return ''
  // DOMPurify strips active markup. Rebuild inline formatting from a
  // typed whitelist before moving the fragment into any live element.
  function visit(node: HTMLElement, inherited: PasteStyle) {
    const css = node.style
    const style: PasteStyle = { ...inherited }
    const color = hexColor(css.color)
    const size = fontPixels(css.fontSize)
    const highlight = hexColor(css.backgroundColor)
    if (color) style.color = color
    if (size !== undefined) style.font_size = size
    if (highlight) style.highlight = highlight
    if (css.fontWeight === 'bold' || /^[6-9]00$/.test(css.fontWeight)) style.bold = true
    if (css.fontStyle === 'italic' || css.fontStyle === 'oblique') style.italic = true
    const decoration = (css.textDecorationLine || css.textDecoration).split(/\s+/)
    if (decoration.includes('underline')) style.underline = true
    if (decoration.includes('line-through')) style.strike = true
    if (css.verticalAlign === 'super' || css.verticalAlign === 'sub')
      style.script = css.verticalAlign === 'super' ? 'superscript' : 'subscript'
    if (['left', 'center', 'right', 'justify'].includes(css.textAlign)) style.alignment = css.textAlign
    node.removeAttribute('style')
    if ((node.tagName === 'P' || node.tagName === 'LI') && style.alignment) node.style.textAlign = style.alignment
    if (node.tagName === 'A' && !validLink(node.getAttribute('href') ?? '')) node.removeAttribute('href')
    if (node.tagName === 'MARK' && style.highlight) {
      node.style.backgroundColor = style.highlight
      delete style.highlight
    }
    for (const child of [...node.childNodes]) {
      if (child.nodeType === Node.ELEMENT_NODE) visit(child as HTMLElement, style)
      else if (child.nodeType === Node.TEXT_NODE && child.textContent &&
               (!['UL', 'OL'].includes(node.tagName) || child.textContent.trim())) {
        let content: Node = child
        function wrap(tag: string, format?: (el: HTMLElement) => void) {
          const element = document.createElement(tag)
          format?.(element)
          content.parentNode!.replaceChild(element, content)
          element.append(content)
          content = element
        }
        if (style.color || style.font_size !== undefined) wrap('span', (el) => {
          if (style.color) el.style.color = style.color
          if (style.font_size !== undefined) el.style.fontSize = style.font_size + 'px'
        })
        if (style.highlight) wrap('mark', (el) => { el.style.backgroundColor = style.highlight! })
        if (style.bold) wrap('strong')
        if (style.italic) wrap('em')
        if (style.underline) wrap('u')
        if (style.strike) wrap('s')
        if (style.script) wrap(style.script === 'superscript' ? 'sup' : 'sub')
      }
    }
  }
  for (const node of [...fragment.children]) visit(node as HTMLElement, {})
  const root = document.createElement('div')
  root.append(fragment)
  flattenLists(root)
  return root.innerHTML
}
const flags = ['bold', 'italic', 'underline', 'strike'] as const
function paragraph(p: Paragraph): JSONContent {
  return {
    type: 'paragraph',
    attrs: { textAlign: p.alignment },
    content: p.spans.flatMap(({ text, style }) => {
      const s = style ?? {}
      const marks: NonNullable<JSONContent['marks']> = flags.filter((f) => s[f]).map((type) => ({ type }))
      if (s.script && s.script !== 'normal') marks.push({ type: s.script })
      if (s.highlight) marks.push({ type: 'highlight', attrs: { color: s.highlight } })
      if (s.color || s.font_size)
        marks.push({ type: 'textStyle', attrs: { color: s.color, fontSize: s.font_size ? s.font_size + 'px' : null } })
      if (s.link && validLink(s.link)) marks.push({ type: 'link', attrs: { href: s.link } })
      return text ? [{ type: 'text', text, marks }] : []
    }),
  }
}
export function toTip(rich: Rich): JSONContent {
  return {
    type: 'doc',
    content: rich.blocks.length
      ? rich.blocks.map((b) =>
          b.type === 'paragraph'
            ? paragraph(b.props)
            : {
                type: b.type === 'bullet-list' ? 'bulletList' : 'orderedList',
                content: b.props.items.map((p) => ({ type: 'listItem', content: [paragraph(p)] })),
              },
        )
      : [paragraph({ alignment: 'left', spans: [] })],
  }
}
function readParagraph(node: JSONContent): Paragraph {
  return {
    alignment: node.attrs?.textAlign ?? 'left',
    spans: (node.content ?? []).map((span) => {
      const style: Font = {}
      for (const { type, attrs } of span.marks ?? []) {
        for (const key of flags) if (type === key) style[key] = true
        if (type === 'superscript' || type === 'subscript') style.script = type
        if (type === 'link' && validLink(attrs?.href)) style.link = attrs?.href
        if (type === 'highlight') style.highlight = hexColor(attrs?.color) ?? '#ffed99'
        if (type === 'textStyle') {
          const color = hexColor(attrs?.color)
          const size = fontPixels(attrs?.fontSize)
          if (color) style.color = color
          if (size !== undefined) style.font_size = size
        }
      }
      return { text: span.type === 'hardBreak' ? '\n' : (span.text ?? ''), style }
    }),
  }
}
export function fromTip(doc: JSONContent): Rich {
  const blocks: Rich['blocks'] = []
  type ListKind = 'bullet-list' | 'ordered-list'
  for (const block of doc.content ?? []) {
    if (block.type === 'paragraph') {
      blocks.push({ type: 'paragraph', props: readParagraph(block) })
      continue
    }
    const list: Rich['blocks'] = []
    function collect(node: JSONContent, kind: ListKind) {
      if (node.type === 'paragraph') {
        const item = readParagraph(node)
        const previous = list.at(-1)
        if (previous && previous.type !== 'paragraph' && previous.type === kind) previous.props.items.push(item)
        else list.push({ type: kind, props: { items: [item] } })
        return
      }
      const next = node.type === 'bulletList' ? 'bullet-list' : node.type === 'orderedList' ? 'ordered-list' : kind
      node.content?.forEach((child) => collect(child, next))
    }
    collect(block, block.type === 'bulletList' ? 'bullet-list' : 'ordered-list')
    blocks.push(...list)
  }
  return { blocks }
}
export function richExtensions() {
  return [
      StarterKit.extend({
        addExtensions() {
          // Keep existing list commands but disallow blocks the wire item
          // cannot represent, including a nested list.
          return (this.parent?.() ?? []).map((extension) => {
            if (extension instanceof TiptapNode && extension.name === 'listItem') {
              return extension.extend({
                content: 'paragraph',
                addKeyboardShortcuts() {
                  return { ...this.parent?.(), Tab: () => false }
                },
              })
            }
            if (extension instanceof Extension && extension.name === 'listKeymap') {
              return extension.extend({
                addKeyboardShortcuts() {
                  return { ...this.parent?.(), Tab: () => false }
                },
              })
            }
            return extension
          })
        },
      }).configure({
        undoRedo: false,
        heading: false,
        code: false,
        codeBlock: false,
        blockquote: false,
        horizontalRule: false,
        link: false,
        trailingNode: false,
      }),
      Link.configure({ autolink: false, linkOnPaste: false, openOnClick: false, isAllowedUri: validLink }),
      TextStyle,
      Color,
      FontSize,
      TextAlign.configure({ types: ['paragraph'], defaultAlignment: 'left' }),
      Highlight.configure({ multicolor: true }),
      Subscript.extend({ excludes: 'subscript superscript' }),
      Superscript.extend({ excludes: 'superscript subscript' }),
  ]
}
function hasSanitizedText(html: string) {
  if (!html) return false
  const template = document.createElement('template')
  template.innerHTML = sanitize(html)
  return !!template.content.textContent?.trim() || !!template.content.querySelector('br')
}
export function hasPasteText(data: DataTransfer) {
  return !!data.getData('text/plain') || hasSanitizedText(data.getData('text/html'))
}
export default function RichEditor({ value, onChange }: { value: Rich; onChange: (value: Rich, separate?: boolean) => void }) {
  const formatHelp = useId()
  const t = useText()
  const [link, setLink] = useState('')
  const last = useRef(JSON.stringify(value))
  const fontPending = useRef(false)
  const fontCommit = useRef(false)
  const plainFallback = useRef(false)
  const editor = useEditor({
    extensions: richExtensions(),
    content: toTip(value),
    editorProps: {
      transformPastedHTML: sanitize,
      handleDrop: () => true,
      handlePaste: (view, event) => {
        if (plainFallback.current) return false
        const data = event.clipboardData
        if (!data) return false
        const plain = data.getData('text/plain')
        const html = data.getData('text/html')
        if (!data.files.length && !html && isClipboardMarker(plain)) return true
        // If HTML has no safe text, retain an available plain representation.
        // Use the existing ProseMirror text pipeline, not a second HTML parser.
        if (plain && html && !hasSanitizedText(html)) {
          plainFallback.current = true
          try {
            view.pasteText(plain, event)
          } finally {
            plainFallback.current = false
          }
          return true
        }
        return !!data.files.length && !hasPasteText(data)
      },
      handleClick: (_, __, event) => !!(event.target as Element)?.closest('a'),
    },
    onUpdate: ({ editor, transaction }) => {
      const rich = fromTip(editor.getJSON())
      last.current = JSON.stringify(rich)
      onChange(rich, fontCommit.current || transaction.getMeta('paste') === true)
    },
  })
  useEffect(() => {
    const json = JSON.stringify(value)
    if (!editor || json === last.current) return
    last.current = json
    editor.commands.setContent(toTip(value), { emitUpdate: false })
  }, [value, editor])
  const alignment = useEditorState({
    editor,
    selector: ({ editor: current }) => current?.state.selection.$from.parent.attrs.textAlign ?? 'left',
  })
  if (!editor) return null
  const run = () => editor.chain().focus()
  const commitFont = (input: HTMLInputElement) => {
    if (!fontPending.current) return
    fontPending.current = false
    const size = fontPixels(input.value + 'px')
    if (size === undefined) return
    // Keep the ProseMirror selection while the number field owns focus.
    // One committed value is one document-history transaction.
    fontCommit.current = true
    try {
      editor.chain().setFontSize(size + 'px').run()
    } finally {
      fontCommit.current = false
    }
  }
  return (
    <div className="ex-rich">
      <div
        className="ex-bar"
        onMouseDown={(e) => {
          if ((e.target as Element).closest('button')) e.preventDefault()
        }}
      >
        {[...flags, 'superscript', 'subscript'].map((mark, i) => (
          <button key={mark} title={t(mark)} aria-label={t(mark)} onClick={() => run().toggleMark(mark).run()}>
            {['B', 'I', 'U', 'S', 'x²', 'x₂'][i]}
          </button>
        ))}
        <input
          title={t('font_size')}
          aria-describedby={formatHelp}
          data-example-commit-on-blur
          type="number"
          min={0.01}
          max={100000}
          step="any"
          placeholder="px"
          onFocus={(e) => {
            fontPending.current = false
            const size = fontPixels(editor.getAttributes('textStyle').fontSize)
            e.currentTarget.value = size === undefined ? '' : String(size)
          }}
          onChange={() => { fontPending.current = true }}
          onBlur={(e) => commitFont(e.currentTarget)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229) return
            if (e.key === 'Enter' || e.key === 'Escape') {
              e.preventDefault()
              e.stopPropagation()
              if (e.key === 'Enter') commitFont(e.currentTarget)
              else fontPending.current = false
              editor.commands.focus()
            }
          }}
        />
        <input title={t('color')} aria-describedby={formatHelp} data-example-history type="color" onChange={(e) => run().setColor(e.target.value).run()} />
        <input
          title={t('highlight')}
          aria-describedby={formatHelp}
          data-example-history
          type="color"
          defaultValue="#ffed99"
          onChange={(e) => run().setHighlight({ color: e.target.value }).run()}
        />
        <button onClick={() => run().toggleBulletList().run()}>{t('bullet')}</button>
        <button onClick={() => run().toggleOrderedList().run()}>{t('ordered')}</button>
        <small>{t('flatLists')}</small>
        <select data-example-history aria-label={t('alignment')} aria-describedby={formatHelp} value={alignment ?? 'left'} onChange={(e) => run().setTextAlign(e.target.value).run()}>
          {['left', 'center', 'right', 'justify'].map((v) => (
            <option key={v} value={v}>
              {t(v)}
            </option>
          ))}
        </select>
        <input placeholder="https://" aria-label="URL" aria-describedby={formatHelp} value={link} onChange={(e) => setLink(e.target.value)} />
        <button
          disabled={!!link && !validLink(link)}
          onClick={() => (link ? run().setLink({ href: link }).run() : run().unsetLink().run())}
        >
          {t(link ? 'link' : 'unlink')}
        </button>
        <button onClick={() => run().unsetAllMarks().run()}>{t('clearFormat')}</button>
      </div>
      <p id={formatHelp} className="ex-field-help">{t('help.richFormatting')}</p>
      <EditorContent editor={editor} />
    </div>
  )
}
