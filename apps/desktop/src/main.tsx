import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { lazy, Suspense } from 'react'
import { I18nProvider } from './i18n/I18nProvider'
import '@xyflow/react/dist/style.css'
import './styles.css'

const label = '__TAURI_INTERNALS__' in window ? getCurrentWindow().label : 'main'
const child = label === 'example-editor' || label === 'example-viewer'
if (child) {
  const policy = document.createElement('meta')
  policy.httpEquiv = 'Content-Security-Policy'
  policy.content = "default-src 'self'; connect-src 'self' ipc: http://ipc.localhost https://ipc.localhost; img-src blob:; style-src 'self' 'unsafe-inline'; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'"
  document.head.append(policy)
}
const App = lazy(() => import('./App'))
const ExampleWindow = lazy(() => import('./example/Child'))

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <I18nProvider windowLabel={label}>
      <Suspense>{child ? <ExampleWindow editor={label === 'example-editor'} /> : <App />}</Suspense>
    </I18nProvider>
  </StrictMode>,
)
