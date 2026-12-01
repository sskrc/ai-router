import type { GpuGroupSnapshot, LeaseClass } from '@sskrc/ai-router-types/arbiter'
import type { AiEndpoint, ThinkingLevel, ThinkingSupport, ThinkingWire } from '@sskrc/ai-router-types/aiSettings'

/**
 * What the admin API says (router/src/admin.rs). The policy is
 * `router/src/policy.rs`'s `Policy`, field for field: a test reads that file
 * and fails when the two differ (policyShape.test.ts).
 */

export type { LeaseClass }

/** The kinds of service a policy lists (`ServiceKind`). */
export const SERVICE_KINDS = ['llm', 'embedding', 'whisper', 'ocr', 'faces', 'clip', 'tts', 'separation', 'background-removal', 'upscale', 'image-gen', 'video-gen', 'mesh-gen', 'dialogue', 'music', 'search'] as const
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
  rate_per_minute: number
  /** May ask for a job (`POST /v1/jobs`). */
  jobs: boolean
  /** May have the results of a transcription or an OCR remembered. */
  memo: boolean
  admin: boolean
}

export interface TokenRow {
  id: string
  name: string
  created_at: number
  revoked_at: number | null
  /** Since when the token is turned off for a time (ms); null: on. A router without the switch leaves it out. */
  disabled_at?: number | null
  /** When a call of the token was last answered (ms); null: never. A router that does not say leaves it out. */
  last_used_at?: number | null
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

/** Why a row does not answer, as the router classified it (`problem.code`); a code the screen does not know is said by its detail. */
export const PROBLEM_CODES = ['refused', 'timeout', 'dns', 'tls', 'unauthorized', 'http_status', 'bad_response', 'model_missing'] as const
export type ProblemCode = (typeof PROBLEM_CODES)[number]

export interface Problem {
  code: string
  /** The router's own sentence (English), for the "details" under the screen's. */
  detail: string
}

/**
 * What an LLM row's server said of its model in the last round, as the row would read it with the window, images
 * and thinking left empty (model-facts-from-backend-2026-11-22.md). Null fields: the server does not say.
 */
export interface ServerSaid {
  context_length: number | null
  images: boolean | null
  thinking: ThinkingSupport | null
  tools: boolean | null
  /** The depths the server lists for the model (a patched llama-server's `reasoning_efforts`, sskrc/ai-router#20). */
  thinking_levels?: ThinkingLevel[]
  /** The depths it reads as another (`reasoning_effort_aliases`): `{high: "xhigh"}`. */
  thinking_aliases?: Partial<Record<ThinkingLevel, ThinkingLevel>>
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
  /** Why a row that is down is down; a router that does not classify leaves it out (then `error` is all there is). */
  problem?: Problem | null
  /** An LLM row's server's word; null until a round hears it, absent from a router before 2026-11-22. */
  server?: ServerSaid | null
  /** What was found when the admin tried the model (`POST /admin/models/check`), kept by the router. */
  checked?: Checked | null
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
  /** Left out, the router tries the kinds in turn and says which one answered (`DiscoverAnswer.service`). */
  service?: 'openai' | 'anthropic' | 'strata' | 'ollama'
  url: string
  api_key?: string
  row_id?: string
}

/** One model a server lists: what its list says of it, each field absent where the list does not say. */
export interface DiscoveredModel {
  id: string
  loaded?: boolean | null
  /** The window the list says (`meta.n_ctx`, vLLM's `max_model_len`, Anthropic's `max_input_tokens`, a router's launch arguments). */
  context_length?: number
  images?: boolean
}

/** The models a server lists; `loaded` and `router_mode` are null where the server does not say. */
export interface DiscoverAnswer {
  /** The kind that answered; only where the request left it out. */
  service?: 'openai' | 'anthropic' | 'strata' | 'ollama'
  models: DiscoveredModel[]
  router_mode?: boolean | null
  note?: string
}

/** What `POST /admin/models/check` tries of a model (model-checks-2026-11-25.md). */
export type ModelCheckPart = 'thinking' | 'effort' | 'images' | 'context'

/** What one call of a try began with: thoughts apart, thoughts written in the answer (`<think>`), the answer, a refusal. */
export type TryReply = 'thought' | 'in_content' | 'plain' | 'refused'

/** One way of telling the model, tried on and off (`wire` null: the family's one way, Ollama's `think`). */
export interface WireTry {
  wire: ThinkingWire | null
  on: TryReply
  off: TryReply
  detail?: string
}

/** What was found when the model was tried; each part null until it is. `checked_at`: milliseconds since the epoch. */
export interface Checked {
  thinking: { support: ThinkingSupport; wire: ThinkingWire | null; in_content: boolean; tries: WireTry[]; checked_at: number } | null
  images: { supported: boolean; answer: string; checked_at: number } | null
  context: { tokens: number; checked_at: number } | null
  /** The depths that change how much the model thinks (`levels`; none: the depth changes nothing, or `capped`: every depth thought to the trial's cap, so it could not tell), each asked for. */
  effort?: { wire: ThinkingWire | null; levels: ThinkingLevel[]; capped?: boolean; tries: { level: ThinkingLevel; taken: boolean; thinking: number; detail?: string; declared?: boolean; read_as?: ThinkingLevel }[]; checked_at: number } | null
}

/** `POST /admin/models/check`'s answer: what this trial found, and all that is kept of the model. */
export interface ModelCheckAnswer {
  found: { part: ModelCheckPart } & Record<string, unknown>
  checked: Checked | null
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

/** One answered call (`GET /admin/activity`): what was asked, by whom, how it ended. Never the body of the call. */
export interface ActivityEntry {
  /** ms since the epoch. */
  at: number
  token_name: string | null
  route: string
  row_id: string | null
  model: string | null
  status: number
  took_ms: number
  waited_ms: number | null
  error: { code: string; message: string } | null
}

/** `GET /admin/activity`: the latest calls, newest first, from the router's memory (a restart empties it). */
export interface ActivityAnswer {
  entries: ActivityEntry[]
}

export interface ActivityQuery {
  limit?: number
  failed?: boolean
  row_id?: string
  token?: string
}

/** A model on a GPU, as `GET /admin/gpus` says it. A value the router does not know is null, never 0. */
export interface GpuLoadedModel {
  row_id: string
  model: string
  /** When it was loaded (ms since the epoch). */
  since: number | null
  in_use: boolean
  vram: number | null
  /** Whether `POST /admin/endpoints/unload` has a way for it (the upscaler has no row; YuE2-Turbo keeps its weights). */
  unloadable?: boolean
}

export interface GpuInfo {
  id: string
  name: string
  vram_total: number | null
  vram_used: number | null
  loaded: GpuLoadedModel[]
}

/** `GET /admin/gpus`. */
export interface GpusAnswer {
  gpus: GpuInfo[]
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

/** What can be turned off for a time (`PUT /admin/disabled`, disable-switches-2026-11-25.md). */
export type DisabledKind = 'group' | 'row' | 'bundle'

/** `GET /admin/disabled`: the GPU groups, rows (by id) and bundles turned off for a time, sorted. */
export interface DisabledAnswer {
  groups: string[]
  rows: string[]
  bundles: string[]
}
