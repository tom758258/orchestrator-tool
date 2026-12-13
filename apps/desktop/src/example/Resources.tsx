import { useState } from 'react'
import { confirm } from '@tauri-apps/plugin-dialog'
import { attachment, isImage, upload, useText } from './bridge'
import { fileKey, references, renameAsset, type Draft, type Version, type ExecutionReferences } from './model'
import type { Change } from './Inspector'

type Props = {
  running: boolean
  chooseFile: (accept: string, onFile: (file: File) => void) => void
  executionReferences?: ExecutionReferences
  pendingExecutionReferences?: ExecutionReferences | null
  draft: Draft
  change: Change
  version: Version
  insert: (key: string, image: boolean) => void
  error: (e: unknown) => void
  working: (value: boolean) => boolean
  observeToken: (token: number) => void
}
export function Resources({
  running, chooseFile, draft, change, version, insert, error, working, observeToken, executionReferences, pendingExecutionReferences,
}: Props) {
  const t = useText()
  // Name inputs belong to the displayed draft, not a key which can
  // disappear and reappear through Undo, Redo or Cancel.
  const [nameDraft, setNameDraft] = useState<{ draft: Draft; values: Record<string, string> }>({ draft, values: {} })
  if (nameDraft.draft !== draft) setNameDraft({ draft, values: {} })
  const names = nameDraft.draft === draft ? nameDraft.values : {}
  const entries = Object.entries(draft.files).map(([key, file]) => ({
    key, file, refs: references(draft, key, undefined, executionReferences),
    applied: file.binding == null ? [] : executionReferences?.[file.binding] ?? [],
    pending: file.binding == null || pendingExecutionReferences == null
      ? null : pendingExecutionReferences[file.binding] ?? [],
  }))
  const unused = entries.filter((e) => !e.refs.length)
  async function add(file: File, replace?: string) {
    if (!working(true)) return
    try {
      const key = replace ?? fileKey(file.name, draft)
      const asset = await upload(file, key, isImage(key), version)
      observeToken(asset.token)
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
      <button
        className="ex-picker"
        disabled={running && !!key && draft.files[key].binding != null}
        onClick={() => {
          try {
            chooseFile('', (file) => void add(file, key))
          } catch (e) {
            error(e)
          }
        }}
      >
        {text}
      </button>
    )
  }
  async function clean() {
    // A pending confirmation owns the same draft transaction as an upload.
    // Main-window flush, apply and close must not replace it before the reply.
    if (!working(true)) return
    try {
      if (await confirm(t('confirmClean')))
        change((d) => {
          for (const { key, file } of unused) {
            if (d.files[key]?.token === file.token && !references(d, key, undefined, executionReferences).length)
              delete d.files[key]
          }
        })
    } catch (e) {
      error(e)
    } finally {
      working(false)
    }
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
              onChange={(e) => setNameDraft({ draft, values: { ...names, [key]: e.target.value } })}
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
