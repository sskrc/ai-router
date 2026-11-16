import { createContext, useContext, useEffect } from 'react'

/**
 * The screens that hold edits not yet saved (the backends, the model sets) are kept alive when the page moves to
 * another screen, so nothing typed is lost; they say here that they hold some, and the navigation marks them and
 * the browser asks before the page is closed.
 */
export type UnsavedKey = 'endpoints' | 'bundles'

export interface Unsaved {
  report: (key: UnsavedKey, dirty: boolean) => void
}

export const UnsavedContext = createContext<Unsaved>({ report: () => undefined })

/** Say, for as long as the screen shows, whether it holds edits not saved. */
export const useReportUnsaved = (key: UnsavedKey, dirty: boolean): void => {
  const { report } = useContext(UnsavedContext)
  useEffect(() => {
    report(key, dirty)
    return () => report(key, false)
  }, [report, key, dirty])
}
