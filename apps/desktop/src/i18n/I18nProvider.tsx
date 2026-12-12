import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { english, translate, type Translate } from './index'
import { initialLocale, persistLocale, LOCALE_STORAGE_KEY } from './locale'
import { emitTo, listen } from '@tauri-apps/api/event'
import { defaultLocale, isLocale, type Locale } from './locales'

type I18n = { locale: Locale; setLocale: (locale: Locale) => void; t: Translate }
const I18nContext = createContext<I18n>({ locale: defaultLocale, setLocale: () => {}, t: english })

export function I18nProvider({ children, initialLanguage, windowLabel }: { children: ReactNode; initialLanguage?: Locale; windowLabel?: string }) {
  const [locale, updateLocale] = useState<Locale>(() => initialLanguage ?? initialLocale())
  const setLocale = useCallback((value: Locale) => {
    if (!isLocale(value)) return
    updateLocale(value)
    try { persistLocale(value, window.localStorage) } catch { /* Keep in-memory selection. */ }
    if (windowLabel === 'main' && '__TAURI_INTERNALS__' in window) {
      for (const label of ['example-editor', 'example-viewer']) {
        void emitTo(label, 'example-locale', value).catch((error) => console.warn('Could not sync Example language:', error))
      }
    }
  }, [windowLabel])
  useEffect(() => {
    if (windowLabel !== 'example-editor' && windowLabel !== 'example-viewer') return
    let closed = false
    let received = false
    const update = (value: unknown) => {
      if (!closed && isLocale(value)) {
        received = true
        updateLocale(value)
      }
    }
    const storage = (event: StorageEvent) => {
      if (event.key === LOCALE_STORAGE_KEY) update(event.newValue)
    }
    window.addEventListener('storage', storage)
    const off = listen<Locale>('example-locale', ({ payload }) => update(payload), { target: windowLabel })
    // Re-read after subscribing to cover the initial snapshot/listener gap.
    void off.then(() => {
      if (!closed && !received) update(initialLocale())
    }).catch((error) => console.warn('Could not sync Example language:', error))
    return () => {
      closed = true
      window.removeEventListener('storage', storage)
      void off.then((stop) => stop()).catch(() => {})
    }
  }, [windowLabel])
  useEffect(() => { document.documentElement.lang = locale }, [locale])
  const t = useCallback<Translate>((key, params) => translate(locale, key, params), [locale])
  const value = useMemo(() => ({ locale, setLocale, t }), [locale, setLocale, t])
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>
}

export function useI18n(): I18n { return useContext(I18nContext) }
