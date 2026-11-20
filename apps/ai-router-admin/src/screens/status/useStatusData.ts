import { useEffect, useState } from 'react'
import { AdminApiError, isAbort } from '../../api/client'
import type { AdminApi } from '../../api/client'
import type { ArbiterAnswer, EndpointsAnswer, GpusAnswer } from '../../api/types'
import { REFRESH_EVERY_MS } from '../../refresh'

/** What one source last said: the answer, when it came, and how its latest ask failed. */
export interface Source<T> {
  data?: T
  /** When the answer in `data` came (ms). */
  at?: number
  /** The latest ask failed, and `data` (if any) is from before. */
  error?: AdminApiError
}

export interface StatusData {
  endpoints: Source<EndpointsAnswer>
  arbiter: Source<ArbiterAnswer>
  /** `null` is an answer: the router has no such call yet. */
  gpus: Source<GpusAnswer | null>
  updatedAt: number | undefined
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
  gpus: Source<GpusAnswer | null>
  updatedAt: number | undefined
  answered: number
}

/**
 * The servers and their state, the GPUs and the arbiter, asked together every few seconds (`REFRESH_EVERY_MS`, the one
 * beat of the screens that watch) and when asked for. A failed ask keeps the old answer and says its error; a hidden tab
 * does not ask.
 */
export const useStatusData = (api: AdminApi): StatusData => {
  const [tick, setTick] = useState(0)
  const [state, setState] = useState<State>({ endpoints: {}, arbiter: {}, gpus: {}, updatedAt: undefined, answered: -1 })

  useEffect(() => {
    const beat = () => {
      if (!document.hidden) setTick((n) => n + 1)
    }
    const every = setInterval(beat, REFRESH_EVERY_MS)
    document.addEventListener('visibilitychange', beat)
    return () => {
      clearInterval(every)
      document.removeEventListener('visibilitychange', beat)
    }
  }, [])

  useEffect(() => {
    const controller = new AbortController()
    const { signal } = controller
    void Promise.allSettled([api.endpoints(signal), api.arbiter(signal), api.gpus(signal)]).then(([endpoints, arbiter, gpus]) => {
      if (signal.aborted || [endpoints, arbiter, gpus].some((outcome) => outcome.status === 'rejected' && isAbort(outcome.reason))) return
      const now = Date.now()
      setState((previous) => ({
        endpoints: nextSource(previous.endpoints, endpoints, now),
        arbiter: nextSource(previous.arbiter, arbiter, now),
        gpus: nextSource(previous.gpus, gpus, now),
        updatedAt: now,
        answered: tick,
      }))
    })
    return () => controller.abort()
  }, [api, tick])

  return { ...state, refreshing: state.answered !== tick, refresh: () => setTick((n) => n + 1) }
}
