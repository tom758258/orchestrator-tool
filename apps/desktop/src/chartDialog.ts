import { createContext, useContext, useLayoutEffect, useState } from 'react'

export type ChartDialogs = {
  owner: string | null
  claim: (owner: string) => boolean
  release: (owner: string) => void
}

export const ChartDialogsContext = createContext<ChartDialogs | null>(null)

// Existing standalone chart views retain their local behavior. In App's
// Output, Chart Settings and Source Settings share one synchronous claim.
export function useChartDialog(owner: string) {
  const dialogs = useContext(ChartDialogsContext)
  const [localOpen, setLocalOpen] = useState(false)
  const release = dialogs?.release
  useLayoutEffect(() => () => { release?.(owner) }, [release, owner])
  return {
    active: dialogs ? dialogs.owner === owner : localOpen,
    occupied: dialogs ? dialogs.owner !== null : localOpen,
    open: () => {
      if (dialogs) return dialogs.claim(owner)
      setLocalOpen(true)
      return true
    },
    close: () => {
      if (release) release(owner)
      else setLocalOpen(false)
    },
  }
}
