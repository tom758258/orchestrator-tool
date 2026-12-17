import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { useI18n } from '../i18n/I18nProvider'
import { useText } from './bridge'
import type { Manifest } from './model'

export type ExampleSource =
  | { kind: 'file'; path: string }
  | { kind: 'built-in'; id: string; language: string }

type Folder = { path: string; name: string }
type LibraryManifest = Manifest & { required_tools: string[] }
type Entry = { key: string; source: ExampleSource; manifest: LibraryManifest }
type Scan = {
  entries: { path: string; manifest: LibraryManifest }[]
  warnings: string[]
  warning_count: number
  limited: boolean
  cancelled: boolean
}

const folderKey = 'orchestrator.example-library.folders'
const sourceName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path
const cancelScan = (request: string) => invoke('example_library_cancel', { request })

function storedFolders(): Folder[] {
  try {
    const data: unknown = JSON.parse(localStorage.getItem(folderKey) ?? '[]')
    return Array.isArray(data) ? data.filter((item): item is Folder =>
      !!item && typeof item.name === 'string' && typeof item.path === 'string') : []
  } catch {
    return []
  }
}

function unique(values: string[]) {
  return [...new Set(values.filter(Boolean))].sort((a, b) => a.localeCompare(b))
}

function filterLibrary(entries: readonly Entry[], search: string, tool: string, category: string, level: string) {
  const terms = search.toLocaleLowerCase().trim().split(/\s+/)
  return entries.filter(({ manifest: m }) =>
    (!tool || m.required_tools.includes(tool)) &&
    (!category || m.category === category) &&
    (!level || m.difficulty === level) &&
    terms.every(term => [m.title, m.description, m.category, ...m.tags, ...m.required_tools]
      .some(field => field.toLocaleLowerCase().includes(term))))
}

