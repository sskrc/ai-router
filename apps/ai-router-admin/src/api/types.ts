import type { GpuGroupSnapshot, LeaseClass } from '@sskrc/ai-router-types/arbiter'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'

/**
 * What the admin API says (router/src/admin.rs). The policy is
 * `router/src/policy.rs`'s `Policy`, field for field: a test reads that file
 * and fails when the two differ (policyShape.test.ts).
 */

export type { LeaseClass }

/** The kinds of service a policy lists (`ServiceKind`). */
export const SERVICE_KINDS = ['llm', 'embedding', 'whisper', 'ocr', 'faces', 'clip', 'tts', 'separation', 'upscale', 'image-gen', 'video-gen', 'mesh-gen', 'music', 'search'] as const
export type ServiceKind = (typeof SERVICE_KINDS)[number]

/** Most urgent first, as the router orders the classes. */
export const CLASSES: readonly LeaseClass[] = ['interactive', 'user_job', 'batch']

export interface Concurrency {
  interactive: number
  user_job: number
  batch: number
}

export interface Policy {
  models: string[]
  services: ServiceKind[]
  external_providers: boolean
  default_class: LeaseClass
  max_class: LeaseClass
  concurrency: Concurrency
  files_bytes: number
  files_ttl_seconds: number
  rate_per_minute: number
  admin: boolean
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

/** What `POST /admin/models/discover` asks: `row_id` borrows a saved row's key (for the row's own URL), `api_key` is a typed one. */
export interface DiscoverRequest {
  service: 'openai' | 'anthropic' | 'strata' | 'ollama'
  url: string
  api_key?: string
  row_id?: string
}

/** The models a server lists; `loaded` and `router_mode` are null where the server does not say. */
export interface DiscoverAnswer {
  models: { id: string; loaded?: boolean | null }[]
  router_mode?: boolean | null
  note?: string
}

/** `POST /admin/endpoints/unload`: `released: false` comes with `detail`, the reason in Japanese. */
export interface UnloadAnswer {
  released: boolean
  detail?: string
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

/** `BenchResult.grade`: a hint of how fast the row is, A best; not a pass mark (router/src/benchmark/grades.rs). */
export type BenchGrade = 'A' | 'B' | 'C' | 'D'

export type BenchStatus = 'ok' | 'failed' | 'skipped'

/** One number of a measurement; the first of a result's `metrics` is the one that is graded. */
export interface BenchMetric {
  key: string
  value: number
  unit: string
}

/** One row's latest measurement (router/src/benchmark.rs). `summary` is said in Japanese; the numbers are in `metrics`, the reason of a failure in `error`. */
export interface BenchResult {
  row_id: string
  service: string
  model?: string
  /** What the row does, in the names of a policy (`llm`, `tts`, `image-gen`...). */
  kind: string
  status: BenchStatus
  summary: string
  metrics: BenchMetric[]
  grade?: BenchGrade
  took_ms: number
  /** Seconds since the epoch. */
  measured_at: number
  error?: { code: string; message: string }
}

export interface BenchProgress {
  run_id: string
  total: number
  done: number
  current_row_id?: string
}

/** `GET /admin/benchmarks`. */
export interface BenchmarksAnswer {
  running: boolean
  progress?: BenchProgress
  results: BenchResult[]
}

/** `POST /admin/benchmarks` (202). */
export interface StartedBenchmark {
  run_id: string
}

/** `DELETE /admin/benchmarks`: whether a run was running. */
export interface CancelledBenchmark {
  cancelled: boolean
}

/** The groups of the documents, in the order the router gives them (`GROUP_ORDER` of router/src/admin_docs.rs). */
export const DOC_GROUPS = ['guide', 'router-api', 'backend-spec'] as const
export type DocGroup = (typeof DOC_GROUPS)[number]

/** One document of `GET /admin/docs`. */
export interface DocPage {
  /** The file's stem; a stem two files share is written with the group in front (`router-api-README`, `guide-README`). */
  id: string
  title: string
  group: DocGroup
  /** The kind of backend (`openai`, `kokoro`, ...), for `backend-spec` only. */
  service?: string
  /** The file as it is, never rewritten. */
  markdown: string
  /**
   * The relative links of `markdown` that go to another page of the answer: the target as the page writes it, without its
   * `#fragment` (`../backends/openai.md`), to that page's `id`. A relative link that is not a key goes to something that is
   * not in the answer; show it as text.
   */
  links: Record<string, string>
}

/** `GET /admin/docs`. */
export interface DocsAnswer {
  pages: DocPage[]
}
