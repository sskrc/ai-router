import { useEffect, useState } from 'react'
import { isAbort } from '../../api/client'
import type { AdminApi } from '../../api/client'
import type { BenchmarksAnswer, EndpointsAnswer } from '../../api/types'
import { REFRESH_EVERY_MS } from '../../refresh'
import { nextSource } from '../dashboard/useDashboardData'
import type { Source } from '../dashboard/useDashboardData'

/** How much slower the screen asks while no run is running: only to notice a run someone else started. */
const IDLE_SLOWDOWN = 6

export interface BenchmarkData {
  endpoints: Source<EndpointsAnswer>
  benchmarks: Source<BenchmarksAnswer>
  /** A round is out and has not answered. */
  refreshing: boolean
  refresh: () => void
}

interface State {
  endpoints: Source<EndpointsAnswer>
  benchmarks: Source<BenchmarksAnswer>
  answered: number
}

/**
 * The backends and the benchmark's answer (the latest result of each row and how far the run is), asked
 * together on the screens' one beat (`REFRESH_EVERY_MS`) while a run is running and a good deal slower when
 * none is, and when asked for. A failed ask keeps the old answer and says its error, so a dropped call does not
 * blank the table. A hidden tab does not ask.
 */
export const useBenchmarkData = (api: AdminApi): BenchmarkData => {
  const [tick, setTick] = useState(0)
  const [state, setState] = useState<State>({ endpoints: {}, benchmarks: {}, answered: -1 })
  const running = state.benchmarks.data?.running === true

  useEffect(() => {
    const every = setInterval(() => {
      if (!document.hidden) setTick((n) => n + 1)
    }, running ? REFRESH_EVERY_MS : REFRESH_EVERY_MS * IDLE_SLOWDOWN)
    const shown = () => {
      if (!document.hidden) setTick((n) => n + 1)
    }
    document.addEventListener('visibilitychange', shown)
    return () => {
      clearInterval(every)
      document.removeEventListener('visibilitychange', shown)
    }
  }, [running])

  useEffect(() => {
    const controller = new AbortController()
    const { signal } = controller
    void Promise.allSettled([api.endpoints(signal), api.benchmarks(signal)]).then(([endpoints, benchmarks]) => {
      if (signal.aborted || [endpoints, benchmarks].some((outcome) => outcome.status === 'rejected' && isAbort(outcome.reason))) return
      const now = Date.now()
      setState((previous) => ({
        endpoints: nextSource(previous.endpoints, endpoints, now),
        benchmarks: nextSource(previous.benchmarks, benchmarks, now),
        answered: tick,
      }))
    })
    return () => controller.abort()
  }, [api, tick])

  return { ...state, refreshing: state.answered !== tick, refresh: () => setTick((n) => n + 1) }
}