type Props = { close: () => void; openFile: () => void; useSource: (source: ExampleSource, templateOnly: boolean) => void }
export function Library({ close, openFile, useSource }: Props) {
  const t = useText()
  const { locale } = useI18n()
  const dialog = useRef<HTMLDialogElement>(null)
  const pending = useRef<string | null>(null)
  const [folders, setFolders] = useState(storedFolders)
  const [source, setSource] = useState('')
  const [edition, setEdition] = useState<string>(locale)
  const [entries, setEntries] = useState<Entry[]>([])
  const [selected, setSelected] = useState('')
  const [refresh, setRefresh] = useState(0)
  const [scanning, setScanning] = useState(false)
  const [scan, setScan] = useState<Scan | null>(null)
  const [error, setError] = useState('')
  const [query, setQuery] = useState('')
  const [tool, setTool] = useState('')
  const [category, setCategory] = useState('')
  const [level, setLevel] = useState('')
  const [rename, setRename] = useState<string | null>(null)
  const folder = folders.find(item => item.path === source)

  useEffect(() => {
    const element = dialog.current!
    element.showModal()
    return () => element.close()
  }, [])

  useEffect(() => {
    let ignore = false
    setEntries([])
    setScan(null)
    setError('')
    setScanning(true)
    const request = source ? crypto.randomUUID() : null
    pending.current = request
    const load = async () => {
      try {
        if (request) {
          const found = await invoke<Scan>('example_library_scan', { path: source, request })
          if (ignore) return
          setScan(found)
          setEntries(found.entries.map(({ path, manifest }) => ({ key: path, source: { kind: 'file', path }, manifest })))
        } else {
          const found = await invoke<LibraryManifest[]>('example_built_ins')
          if (ignore) return
          setEntries(found.filter(m => m.language === edition).map(manifest => ({
            key: manifest.id, source: { kind: 'built-in', id: manifest.id, language: manifest.language }, manifest,
          })))
        }
      } catch (problem) {
        if (!ignore) setError(String(problem))
      } finally {
        if (!ignore) {
          pending.current = null
          setScanning(false)
        }
      }
    }
    void load()
    return () => {
      ignore = true
      if (request && pending.current === request) void cancelScan(request).catch(() => {})
    }
  }, [source, edition, refresh])

  function saveFolders(next: Folder[]) {
    setFolders(next)
    try {
      localStorage.setItem(folderKey, JSON.stringify(next))
    } catch (problem) {
      setError(String(problem))
    }
  }

  function selectSource(path: string) {
    setSource(path)
    setSelected('')
    setTool('')
    setCategory('')
    setLevel('')
    setRename(null)
  }

  async function addFolder() {
    const picked = await open({ directory: true, multiple: false })
    if (!picked) return
    const path = await invoke<string>('example_library_folder', { path: picked })
    const existing = folders.find(folder => folder.path === path)
    if (!existing) saveFolders([...folders, { name: sourceName(path), path }])
    selectSource(path)
  }

  function report(task: Promise<unknown>) {
    void task.catch(problem => setError(String(problem)))
  }

  const displayed = filterLibrary(entries, query, tool, category, level)
  const selectedEntry = displayed.find(entry => entry.key === selected)
  const filters = [
    { label: 'libraryTool', all: 'libraryAllTools', value: tool, change: setTool, options: unique(entries.flatMap(({ manifest }) => manifest.required_tools)), localize: false },
    { label: 'libraryCategory', all: 'libraryAllCategories', value: category, change: setCategory, options: unique(entries.map(({ manifest }) => manifest.category)), localize: false },
    { label: 'difficulty', all: 'libraryAllLevels', value: level, change: setLevel, options: unique(entries.map(({ manifest }) => manifest.difficulty)), localize: true },
  ]
  return (
    <dialog ref={dialog} className="chart-settings-dialog ex-library" aria-labelledby="example-library-title"
      onCancel={event => { event.preventDefault(); close() }}>
      <header className="ex-library-bar">
        <h2 id="example-library-title">{t('library')}</h2>
        <button onClick={openFile}>{t('libraryOpenFile')}</button>
        <button onClick={close}>{t('close')}</button>
      </header>
      <div className="ex-library-body">
        <aside>
          <h3>{t('librarySources')}</h3>
          <button aria-pressed={!source} onClick={() => selectSource('')}>{t('libraryBuiltIn')}</button>
          {folders.map(item => <button key={item.path} aria-pressed={source === item.path} title={item.path}
            onClick={() => selectSource(item.path)}>{item.name}</button>)}
          <button onClick={() => report(addFolder())}>{t('libraryAddFolder')}</button>
          {folder && <>
            <button onClick={() => setRename(folder.name)}>{t('libraryRename')}</button>
            <button onClick={() => report(invoke('example_library_open_folder', { path: folder.path }))}>{t('libraryOpenFolder')}</button>
            <button onClick={() => { saveFolders(folders.filter(item => item !== folder)); selectSource('') }}>{t('libraryRemoveFolder')}</button>
            {rename !== null && <form onSubmit={event => {
              event.preventDefault()
              if (!rename.trim()) return
              saveFolders(folders.map(item => item === folder ? { ...item, name: rename.trim() } : item))
              setRename(null)
            }}>
              <label>{t('libraryName')} <input value={rename} onChange={event => setRename(event.target.value)} required maxLength={120} /></label>
              <button type="submit">{t('apply')}</button>
              <button type="button" onClick={() => setRename(null)}>{t('cancel')}</button>
            </form>}
          </>}
        </aside>
        <section>
          <div className="ex-library-bar">
            <label>{t('librarySearch')} <input value={query} onChange={event => setQuery(event.target.value)} /></label>
            {!source && <label>{t('language')} <select value={edition} onChange={event => { setSelected(''); setEdition(event.target.value); setCategory('') }}>
              <option value="en">English</option><option value="zh-TW">繁體中文</option>
            </select></label>}
            <button disabled={scanning} onClick={() => setRefresh(value => value + 1)}>{t('libraryRefresh')}</button>
            {scanning && source && <button onClick={() => { if (pending.current) report(cancelScan(pending.current)) }}>{t('libraryCancelScan')}</button>}
          </div>
          <div className="ex-library-bar">
            {filters.map(filter => <label key={filter.label}>{t(filter.label)} <select value={filter.value}
              onChange={event => filter.change(event.target.value)}>
              <option value="">{t(filter.all)}</option>
              {filter.options.map(value => <option key={value} value={value}>{filter.localize ? t(value) : value}</option>)}
            </select></label>)}
          </div>
          {scanning && <p role="status">{t('libraryScanning')}</p>}
          {scan?.cancelled && <p role="status">{t('libraryScanCancelled')}</p>}
          {scan?.limited && <p role="status">{t('libraryLimited')}</p>}
          {!!scan?.warning_count && <details><summary>{t('warnings')} ({scan.warning_count})</summary>
            <ul>{scan.warnings.map((warning, i) => <li key={i}>{warning}</li>)}</ul>
          </details>}
          {error && <p role="alert">{error}</p>}
          <div className="ex-library-results" aria-label={t('libraryResults')}>
            {!scanning && displayed.length === 0 && <p>{t('libraryEmpty')}</p>}
            {displayed.map(entry => <button key={entry.key} onClick={() => setSelected(entry.key)}
              aria-pressed={selected === entry.key} title={entry.source.kind === 'file' ? entry.source.path : undefined}>
              <strong>{entry.manifest.title}</strong>
              <span>{[...entry.manifest.required_tools, entry.manifest.category, t(entry.manifest.difficulty)].filter(Boolean).join(' · ')}</span>
              {entry.manifest.description && <span>{entry.manifest.description}</span>}
              {entry.source.kind === 'file' && <small>{entry.source.path}</small>}
            </button>)}
          </div>
          <p className="ex-library-note">{t(source ? 'libraryMetadataOnly' : 'libraryReadOnly')}</p>
        </section>
      </div>
      <footer className="ex-library-bar">
        <button disabled={scanning || !selectedEntry} onClick={() => selectedEntry && useSource(selectedEntry.source, true)}>{t('libraryLoadTemplate')}</button>
        <button disabled={scanning || !selectedEntry} onClick={() => selectedEntry && useSource(selectedEntry.source, false)}>{t('libraryOpenExample')}</button>
      </footer>
    </dialog>
  )
}
