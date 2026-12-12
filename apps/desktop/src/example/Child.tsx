import { useEffect, useState, lazy, Suspense } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { effectiveTheme, readThemePreference } from '../theme'
import { getSnapshot, useText } from './bridge'
import { unpack, type Snapshot, type Version } from './model'
import { Viewer } from './Viewer'
import './example.css'

const Editor = lazy(() => import('./Editor'))
export default function Child({ editor }: { editor: boolean }) {
  const t = useText()
  const [state, set] = useState<Snapshot>()
  const [error, fail] = useState('')
  useEffect(() => {
    let closed = false
    document.documentElement.dataset.theme = effectiveTheme(
      readThemePreference(),
      matchMedia('(prefers-color-scheme: dark)').matches,
    )
    async function refresh() {
      try {
        const next = await getSnapshot()
        if (!closed) set((s) => (s && s.version.revision >= next.version.revision ? s : next))
      } catch (e) {
        fail(String(e))
      }
    }
    const off = listen<Version>('example-update', () => void refresh(), {
      target: editor ? 'example-editor' : 'example-viewer',
    })
    void off.then(refresh)
    // A window may have been suspended while a revision was published.
    if (!editor) window.addEventListener('focus', refresh)
    return () => {
      closed = true
      window.removeEventListener('focus', refresh)
      void off.then((stop) => stop())
    }
  }, [editor])
  if (error) return <p role="alert">{error}</p>
  if (!state?.draft) return null
  return editor ? (
    <Suspense>
      <Editor initial={state} />
    </Suspense>
  ) : (
    <Viewer
      key={state.version.session}
      tools={<button onClick={() => invoke('example_close').catch((e) => fail(String(e)))}>{t('dock')}</button>}
      view={{ draft: unpack(state.draft), version: state.version }}
    />
  )
}
