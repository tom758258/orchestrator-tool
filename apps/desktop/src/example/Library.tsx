import { useEffect, useRef, useState, type ReactNode } from 'react'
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
type Entry = { key: string; source: ExampleSource; manifest: LibraryManifest; folder?: string }
type ScanSummary = {
  warnings: string[]
  warning_count: number
  skipped_links: number
  limited: boolean
  cancelled: boolean
}
type Scan = ScanSummary & { entries: { path: string; manifest: LibraryManifest }[] }
type ScanTask = { request: string | null; cancelled: boolean }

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

export type CurrentExample = { title: string; dirty: boolean; viewer: 'dock' | 'float' | 'hidden' }
type Props = {
  close: () => void
  busy: boolean
  feedback?: ReactNode
  openFile: () => void
  useSource: (source: ExampleSource, templateOnly: boolean) => void
  // The in-use Example (A) and its actions are independent of the entry
  // selected in the list below (B); selecting B never retargets them.
  current: CurrentExample | null
  createEditDisabled: boolean
  saveDisabled: boolean
  exportDisabled: boolean
  continueDisabled: boolean
  replacementDisabled: boolean
  onCreateEdit: () => void
  onSave: () => void
  onExport: () => void
  onContinue: () => void
  onCloseExample: () => void
}
export function Library({ close, busy, feedback, openFile, useSource, current, createEditDisabled, saveDisabled,
  exportDisabled, continueDisabled, replacementDisabled, onCreateEdit, onSave, onExport, onContinue, onCloseExample }: Props) {
  const t = useText()
  const { locale, t: translate } = useI18n()
  const dialog = useRef<HTMLDialogElement>(null)
  const createButton = useRef<HTMLButtonElement>(null)
  // Closing the in-use Example keeps the library open but removes the
  // Close Example button that had focus; move focus to the create action
  // that replaces it in the same section once the transaction unlocks.
  const hadCurrent = useRef(!!current)
  const pendingCloseFocus = useRef(false)
  useEffect(() => {
    if (hadCurrent.current && !current) pendingCloseFocus.current = true
    hadCurrent.current = !!current
  }, [current])
  useEffect(() => {
    if (!pendingCloseFocus.current || busy || current || createEditDisabled) return
    if (createButton.current && !createButton.current.disabled) {
      createButton.current.focus({ preventScroll: true })
      pendingCloseFocus.current = false
    }
  }, [busy, current, createEditDisabled])
  const detailPanel = useRef<HTMLElement>(null)
  const [sourcesExpanded, setSourcesExpanded] = useState(false)
  const [showDetails, setShowDetails] = useState(false)
  const pending = useRef<ScanTask | null>(null)
  const [folders, setFolders] = useState(storedFolders)
  const [source, setSource] = useState<string | null>('')
  const [edition, setEdition] = useState<string>(locale)
  const [entries, setEntries] = useState<Entry[]>([])
  const [selected, setSelected] = useState('')
  const [refresh, setRefresh] = useState(0)
  const [scanning, setScanning] = useState(false)
  const [scan, setScan] = useState<ScanSummary | null>(null)
  const [error, setError] = useState('')
  const [preferenceError, setPreferenceError] = useState('')
  const [query, setQuery] = useState('')
  const [tool, setTool] = useState('')
  const [category, setCategory] = useState('')
  const [level, setLevel] = useState('')
  const [rename, setRename] = useState<string | null>(null)
  // Latest filter/selection values for the scan completion below, whose
  // closure predates any change made while the scan was running.
  const applied = useRef({ tool, category, level, selected })
  applied.current = { tool, category, level, selected }
  const folder = folders.find(item => item.path === source)
  const allSources = source === null
  const scannedFolders = allSources ? folders : null

  useEffect(() => {
    const element = dialog.current!
    element.showModal()
    return () => element.close()
  }, [])

  useEffect(() => {
    const task: ScanTask = { request: null, cancelled: false }
    pending.current = task
    setEntries([])
    setScan(null)
    setError('')
    setScanning(true)
    const foundEntries: Entry[] = []
    const summary: ScanSummary = { warnings: [], warning_count: 0, skipped_links: 0, limited: false, cancelled: false }
    const warn = (count: number, warnings: string[], name?: string) => {
      summary.warning_count += count
      summary.warnings.push(...warnings.slice(0, Math.max(0, 50 - summary.warnings.length))
        .map(warning => name ? `${name}: ${warning}` : warning))
    }
    const load = async () => {
      if (!source) {
        try {
          const found = await invoke<LibraryManifest[]>('example_built_ins')
          if (pending.current !== task) return
          foundEntries.push(...found.filter(m => m.language === edition).map((manifest): Entry => ({
            key: JSON.stringify(['built-in', manifest.id, manifest.language]),
            source: { kind: 'built-in', id: manifest.id, language: manifest.language }, manifest,
          })))
        } catch (problem) {
          if (pending.current !== task) return
          if (allSources) warn(1, [String(problem)])
          else setError(String(problem))
        }
      }
      // Use the existing single-folder scanner in sequence so the backend has
      // one active cancellable scan and each folder keeps its own limits.
      for (const { path, name } of scannedFolders ?? (source ? [{ path: source, name: sourceName(source) }] : [])) {
        if (pending.current !== task || task.cancelled) break
        task.request = crypto.randomUUID()
        try {
          const found = await invoke<Scan>('example_library_scan', { path, request: task.request })
          if (pending.current !== task) return
          warn(found.warning_count, found.warnings, scannedFolders ? name : undefined)
          summary.limited ||= found.limited
          summary.skipped_links += found.skipped_links
          task.cancelled ||= found.cancelled
          for (const entry of found.entries) {
            foundEntries.push({
              key: JSON.stringify(['file', path, entry.path]), folder: name,
              source: { kind: 'file', path: entry.path }, manifest: entry.manifest,
            })
          }
        } catch (problem) {
          if (pending.current !== task) return
          if (allSources) warn(1, [String(problem)], name)
          else setError(String(problem))
        }
      }
      if (pending.current !== task) return
      summary.cancelled = task.cancelled
      pending.current = null
      // Committing new scan results is the one point where options can
      // disappear (rescan, source or language change, partial results
      // after cancellation or failure). A filter or selection whose
      // option is gone resets to "all"/none in the same commit, so the
      // dropdowns and the list never disagree; options that still exist
      // keep their applied value.
      const current = applied.current
      if (current.tool && !foundEntries.some(({ manifest }) => manifest.required_tools.includes(current.tool))) setTool('')
      if (current.category && !foundEntries.some(({ manifest }) => manifest.category === current.category)) setCategory('')
      if (current.level && !foundEntries.some(({ manifest }) => manifest.difficulty === current.level)) setLevel('')
      if (current.selected && !foundEntries.some(entry => entry.key === current.selected)) setSelected('')
      setScan(summary)
      setEntries(foundEntries)
      setScanning(false)
    }
    void load()
    return () => {
      if (pending.current !== task) return
      pending.current = null
      if (task.request && !task.cancelled) void cancelScan(task.request).catch(() => {})
    }
  }, [source, edition, refresh, allSources, scannedFolders])

  function saveFolders(next: Folder[]) {
    setFolders(next)
    try {
      localStorage.setItem(folderKey, JSON.stringify(next))
      setPreferenceError('')
    } catch (problem) {
      setPreferenceError(String(problem))
    }
  }

  function selectSource(path: string | null) {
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

  function stopScan() {
    const task = pending.current
    if (!task || task.cancelled) return
    task.cancelled = true
    if (task.request) report(cancelScan(task.request))
  }

  const displayed = filterLibrary(entries, query, tool, category, level)
  const selectedEntry = displayed.find(entry => entry.key === selected)
  useEffect(() => {
    if (detailPanel.current) detailPanel.current.scrollTop = 0
  }, [selectedEntry?.key, showDetails])
  const toolOptions = unique(entries.flatMap(({ manifest }) => manifest.required_tools))
  const extraFilters = [
    { label: 'libraryCategory', all: 'libraryAllCategories', value: category, change: setCategory, options: unique(entries.map(({ manifest }) => manifest.category)), localize: false },
    { label: 'difficulty', all: 'libraryAllLevels', value: level, change: setLevel, options: unique(entries.map(({ manifest }) => manifest.difficulty)), localize: true },
  ]
  const appliedExtra = extraFilters.filter(filter => filter.value)
  const sourceLabel = (entry: Entry) => entry.source.kind === 'built-in' ? t('libraryBuiltIn')
    : folder?.name ?? entry.folder ?? sourceName(entry.source.path)
  return (
    <dialog ref={dialog} className="chart-settings-dialog ex-library" aria-labelledby="example-library-title"
      onCancel={event => { event.preventDefault(); if (!busy) close() }}>
      <header className="ex-library-bar ex-library-head">
        <h2 id="example-library-title">{t('library')}</h2>
        {!current && <button ref={createButton} type="button" className="action-button action-button-primary"
          title={t('libraryCreateHint')} aria-describedby="example-library-create-hint"
          disabled={createEditDisabled} onClick={onCreateEdit}>{t('libraryCreateFromTemplate')}</button>}
        {!current && <span id="example-library-create-hint" className="ex-visually-hidden">{t('libraryCreateHint')}</span>}
        <button type="button" className="action-button" disabled={replacementDisabled} onClick={openFile}>{t('libraryOpenFile')}</button>
        <button type="button" className="action-button" disabled={busy} onClick={close}>{t('close')}</button>
      </header>
      {current ? (
        <section className="ex-library-current" aria-label={t('libraryCurrent')}>
          <div className="ex-library-current-name">
            <h3>{t('libraryCurrent')}</h3>
            <strong title={current.title}>{current.title + (current.dirty ? ' *' : '')}</strong>
            {current.dirty && <span className="ex-visually-hidden">{t('unsavedExample')}</span>}
          </div>
          <div className="ex-library-actions">
            <button type="button" className="action-button action-button-primary" disabled={continueDisabled} onClick={onContinue}>
              {t(current.viewer === 'float' ? 'libraryInSeparateWindow' : 'libraryContinueReading')}
            </button>
            <button type="button" className="action-button" disabled={createEditDisabled} onClick={onCreateEdit}>{t('edit')}</button>
            <button type="button" className="action-button" disabled={saveDisabled} onClick={onSave}>{t('librarySaveExample')}</button>
            <button type="button" className="action-button" disabled={exportDisabled} onClick={onExport}>{t('exportHtml')}</button>
            <button type="button" className="action-button" disabled={replacementDisabled} onClick={onCloseExample}>{t('libraryCloseExample')}</button>
          </div>
          <p className="ex-library-note">{t('libraryReadOnly')}</p>
        </section>
      ) : null}
      <div className="ex-library-browser" inert={busy}>
        <div className="ex-library-bar ex-library-toolbar">
          <label className="ex-library-search">{t('librarySearch')} <input value={query} onChange={event => setQuery(event.target.value)} /></label>
          <label>{t('libraryTool')} <select value={tool} onChange={event => setTool(event.target.value)}>
            <option value="">{t('libraryAllTools')}</option>
            {toolOptions.map(value => <option key={value} value={value}>{value}</option>)}
          </select></label>
          {!source && <label>{t('builtInLanguage')} <select value={edition} onChange={event => { setSelected(''); setEdition(event.target.value); setCategory('') }}>
            <option value="en">English</option><option value="zh-TW">繁體中文</option>
          </select></label>}
          <details className="ex-library-filters">
            <summary>{t('libraryFilters')}
              {appliedExtra.length > 0 && <span className="ex-library-applied">
                {' '}({appliedExtra.map(filter => `${t(filter.label)}: ${filter.localize ? t(filter.value) : filter.value}`).join(' · ')})
              </span>}
            </summary>
            <div className="ex-library-bar ex-library-filter-panel">
              {extraFilters.map(filter => <label key={filter.label}>{t(filter.label)} <select value={filter.value}
                onChange={event => filter.change(event.target.value)}>
                <option value="">{t(filter.all)}</option>
                {filter.options.map(value => <option key={value} value={value}>{filter.localize ? t(value) : value}</option>)}
              </select></label>)}
              <button type="button" className="action-button" disabled={appliedExtra.length === 0}
                onClick={() => { setCategory(''); setLevel('') }}>{t('libraryClearFilters')}</button>
            </div>
          </details>
          <button type="button" className="action-button" disabled={scanning} onClick={() => setRefresh(value => value + 1)}>{t('libraryRefresh')}</button>
          {scanning && (source || scannedFolders?.length) ? <button type="button" className="action-button" onClick={stopScan}>{t('libraryCancelScan')}</button> : null}
        </div>
        <div className="ex-library-scan-feedback">
          {scanning && <p role="status">{t('libraryScanning')}</p>}
          {scan?.cancelled && <p role="status">{t('libraryScanCancelled')}</p>}
          {scan?.limited && <p role="status">{t('libraryLimited')}</p>}
          {!!scan?.skipped_links && <p role="status">{translate('example.librarySkippedLinks', { count: scan.skipped_links })}</p>}
          {!!scan?.warning_count && <details><summary>{t('warnings')} ({scan.warning_count})</summary>
            <ul>{scan.warnings.map((warning, i) => <li key={i}>{warning}</li>)}</ul>
          </details>}
          {preferenceError && <p role="alert">{t('libraryPreferenceError')}: {preferenceError}</p>}
          {error && <p role="alert">{error}</p>}
        </div>
        <div className="ex-library-body" data-details={showDetails}>
          <button type="button" className="action-button ex-library-sources-toggle" aria-expanded={sourcesExpanded}
            aria-controls="example-library-sources" onClick={() => setSourcesExpanded(value => !value)}>
            {t('librarySources')} · {allSources ? t('libraryAllSources') : folder?.name ?? t('libraryBuiltIn')}
          </button>
          <aside id="example-library-sources" data-expanded={sourcesExpanded}>
            <h3>{t('librarySources')}</h3>
            <button type="button" className="action-button" aria-pressed={allSources} onClick={() => selectSource(null)}>
              {allSources && <span aria-hidden="true">✓ </span>}{t('libraryAllSources')}
            </button>
            <button type="button" className="action-button" aria-pressed={source === ''} onClick={() => selectSource('')}>
              {source === '' && <span aria-hidden="true">✓ </span>}{t('libraryBuiltIn')}
            </button>
            {folders.map(item => <button type="button" className="action-button" key={item.path} aria-pressed={source === item.path} title={item.path}
              onClick={() => selectSource(item.path)}>{source === item.path && <span aria-hidden="true">✓ </span>}{item.name}</button>)}
            <button type="button" className="action-button" onClick={() => report(addFolder())}>{t('libraryAddFolder')}</button>
            {folder && <>
              <button type="button" className="action-button" onClick={() => setRename(folder.name)}>{t('libraryRename')}</button>
              <button type="button" className="action-button" onClick={() => report(invoke('example_library_open_folder', { path: folder.path }))}>{t('libraryOpenFolder')}</button>
              <button type="button" className="action-button" onClick={() => { saveFolders(folders.filter(item => item !== folder)); selectSource('') }}>{t('libraryRemoveFolder')}</button>
              {rename !== null && <form className="ex-library-rename" onSubmit={event => {
                event.preventDefault()
                if (!rename.trim()) return
                saveFolders(folders.map(item => item === folder ? { ...item, name: rename.trim() } : item))
                setRename(null)
              }}>
                <label>{t('libraryName')} <input value={rename} onChange={event => setRename(event.target.value)} required maxLength={120} /></label>
                <button type="submit" className="action-button">{t('apply')}</button>
                <button type="button" className="action-button" onClick={() => setRename(null)}>{t('cancel')}</button>
              </form>}
            </>}
          </aside>
          <div className="ex-library-view-toggle">
            <button type="button" className="action-button" aria-pressed={!showDetails} onClick={() => setShowDetails(false)}>{t('libraryResults')}</button>
            <button type="button" className="action-button" aria-pressed={showDetails} onClick={() => setShowDetails(true)}>{t('libraryDetails')}</button>
          </div>
          <section className="ex-library-main">
            <div className="ex-library-results" aria-label={t('libraryResults')}>
              {!scanning && displayed.length === 0 && <p>{t('libraryEmpty')}</p>}
              {displayed.map(entry => {
                const summary = [entry.manifest.required_tools.join(', '), entry.manifest.category,
                  entry.manifest.difficulty && t(entry.manifest.difficulty)].filter(Boolean).join(' · ')
                return <button type="button" key={entry.key} className="action-button ex-library-card"
                  onClick={() => setSelected(entry.key)}
                  aria-pressed={selected === entry.key} title={entry.source.kind === 'file' ? entry.source.path : undefined}>
                  <span className="ex-library-card-title">
                    <strong title={entry.manifest.title}>{selected === entry.key && <span aria-hidden="true">✓ </span>}{entry.manifest.title}</strong>
                    {allSources && <small className="ex-library-meta" title={sourceLabel(entry)}>{sourceLabel(entry)}</small>}
                  </span>
                  <span className="ex-library-meta" title={summary}>{summary}</span>
                </button>
              })}
            </div>
          </section>
          <section ref={detailPanel} className="ex-library-details" aria-label={t('libraryDetails')} tabIndex={0}>
            <h3>{t('libraryDetails')}</h3>
            {selectedEntry ? <>
              <h4>{selectedEntry.manifest.title}</h4>
              {selectedEntry.manifest.description && <p className="ex-library-description">{selectedEntry.manifest.description}</p>}
              <dl>
                {!!selectedEntry.manifest.required_tools.length && <><dt>{t('libraryTool')}</dt><dd>{selectedEntry.manifest.required_tools.join(', ')}</dd></>}
                {selectedEntry.manifest.category && <><dt>{t('libraryCategory')}</dt><dd>{selectedEntry.manifest.category}</dd></>}
                {selectedEntry.manifest.difficulty && <><dt>{t('difficulty')}</dt><dd>{t(selectedEntry.manifest.difficulty)}</dd></>}
                <dt>{t('librarySource')}</dt><dd>{sourceLabel(selectedEntry)}
                  {selectedEntry.source.kind === 'file' && <div className="ex-library-path">{selectedEntry.source.path}</div>}
                </dd>
              </dl>
              <p className="ex-library-note">{t(selectedEntry.source.kind === 'file' ? 'libraryMetadataOnly' : 'libraryReadOnly')}</p>
            </> : <>
              <p className="ex-library-note">{t('librarySelectDetails')}</p>
              {(source || allSources) && <p className="ex-library-note">{t('libraryMetadataOnly')}</p>}
              {!source && !current && <p className="ex-library-note">{t('libraryReadOnly')}</p>}
            </>}
          </section>
        </div>
      </div>
      <section className="ex-library-bar ex-library-selected" aria-label={t('librarySelected')}>
        <div className="ex-library-selected-name">
          <h3>{t('librarySelected')}</h3>
          {selectedEntry
            ? <strong title={selectedEntry.manifest.title}>{selectedEntry.manifest.title}</strong>
            : <span className="ex-library-note">{t('libraryNoSelection')}</span>}
        </div>
        <button type="button" className="action-button" disabled={scanning || !selectedEntry || replacementDisabled}
          onClick={() => selectedEntry && useSource(selectedEntry.source, true)}>{t('libraryLoadTemplate')}</button>
        <button type="button" className="action-button action-button-primary" disabled={scanning || !selectedEntry || replacementDisabled}
          onClick={() => selectedEntry && useSource(selectedEntry.source, false)}>{t('libraryOpenExample')}</button>
      </section>
      <div className="ex-library-feedback" tabIndex={feedback ? 0 : undefined}>{feedback}</div>
    </dialog>
  )
}
