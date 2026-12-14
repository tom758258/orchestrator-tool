// Only an opaque request identifier goes on the system clipboard; component
// content and file leases remain with the existing Example clipboard.
export const clipboardMarker = (request: string) => 'orchestrator-example-component:' + request
export const isClipboardMarker = (text: string) =>
  /^orchestrator-example-component:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(text)

export type PasteScope = 'component' | 'rich' | 'native'
export function pasteIntent(scope: PasteScope, marker: boolean, text: boolean, image: boolean, probe: boolean) {
  if (marker) return scope === 'component' ? 'component' : 'ignore'
  if (scope === 'native' || (scope === 'rich' && text)) return 'native'
  if (image) return 'image'
  return probe ? 'probe' : 'native'
}
