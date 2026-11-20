import { PROBLEM_CODES } from '../api/types'
import type { Problem, RowStatus } from '../api/types'

/**
 * Why a server does not answer, in the screen's words (J5 of admin-ui-usability-2026-11-20.md). The router says a
 * code (`RowStatus.problem`); a router that does not (older) leaves it out, and then the sentence is the general one
 * with the router's own text under "details".
 */
const KNOWN: ReadonlySet<string> = new Set(PROBLEM_CODES)

/** The key of the sentences for a code: `.what` says what happened, `.next` what to do. */
export const problemKey = (problem: Problem | null | undefined): string => `admin.problem.${problem && KNOWN.has(problem.code) ? problem.code : 'unknown'}`

/** The problem of a status that is down: the router's, or none for a row that is not known to be down. */
export const problemOfStatus = (status: RowStatus | undefined): Problem | null => {
  if (!status || status.liveness !== 'down') return null
  return status.problem ?? { code: 'unknown', detail: status.error ?? '' }
}

/** The HTTP status a `http_status` problem names in its detail (`... 502 ...`); none when it has none. */
export const statusIn = (detail: string): string => /\b([1-5]\d\d)\b/.exec(detail)?.[1] ?? '?'
