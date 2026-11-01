import { BUILTIN_PROVIDERS, CLASSES, SERVICE_KINDS } from '../../api/types'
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
  /** Every provider the policy names: `builtin:<name>` and `mcp:<server>`, on or off. */
  providers: Record<string, boolean>
  /** Tools switched off, one name to a line. */
  toolsOff: string
  mcpServers: string
  /** In MiB; 0 keeps no file. */
  filesMb: string
  filesTtlSeconds: string
  ratePerMinute: string
  sessionTokensPerUser: string
  corsOrigins: string
  admin: boolean
  skipConfirmation: boolean
}

export type PolicyField = 'concurrency.interactive' | 'concurrency.user_job' | 'concurrency.batch' | 'filesMb' | 'filesTtlSeconds' | 'ratePerMinute' | 'sessionTokensPerUser' | 'defaultClass'

/** Why a field cannot be read, as a key of the screen's words. */
export type FieldProblem = 'whole_number' | 'class_order'

export type PolicyResult = { ok: true; policy: Policy } | { ok: false; problems: Partial<Record<PolicyField, FieldProblem>> }

const MIB = 1024 * 1024

/** What a token made with no choices gets: nothing listed, nothing allowed, the router's plain numbers. */
export const emptyPolicy = (): Policy => ({
  models: [],
  services: [],
  external_providers: false,
  default_class: 'interactive',
  max_class: 'interactive',
  concurrency: { interactive: 4, user_job: 2, batch: 2 },
  tools: { providers: {}, tools: {} },
  mcp_servers: [],
  files_bytes: 0,
  files_ttl_seconds: 3600,
  rate_per_minute: 600,
  cors_origins: [],
  admin: false,
  skip_confirmation: false,
  session_tokens_per_user: 32,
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
  providers: { ...policy.tools.providers },
  toolsOff: lines(Object.entries(policy.tools.tools).filter(([, on]) => !on).map(([name]) => name)),
  mcpServers: lines(policy.mcp_servers),
  filesMb: String(policy.files_bytes / MIB),
  filesTtlSeconds: String(policy.files_ttl_seconds),
  ratePerMinute: String(policy.rate_per_minute),
  sessionTokensPerUser: String(policy.session_tokens_per_user),
  corsOrigins: lines(policy.cors_origins),
  admin: policy.admin,
  skipConfirmation: policy.skip_confirmation,
})

const whole = (text: string): number | null => (/^\d+$/.test(text.trim()) && Number.isSafeInteger(Number(text)) ? Number(text) : null)

const classIndex = (value: LeaseClass): number => CLASSES.indexOf(value)

/**
 * The policy the draft says, or the fields that cannot be read. A tool
 * switched on by name is left out: a policy switches a tool off, and the
 * provider decides the rest (`ToolPolicy`).
 */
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
  const ttl = count('filesTtlSeconds', draft.filesTtlSeconds)
  const rate = count('ratePerMinute', draft.ratePerMinute)
  const perUser = count('sessionTokensPerUser', draft.sessionTokensPerUser)
  const megabytes = Number(draft.filesMb)
  if (draft.filesMb.trim() === '' || !Number.isFinite(megabytes) || megabytes < 0) problems.filesMb = 'whole_number'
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
      tools: { providers: { ...draft.providers }, tools: Object.fromEntries(listOf(draft.toolsOff).map((name) => [name, false])) },
      mcp_servers: listOf(draft.mcpServers),
      files_bytes: Math.round(megabytes * MIB),
      files_ttl_seconds: ttl,
      rate_per_minute: rate,
      cors_origins: listOf(draft.corsOrigins),
      admin: draft.admin,
      skip_confirmation: draft.skipConfirmation,
      session_tokens_per_user: perUser,
    },
  }
}

/** `builtin:<name>` for each provider the built-in tools have, in the plan's order. */
export const builtinProviderKeys: readonly string[] = BUILTIN_PROVIDERS.map((name) => `builtin:${name}`)
