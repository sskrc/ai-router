import type { GpuGroupSnapshot, LeaseClass } from '@sskrc/ai-router-types/arbiter'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'

/**
 * What the admin API says (router/src/admin.rs). The policy is
 * `router/src/policy.rs`'s `Policy`, field for field: a test reads that file
 * and fails when the two differ (policyShape.test.ts).
 */

export type { LeaseClass }

/** The kinds of service a policy lists (`ServiceKind`). */
export const SERVICE_KINDS = ['llm', 'embedding', 'whisper', 'ocr', 'faces', 'clip', 'tts', 'separation', 'upscale', 'image-gen', 'music', 'search'] as const
export type ServiceKind = (typeof SERVICE_KINDS)[number]

/** The built-in tools' providers (`BUILTIN_PROVIDERS`); a provider is `builtin:<name>`. */
export const BUILTIN_PROVIDERS = ['files', 'photos', 'media', 'web', 'generate', 'code', 'agent'] as const

/** Most urgent first, as the router orders the classes. */
export const CLASSES: readonly LeaseClass[] = ['interactive', 'user_job', 'batch']

export interface Concurrency {
  interactive: number
  user_job: number
  batch: number
}

export interface ToolPolicy {
  providers: Record<string, boolean>
  tools: Record<string, boolean>
}

export interface Policy {
  models: string[]
  services: ServiceKind[]
  external_providers: boolean
  default_class: LeaseClass
  max_class: LeaseClass
  concurrency: Concurrency
  tools: ToolPolicy
  mcp_servers: string[]
  files_bytes: number
  files_ttl_seconds: number
  rate_per_minute: number
  cors_origins: string[]
  admin: boolean
  skip_confirmation: boolean
  session_tokens_per_user: number
}

export interface TokenRow {
  id: string
  name: string
  created_at: number
  revoked_at: number | null
  policy: Policy
}

export interface TokensAnswer {
  tokens: TokenRow[]
}

export interface MadeToken {
  token: TokenRow
  /** Shown once: the router keeps only its hash. */
  secret: string
}

export interface TokenAnswer {
  token: TokenRow
}

/** What the last liveness round found of a row (`status_json`). */
export interface RowStatus {
  id: string
  service: string
  reach: 'this_machine' | 'other_node' | 'hosted_api'
  liveness: 'unknown' | 'up' | 'down'
  latency_ms: number | null
  error: string | null
  busy: boolean | null
  loaded: boolean | null
}

export interface EndpointsAnswer {
  /** A row that has a key shows `api_key: ""`. */
  rows: AiEndpoint[]
  status: RowStatus[]
  checked_at?: number | null
}

export interface SavedEndpoints extends EndpointsAnswer {
  imported: { rows: number; per_service: Record<string, number> }
  bundles_losing_rows: { bundle: string; missing: string[] }[]
}

export interface Bundle {
  id: string
  label: string | null
  members: string[]
}

export interface BundlesAnswer {
  bundles: Bundle[]
}

/** A model on a group (`ModelKey`). */
export interface ModelKey {
  group: string
  service: string
  model: string
}

export interface WindowRow {
  id: string
  /** The id of the token that holds it. */
  token: string
  row: string
  model: ModelKey
  age_seconds: number
  pending: number
  in_flight: number
  max_in_flight: number
  yielding: 'urgent' | 'drained' | 'other_model' | null
  expires_in_seconds: number
}

export interface DemandRow {
  token: string
  row: string
  model: ModelKey
  pending: number
  oldest_age_seconds: number
  score: number
  seen_seconds_ago: number
}

/** `GET /admin/arbiter`: the groups with their models, the windows and the demands that wait for one. */
export interface ArbiterAnswer {
  gpu: GpuGroupSnapshot[]
  windows: WindowRow[]
  demands: DemandRow[]
}
