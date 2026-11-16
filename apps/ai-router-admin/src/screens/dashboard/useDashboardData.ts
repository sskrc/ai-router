import { useEffect, useState } from 'react'
import { AdminApiError, isAbort } from '../../api/client'
import type { AdminApi } from '../../api/client'
import type { ArbiterAnswer, BenchmarksAnswer, EndpointsAnswer, TokensAnswer } from '../../api/types'
import { REFRESH_EVERY_MS } from '../../refresh'

/** What one of the dashboard's three sources last said: the answer, when it came, and how its latest ask failed. */
export interface Source<T> {
  data?: T
  /** When the answer in `data` came (ms). */
  at?: number
  /** The latest ask failed, and `data` (if any) is from before. */
  error?: AdminApiError
}

export interface DashboardData {
  endpoints: Source<EndpointsAnswer>
  arbiter: Source<ArbiterAnswer>
  tokens: Source<TokensAnswer>
  /** The benchmark's latest results, for the card (`GET /admin/benchmarks`). */
  benchmarks: Source<BenchmarksAnswer>
  /** When the latest round finished (ms). */
  updatedAt: number | undefined
  /** A round is out and has not answered. */
  refreshing: boolean
  refresh: () => void
}

/** A source after its latest ask: the new answer, or the old one with the error. */
export const nextSource = <T,>(previous: Source<T>, outcome: PromiseSettledResult<T>, now: number): Source<T> =>
  outcome.status === 'fulfilled'
    ? { data: outcome.value, at: now }
    : { ...previous, error: outcome.reason instanceof AdminApiError ? outcome.reason : new AdminApiError(0, 'unreachable') }

interface State {
  endpoints: Source<EndpointsAnswer>
  arbiter: Source<ArbiterAnswer>
  tokens: Source<TokensAnswer>
  benchmarks: Source<BenchmarksAnswer>
  updatedAt: number | undefined
  /** The round (`tick`) the sources last answered. */
  answered: number
}

/**
 * The backends and their state, the GPU's arbiter, the tokens and the benchmark's results, asked together every few seconds
 * (`REFRESH_EVERY_MS`, the one beat of the screens that watch) and when asked for. A failed ask keeps the old
 * answer and says its error, so the page does not blank for one dropped call. A hidden tab does not ask.
 */
export const useDashboardData = (api: AdminApi): DashboardData => {
  const [tick, setTick] = useState(0)
  const [state, setState] = useState<State>({ endpoints: {}, arbiter: {}, tokens: {}, benchmarks: {}, updatedAt: undefined, answered: -1 })

  useEffect(() => {
    const every = setInterval(() => {
      if (!document.hidden) setTick((n) => n + 1)
    }, REFRESH_EVERY_MS)
    const shown = () => {
      if (!document.hidden) setTick((n) => n + 1)
    }
    document.addEventListener('visibilitychange', shown)
    return () => {
      clearInterval(every)
      document.removeEventListener('visibilitychange', shown)
    }
  }, [])

  useEffect(() => {
    const controller = new AbortController()
    const { signal } = controller
    void Promise.allSettled([api.endpoints(signal), api.arbiter(signal), api.tokens(signal), api.benchmarks(signal)]).then(([endpoints, arbiter, tokens, benchmarks]) => {
      if (signal.aborted || [endpoints, arbiter, tokens, benchmarks].some((outcome) => outcome.status === 'rejected' && isAbort(outcome.reason))) return
      const now = Date.now()
      setState((previous) => ({
        endpoints: nextSource(previous.endpoints, endpoints, now),
        arbiter: nextSource(previous.arbiter, arbiter, now),
        tokens: nextSource(previous.tokens, tokens, now),
        benchmarks: nextSource(previous.benchmarks, benchmarks, now),
        updatedAt: now,
        answered: tick,
      }))
    })
    return () => controller.abort()
  }, [api, tick])

  return { ...state, refreshing: state.answered !== tick, refresh: () => setTick((n) => n + 1) }
}
