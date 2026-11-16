import { useCallback, useEffect, useState } from 'react'
import type { AdminApi } from '../../api/client'
import { AdminApiError, isAbort } from '../../api/client'
import type { DocsAnswer } from '../../api/types'

/**
 * The documents (about 600 KB) are read when the docs tab is first opened and kept in memory for the session: a
 * tab that is left and entered again does not ask again. The cache is kept per `api` (a new sign-in is a new
 * `api`, so another token never sees the old answer). The reload button asks again.
 */
const kept = new WeakMap<AdminApi, DocsAnswer>()

export type DocsState = { status: 'loading' } | { status: 'failed'; error: AdminApiError } | { status: 'ready'; answer: DocsAnswer }

export const useDocs = (api: AdminApi): { state: DocsState; reload: () => void } => {
  const [attempt, setAttempt] = useState(0)
  const [failure, setFailure] = useState<{ api: AdminApi; attempt: number; error: AdminApiError } | null>(null)
  const [, setLoaded] = useState(0)
  const answer = kept.get(api)

  useEffect(() => {
    if (kept.has(api)) return undefined
    const controller = new AbortController()
    api.docs(controller.signal).then(
      (docs) => {
        kept.set(api, docs)
        setLoaded((n) => n + 1)
      },
      (error: unknown) => {
        if (isAbort(error)) return
        setFailure({ api, attempt, error: error instanceof AdminApiError ? error : new AdminApiError(0, 'unreachable') })
      },
    )
    return () => controller.abort()
  }, [api, attempt])

  const reload = useCallback(() => {
    kept.delete(api)
    setFailure(null)
    setAttempt((n) => n + 1)
  }, [api])

  if (answer) return { state: { status: 'ready', answer }, reload }
  if (failure && failure.api === api && failure.attempt === attempt) return { state: { status: 'failed', error: failure.error }, reload }
  return { state: { status: 'loading' }, reload }
}
