import { useState } from 'react'
import { confirm } from '@tauri-apps/plugin-dialog'
import { attachment, isImage, upload, useText } from './bridge'
import { references, renameAsset, type Draft, type Version, type ExecutionReferences } from './model'
import type { Change } from './Inspector'

export function fileKey(file: File, draft: Draft) {
  const name = file.name.replace(/[^a-zA-Z0-9_.-]/g, '_').slice(-72)
  const keys = new Set(Object.keys(draft.files).map((k) => k.toLowerCase()))
  let n = 0,
    key = ''
  do {
    key = 'assets/' + ++n + '-' + name
  } while (keys.has(key.toLowerCase()))
  return key
}
type Props = {
  running: boolean
  executionReferences?: ExecutionReferences
  pendingExecutionReferences?: ExecutionReferences | null
  draft: Draft
  change: Change
  version: Version
  insert: (key: string, image: boolean) => void
  error: (e: unknown) => void
  working: (value: boolean) => void
}
export function Resources({
  running, draft, change, version, insert, error, working, executionReferences, pendingExecutionReferences,
}: Props) {
  const t = useText()
  const [names, setNames] = useState<Record<string, string>>({})
  const entries = Object.entries(draft.files).map(([key, file]) => ({
    key, file, refs: references(draft, key, undefined, executionReferences),
    applied: file.binding == null ? [] : executionReferences?.[file.binding] ?? [],
    pending: file.binding == null || pendingExecutionReferences == null
      ? null : pendingExecutionReferences[file.binding] ?? [],
  }))
  const unused = entries.filter((e) => !e.refs.length)
  async function add(file: File, replace?: string) {
    working(true)
    try {
      const key = replace ?? fileKey(file, draft)
      const asset = await upload(file, key, isImage(key), version)
      change((d) => {
        d.files[key] = { ...asset, binding: d.files[key]?.binding ?? null }
      })
    } catch (e) {
      error(e)
    } finally {
      working(false)
    }
  }
  function picker(text: string, key?: string) {
    return (
      <label className="ex-picker">
        {text}
        <input
          type="file"
          disabled={running && !!key && draft.files[key].binding != null}
          onChange={(e) => {
            const file = e.target.files?.[0]
            if (file) void add(file, key)
            e.target.value = ''
          }}
        />
      </label>
    )
  }
  async function clean() {
    if (await confirm(t('confirmClean')))
      change((d) => {
        for (const { key } of unused) if (!references(d, key, undefined, executionReferences).length) delete d.files[key]
      })
  }
  return (
    <div className="ex-resources">
      <div className="ex-bar">
        {picker(t('addFile'))}
        <button disabled={!unused.length} onClick={clean}>
          {t('clean')} ({unused.length})
        </button>
      </div>
      {entries.map(({ key, file, refs, applied, pending }) => (
        <section key={key}>
          <div className="ex-bar">
            <input
              aria-label={t('name')}
              value={names[key] ?? key}
              onChange={(e) => setNames({ ...names, [key]: e.target.value })}
            />
            <button
              disabled={running && file.binding != null}
              onClick={() => change((d) => renameAsset(d, key, names[key] ?? key))}
            >
              {t('rename')}
            </button>
            <span>
              {key.split('.').pop()} · {file.size} B
            </span>
          </div>
          <p>
            {t('references')} · {refs.join(', ') || t('unused')}
          </p>
          {pending && JSON.stringify(pending) !== JSON.stringify(applied) && (
            <p>{t('pendingReferences')} · {pending.join(', ') || t('unused')}</p>
          )}
          <div className="ex-bar">
            {picker(t('replace'), key)}
            <button onClick={() => attachment(version, file.token).catch(error)}>{t('saveAs')}</button>
            {isImage(key) && <button onClick={() => insert(key, true)}>{t('image')}</button>}
            <button onClick={() => insert(key, false)}>{t('file-attachment')}</button>
            <button
              disabled={refs.length > 0}
              onClick={() =>
                change((d) => {
                  if (!references(d, key, undefined, executionReferences).length) delete d.files[key]
                })
              }
            >
              {t('delete')}
            </button>
          </div>
        </section>
      ))}
    </div>
  )
}
