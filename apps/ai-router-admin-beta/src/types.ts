import type { GpuGroupSnapshot, LeaseClass } from '@sskrc/ai-router-types/arbiter'
import type { AiEndpoint, AiServiceName } from '@sskrc/ai-router-types/aiSettings'

export type { AiEndpoint, AiServiceName, GpuGroupSnapshot, LeaseClass }

export const SERVICE_KINDS = [
  'llm',
  'embedding',
  'whisper',
  'ocr',
  'faces',
  'clip',
  'tts',
  'separation',
  'upscale',
  'image-gen',
  'video-gen',
  'mesh-gen',
  'music',
  'search',
] as const

export type ServiceKind = (typeof SERVICE_KINDS)[number]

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
  secret: string
}

export interface TokenAnswer {
  token: TokenRow
}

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
  rows: AiEndpoint[]
  status: RowStatus[]
  checked_at?: number | null
}

export interface SavedEndpoints extends EndpointsAnswer {
  imported: { rows: number; per_service: Record<string, number> }
  bundles_losing_rows: { bundle: string; missing: string[] }[]
}

export interface DiscoverRequest {
  service: 'openai' | 'anthropic' | 'strata' | 'ollama'
  url: string
  api_key?: string
  row_id?: string
}

export interface DiscoverAnswer {
  models: { id: string; loaded?: boolean | null }[]
  router_mode?: boolean | null
  note?: string
}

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

export interface ModelKey {
  group: string
  service: string
  model: string
}

export interface WindowRow {
  id: string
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

export interface ArbiterAnswer {
  gpu: GpuGroupSnapshot[]
  windows: WindowRow[]
  demands: DemandRow[]
}

export type BenchGrade = 'A' | 'B' | 'C' | 'D'
export type BenchStatus = 'ok' | 'failed' | 'skipped'

export interface BenchMetric {
  key: string
  value: number
  unit: string
}

export interface BenchResult {
  row_id: string
  service: string
  model?: string
  kind: string
  status: BenchStatus
  summary: string
  metrics: BenchMetric[]
  grade?: BenchGrade
  took_ms: number
  measured_at: number
  error?: { code: string; message: string }
}

export interface BenchProgress {
  run_id: string
  total: number
  done: number
  current_row_id?: string
}

export interface BenchmarksAnswer {
  running: boolean
  progress?: BenchProgress
  results: BenchResult[]
}

export interface StartedBenchmark {
  run_id: string
}

export interface CancelledBenchmark {
  cancelled: boolean
}

export type DocGroup = 'guide' | 'router-api' | 'backend-spec'

export interface DocPage {
  id: string
  title: string
  group: DocGroup
  service?: string
  markdown: string
  links: Record<string, string>
}

export interface DocsAnswer {
  pages: DocPage[]
}
