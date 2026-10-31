import { useEffect, useState } from 'react'
import { AdminApiError, isAbort } from '../api/client'

export interface Loaded<T> {
  data: T | undefined
  error: AdminApiError | undefined
}

/**
 * What `load` answers, asked again whenever `refresh` changes. Until the first
 * answer there is neither data nor error; a later failure keeps the data it
 * has and says the error, so a screen does not blank for one dropped call.
 * `load` has to be stable between renders (a `useCallback` of the api), or it
 * asks on every one.
 */
export function useLoad<T>(load: (signal: AbortSignal) => Promise<T>, refresh = 0): Loaded<T> {
  const [state, setState] = useState<Loaded<T>>({ data: undefined, error: undefined })
  useEffect(() => {
    const controller = new AbortController()
    load(controller.signal).then(
      (data) => setState({ data, error: undefined }),
      (error: unknown) => {
        if (isAbort(error)) return
        setState((previous) => ({ ...previous, error: error instanceof AdminApiError ? error : new AdminApiError(0, 'unreachable') }))
      },
    )
    return () => controller.abort()
  }, [load, refresh])
  return state
}
