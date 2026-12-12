import { invoke } from '@tauri-apps/api/core'
import { useCallback, useRef } from 'react'
import { useI18n } from '../i18n/I18nProvider'
import type { Asset, Snapshot, Version, Wire } from './model'

export function useText() {
  const { t } = useI18n()
  // Long-lived native event handlers must translate when invoked, not
  // retain the language from the render in which they were registered.
  const latest = useRef(t)
  latest.current = t
  return useCallback((key: string) => latest.current('example.' + key), [])
}
export type Finish = { request: string; completed: boolean; reset: boolean; message?: string; version: Version }
export type Submission = { version: Version; action: 'apply' | 'save' | 'flush' | 'status'; request: string; draft: Wire | null }
export const getSnapshot = () => invoke<Snapshot>('example_snapshot')
export const same = (a: Version, b: Version) => a.session === b.session && a.revision === b.revision
export const attachment = (version: Version, token: number) => invoke('example_attachment', { version, token })
export const isImage = (name: string) => /\.(png|bmp|jpe?g|gif|webp)$/i.test(name)
export async function upload(file: File, key: string, image: boolean, version: Version) {
  if (file.size > (image ? 20 : 100) * 1024 * 1024) throw Error('File size limit')
  return invoke<Asset>('example_import', new Uint8Array(await file.arrayBuffer()), {
    headers: { version: JSON.stringify(version), key, image: String(image) },
  })
}
