import { useEffect, useRef, useState } from 'react'
import { EditorContent, useEditor, type JSONContent } from '@tiptap/react'
import StarterKit from '@tiptap/starter-kit'
import { TextStyle, Color, FontSize } from '@tiptap/extension-text-style'
import TextAlign from '@tiptap/extension-text-align'
import Highlight from '@tiptap/extension-highlight'
import Subscript from '@tiptap/extension-subscript'
import Superscript from '@tiptap/extension-superscript'
import Link from '@tiptap/extension-link'
import DOMPurify from 'dompurify'
import type { Font, Paragraph, Rich } from './model'
import { useText } from './bridge'

export function validLink(url: string) {
  return /^https?:\/\/[^/?#]/.test(url) && !/[\s\\\p{Cc}]/u.test(url) && URL.canParse(url)
}
export function sanitize(html: string) {
  // Template contents are inert, including image and frame requests.
  const template = document.createElement('template')
  template.innerHTML = html
  const fragment = DOMPurify.sanitize(template.content, {
    RETURN_DOM_FRAGMENT: true,
    ALLOWED_TAGS: ['b', 'strong', 'em', 'i', 's', 'del', 'u', 'p', 'ul', 'ol', 'li', 'a', 'mark', 'sub', 'sup', 'br'],
    ALLOWED_ATTR: ['href'],
    ALLOW_DATA_ATTR: false,
  })
  if (!fragment) return ''
  for (const link of fragment.querySelectorAll('a'))
    if (!validLink(link.getAttribute('href') ?? '')) link.removeAttribute('href')
  const root = document.createElement('div')
  root.append(fragment)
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
        if (type === 'highlight') style.highlight = attrs?.color ?? '#ffed99'
        if (type === 'textStyle') {
          if (attrs?.color) style.color = attrs.color
          if (attrs?.fontSize) style.font_size = parseFloat(attrs.fontSize)
        }
      }
      return { text: span.type === 'hardBreak' ? '\n' : (span.text ?? ''), style }
    }),
  }
}
export function fromTip(doc: JSONContent): Rich {
  return {
    blocks: (doc.content ?? []).map((block) => {
      if (block.type === 'paragraph') return { type: 'paragraph', props: readParagraph(block) }
      const items: Paragraph[] = []
      function collect(node: JSONContent) {
        if (node.type === 'paragraph') items.push(readParagraph(node))
        else node.content?.forEach(collect)
      }
      collect(block)
      return { type: block.type === 'bulletList' ? 'bullet-list' : 'ordered-list', props: { items } }
    }),
  }
}
export default function RichEditor({ value, onChange }: { value: Rich; onChange: (value: Rich) => void }) {
  const t = useText()
  const [link, setLink] = useState('')
  const last = useRef(JSON.stringify(value))
  const editor = useEditor({
    extensions: [
      StarterKit.configure({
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
      Subscript,
      Superscript,
    ],
    content: toTip(value),
    editorProps: {
      transformPastedHTML: sanitize,
      handleDrop: () => true,
      handlePaste: (_, event) => !!event.clipboardData?.files.length,
      handleClick: (_, __, event) => !!(event.target as Element)?.closest('a'),
    },
    onUpdate: ({ editor }) => {
      const rich = fromTip(editor.getJSON())
      last.current = JSON.stringify(rich)
      onChange(rich)
    },
  })
  useEffect(() => {
    const json = JSON.stringify(value)
    if (!editor || json === last.current) return
    last.current = json
    editor.commands.setContent(toTip(value), { emitUpdate: false })
  }, [value, editor])
  if (!editor) return null
  const run = () => editor.chain().focus()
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
          type="number"
          min={1}
          placeholder="px"
          onChange={(e) => {
            if (+e.target.value > 0)
              run()
                .setFontSize(e.target.value + 'px')
                .run()
          }}
        />
        <input title={t('color')} type="color" onChange={(e) => run().setColor(e.target.value).run()} />
        <input
          title={t('highlight')}
          type="color"
          defaultValue="#ffed99"
          onChange={(e) => run().setHighlight({ color: e.target.value }).run()}
        />
        <button onClick={() => run().toggleBulletList().run()}>{t('bullet')}</button>
        <button onClick={() => run().toggleOrderedList().run()}>{t('ordered')}</button>
        <select aria-label={t('alignment')} onChange={(e) => run().setTextAlign(e.target.value).run()}>
          {['left', 'center', 'right', 'justify'].map((v) => (
            <option key={v} value={v}>
              {t(v)}
            </option>
          ))}
        </select>
        <input placeholder="https://" aria-label="URL" value={link} onChange={(e) => setLink(e.target.value)} />
        <button
          disabled={!!link && !validLink(link)}
          onClick={() => (link ? run().setLink({ href: link }).run() : run().unsetLink().run())}
        >
          {t(link ? 'link' : 'unlink')}
        </button>
        <button onClick={() => run().unsetAllMarks().run()}>{t('clearFormat')}</button>
      </div>
      <EditorContent editor={editor} />
    </div>
  )
}
