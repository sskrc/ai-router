import { CLASSES, SERVICE_KINDS } from '../../api/types'
import type { LeaseClass, Policy, ServiceKind } from '../../api/types'

/**
 * A token's policy as the form holds it: lists as the text typed into a box,
 * numbers as the text of a field, so a half-typed number is not lost. The
 * router makes the final check (`Policy::validate`); this one finds what a
 * field can say at once, and the rest comes back from the router with its
 * reasons.
 */
export interface PolicyDraft {
  /** Row ids and bundle names, one to a line or separated by commas; `*` is all. */
  models: string
  services: ServiceKind[]
  externalProviders: boolean
  defaultClass: LeaseClass
  maxClass: LeaseClass
  concurrency: { interactive: string; user_job: string; batch: string }
  ratePerMinute: string
  /** May ask for a job (`POST /v1/jobs`). */
  jobs: boolean
  /** May have the results of a transcription or an OCR remembered. */
  memo: boolean
  admin: boolean
}

export type PolicyField = 'concurrency.interactive' | 'concurrency.user_job' | 'concurrency.batch' | 'ratePerMinute' | 'defaultClass'

/** Why a field cannot be read, as a key of the screen's words. */
export type FieldProblem = 'whole_number' | 'class_order'

export type PolicyResult = { ok: true; policy: Policy } | { ok: false; problems: Partial<Record<PolicyField, FieldProblem>> }

/** What a token made with no choices gets: nothing listed, nothing allowed, the router's plain numbers. */
export const emptyPolicy = (): Policy => ({
  models: [],
  services: [],
  external_providers: false,
  default_class: 'interactive',
  max_class: 'interactive',
  concurrency: { interactive: 4, user_job: 2, batch: 2 },
  rate_per_minute: 600,
  jobs: false,
  memo: false,
  admin: false,
})

const lines = (list: string[]): string => list.join('\n')

/** A list typed in a box: split at line breaks and commas, trimmed, no blank, no repeat. */
export const listOf = (text: string): string[] => {
  const found: string[] = []
  for (const item of text.split(/[\n,]/).map((part) => part.trim())) {
    if (item && !found.includes(item)) found.push(item)
  }
  return found
}

export const draftOf = (policy: Policy): PolicyDraft => ({
  models: lines(policy.models),
  services: [...policy.services],
  externalProviders: policy.external_providers,
  defaultClass: policy.default_class,
  maxClass: policy.max_class,
  concurrency: {
    interactive: String(policy.concurrency.interactive),
    user_job: String(policy.concurrency.user_job),
    batch: String(policy.concurrency.batch),
  },
  ratePerMinute: String(policy.rate_per_minute),
  jobs: policy.jobs,
  memo: policy.memo,
  admin: policy.admin,
})

const whole = (text: string): number | null => (/^\d+$/.test(text.trim()) && Number.isSafeInteger(Number(text)) ? Number(text) : null)

const classIndex = (value: LeaseClass): number => CLASSES.indexOf(value)

/** The policy the draft says, or the fields that cannot be read. */
export const policyOf = (draft: PolicyDraft): PolicyResult => {
  const problems: Partial<Record<PolicyField, FieldProblem>> = {}
  const count = (field: PolicyField, text: string): number => {
    const value = whole(text)
    if (value === null) problems[field] = 'whole_number'
    return value ?? 0
  }
  const interactive = count('concurrency.interactive', draft.concurrency.interactive)
  const userJob = count('concurrency.user_job', draft.concurrency.user_job)
  const batch = count('concurrency.batch', draft.concurrency.batch)
  const rate = count('ratePerMinute', draft.ratePerMinute)
  // The default may not be more urgent than the most the token may ask for.
  if (classIndex(draft.defaultClass) < classIndex(draft.maxClass)) problems.defaultClass = 'class_order'
  if (Object.keys(problems).length) return { ok: false, problems }
  return {
    ok: true,
    policy: {
      models: listOf(draft.models),
      services: SERVICE_KINDS.filter((kind) => draft.services.includes(kind)),
      external_providers: draft.externalProviders,
      default_class: draft.defaultClass,
      max_class: draft.maxClass,
      concurrency: { interactive, user_job: userJob, batch },
      rate_per_minute: rate,
      jobs: draft.jobs,
      memo: draft.memo,
      admin: draft.admin,
    },
  }
}
