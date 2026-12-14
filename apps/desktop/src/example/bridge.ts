import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useRef } from 'react'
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
export async function upload(file: File | Uint8Array, key: string, image: boolean, version: Version) {
  const size = file instanceof Uint8Array ? file.byteLength : file.size
  if (size > (image ? 20 : 100) * 1024 * 1024) throw Error('File size limit')
  const bytes = file instanceof Uint8Array ? file : new Uint8Array(await file.arrayBuffer())
  return invoke<Asset>('example_import', bytes, {
    headers: { version: JSON.stringify(version), key, image: String(image) },
  })
}

// Each selection owns a separate input and callback, so a cancelled,
// superseded or unmounted picker cannot dispatch into a later selection.
export function useFilePicker() {
  const pending = useRef<HTMLInputElement | null>(null)
  const cancelFilePicker = useCallback(() => {
    const input = pending.current
    pending.current = null
    input?.remove()
  }, [])
  useEffect(() => cancelFilePicker, [cancelFilePicker])
  function chooseFile(accept: string, onFile: (file: File) => void) {
    cancelFilePicker()
    const input = document.createElement('input')
    input.type = 'file'
    input.hidden = true
    input.accept = accept
    pending.current = input
    const finish = (file?: File) => {
      if (pending.current !== input) return
      cancelFilePicker()
      // WebView2 can return control to the editor window without keyboard focus.
      if (!document.hasFocus()) {
        void invoke('example_picker_focus').catch((error) => console.warn('Could not restore picker focus', error))
      }
      if (file) onFile(file)
    }
    input.addEventListener('change', () => finish(input.files?.[0]), { once: true })
    input.addEventListener('cancel', () => finish(), { once: true })
    document.body.append(input)
    try {
      input.click()
    } catch (e) {
      cancelFilePicker()
      throw e
    }
  }
  return { chooseFile, cancelFilePicker }
}
