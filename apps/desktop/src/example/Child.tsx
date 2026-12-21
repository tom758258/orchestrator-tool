import { useEffect, useRef, useState, lazy, Suspense } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { effectiveTheme, isThemePreference, readThemePreference, THEME_STORAGE_KEY, type ThemePreference } from '../theme'
import { getSnapshot, useText } from './bridge'
import { unpack, type Snapshot, type Version, type FollowRequest } from './model'
import { Viewer } from './Viewer'
import './example.css'

const Editor = lazy(() => import('./Editor'))
export default function Child({ editor }: { editor: boolean }) {
  const t = useText()
  const label = editor ? 'example-editor' : 'example-viewer'
  const [state, set] = useState<Snapshot>()
  const [follow, setFollow] = useState<FollowRequest | null>(null)
  const [snapshotError, setSnapshotError] = useState('')
  const [dockError, setDockError] = useState('')
  const retry = useRef<() => void>(() => {})
  const latestRevision = useRef(-1)

  useEffect(() => {
    let closed = false
    let preference = readThemePreference()
    let received = false
    let media: MediaQueryList | undefined
    try { media = window.matchMedia('(prefers-color-scheme: dark)') } catch { /* Default to light. */ }
    const paint = () => {
      document.documentElement.dataset.theme = effectiveTheme(preference, media?.matches ?? false)
    }
    const update = (value: unknown) => {
      if (closed || !isThemePreference(value)) return
      received = true
      preference = value
      paint()
    }
    const storage = (event: StorageEvent) => {
      if (event.key === THEME_STORAGE_KEY) update(event.newValue)
    }
    paint()
    media?.addEventListener('change', paint)
    window.addEventListener('storage', storage)
    const off = listen<ThemePreference>('example-theme', ({ payload }) => update(payload), { target: label })
    void off.then(() => {
      if (!closed && !received) update(readThemePreference())
    }).catch((error) => console.warn('Could not sync Example appearance:', error))
    return () => {
      closed = true
      media?.removeEventListener('change', paint)
      window.removeEventListener('storage', storage)
      void off.then((stop) => stop()).catch(() => {})
    }
  }, [label])

  useEffect(() => {
    let closed = false
    let connecting = false
    let stop: (() => void) | undefined
    let stopReferences: (() => void) | undefined
    let stopFollow: (() => void) | undefined
    let attempt = 0
    async function refresh() {
      const request = ++attempt
      try {
        const next = await getSnapshot()
        if (closed || next.version.revision < latestRevision.current) return
        latestRevision.current = next.version.revision
        set(old => !old || next.version.revision > old.version.revision ||
          (next.version.revision === old.version.revision && (next.reference_sequence ?? 0) >= (old.reference_sequence ?? 0)) ? next : old)
        if (request === attempt) setSnapshotError('')
      } catch (e) {
        if (!closed && request === attempt) setSnapshotError(String(e))
      }
    }
    async function connect() {
      if (closed) return
      if (stop) return refresh()
      if (connecting) return
      connecting = true
      try {
        const unlisten = await listen<Version>('example-update', () => void refresh(), { target: label })
        if (closed) {
          unlisten()
          return
        }
        stop = unlisten
        if (!editor) {
          stopReferences = await listen<Version>('example-references', () => void refresh(), { target: label })
          if (closed) { stopReferences(); return }
          stopFollow = await listen<FollowRequest>('example-follow', ({ payload }) => { if (!closed) setFollow(old => !old || payload.sequence > old.sequence ? payload : old) }, { target: label })
          if (closed) { stopFollow(); return }
        }
        await refresh()
      } catch (e) {
        stop?.()
        stopReferences?.()
        stopFollow?.()
        stop = stopReferences = stopFollow = undefined
        if (!closed) setSnapshotError(String(e))
      } finally {
        connecting = false
      }
    }
    retry.current = () => void connect()
    void connect()
    // A reader may have been suspended while a revision was published.
    if (!editor) window.addEventListener('focus', connect)
    return () => {
      closed = true
      window.removeEventListener('focus', connect)
      stop?.()
      stopReferences?.()
      stopFollow?.()
    }
  }, [editor, label])

  async function dock() {
    setDockError('')
    try {
      await invoke('example_close')
    } catch (e) {
      setDockError(String(e))
    }
  }

  return (
    <div className="ex-child">
      {snapshotError && (
        <div className="ex-bar" role="alert">
          <span>{snapshotError}</span>
          <button onClick={() => retry.current()}>{t('retry')}</button>
        </div>
      )}
      {dockError && <div role="alert">{dockError}</div>}
      {state?.draft && (editor ? (
        <Suspense>
          <Editor initial={state} />
        </Suspense>
      ) : (
        <Viewer
          key={state.version.session}
          readingId={state.reading_id}
          tools={<button type="button" onClick={() => void dock()}>{t('dock')}</button>}
          view={{ draft: unpack(state.draft), version: state.version, references: state.reference_view, locate: target => {
            void invoke('example_locate', { version: state.version, target }).catch(e => setDockError(String(e)))
          } }}
          follow={follow}
        />
      ))}
    </div>
  )
}
