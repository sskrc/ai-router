import { useCallback, useEffect, useState } from 'react'
import { isAbort } from '../../api/client'
import type { AdminApi } from '../../api/client'
import type { ActivityAnswer, BundlesAnswer, DisabledAnswer, EndpointsAnswer } from '../../api/types'
import { REFRESH_EVERY_MS } from '../../refresh'
import { nextSource } from '../status/useStatusData'
import type { Source } from '../status/useStatusData'

export interface ModelsData {
  endpoints: Source<EndpointsAnswer>
  bundles: Source<BundlesAnswer>
  /** The latest failed calls; `null` is an answer: the router has no such call yet. */
  activity: Source<ActivityAnswer | null>
  /** What is turned off for a time; `null` is an answer: the router has no switch. */
  disabled: Source<DisabledAnswer | null>
  /** Take an answer the screen just got from a save as the table now, and ask again. */
  apply: (answer: EndpointsAnswer) => void
  /** Take what a switch answered as what is off now. */
  applyDisabled: (answer: DisabledAnswer) => void
  /** Ask again now. */
  reload: () => void
}

interface State {
  endpoints: Source<EndpointsAnswer>
  bundles: Source<BundlesAnswer>
  activity: Source<ActivityAnswer | null>
  disabled: Source<DisabledAnswer | null>
}

/**
 * The table of models and their state, the model sets and the latest failures, asked together on the screens' beat
 * (and again at once when asked). A failed ask keeps the old answer and says its error; a hidden tab does not ask.
 */
export const useModelsData = (api: AdminApi): ModelsData => {
  const [tick, setTick] = useState(0)
  const [state, setState] = useState<State>({ endpoints: {}, bundles: {}, activity: {}, disabled: {} })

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
    void Promise.allSettled([api.endpoints(signal), api.bundles(signal), api.activity({ failed: true, limit: 200 }, signal), api.disabled(signal)]).then(([endpoints, bundles, activity, disabled]) => {
      if (signal.aborted || [endpoints, bundles, activity, disabled].some((outcome) => outcome.status === 'rejected' && isAbort(outcome.reason))) return
      const now = Date.now()
      setState((previous) => ({
        endpoints: nextSource(previous.endpoints, endpoints, now),
        bundles: nextSource(previous.bundles, bundles, now),
        activity: nextSource(previous.activity, activity, now),
        disabled: nextSource(previous.disabled, disabled, now),
      }))
    })
    return () => controller.abort()
  }, [api, tick])

  const apply = useCallback((answer: EndpointsAnswer) => {
    setState((previous) => ({ ...previous, endpoints: { data: answer, at: Date.now() } }))
    setTick((n) => n + 1)
  }, [])
  const applyDisabled = useCallback((answer: DisabledAnswer) => {
    setState((previous) => ({ ...previous, disabled: { data: answer, at: Date.now() } }))
  }, [])
  const reload = useCallback(() => setTick((n) => n + 1), [])
  return { ...state, apply, applyDisabled, reload }
}
