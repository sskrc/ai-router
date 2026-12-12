import type { BenchGrade } from '../../api/types'

/**
 * How fast is fast: the limits of the four steps (A best), per kind of measurement. The router decides the step
 * (`router/src/benchmark/grades.rs`, the one place) and does not send the limits, so this table only tells the
 * person what each step means. It is held to the router's table by `grades.test.ts`, which reads `grades.rs` and
 * the table of section 6.3 of `docs/api/admin-api.md`; a limit changed in one place fails there until the others follow.
 *
 * A value on a limit is in the better step. Speech, separation and the generations are not graded: how long they
 * take depends on what was asked as much as on the engine.
 */

export interface GradeScale {
  /** The kind of a result (`BenchResult.kind`, the names of a policy's services). */
  kind: string
  /** The metric that is graded: the first of a result's `metrics`. */
  metric: string
  /** Which way a better value goes. */
  better: 'higher' | 'lower'
  /** The limits of A, B and C. D is what is past C. */
  limits: readonly [number, number, number]
}

/** The old screen's whisper limits were 15, 30 and 90 seconds for a sample of this many seconds of sound. */
const WHISPER_OLD_SAMPLE_SECONDS = 32.879

export const GRADE_SCALES: readonly GradeScale[] = [
  { kind: 'llm', metric: 'tokens_per_second', better: 'higher', limits: [100, 50, 30] },
  { kind: 'embedding', metric: 'latency_ms', better: 'lower', limits: [30, 70, 160] },
  { kind: 'ocr', metric: 'latency_ms', better: 'lower', limits: [4000, 7000, 10000] },
  { kind: 'faces', metric: 'latency_ms', better: 'lower', limits: [300, 600, 900] },
  { kind: 'clip', metric: 'latency_ms', better: 'lower', limits: [150, 400, 1000] },
  { kind: 'whisper', metric: 'real_time_ratio', better: 'higher', limits: [WHISPER_OLD_SAMPLE_SECONDS / 15, WHISPER_OLD_SAMPLE_SECONDS / 30, WHISPER_OLD_SAMPLE_SECONDS / 90] },
]

export const GRADES: readonly BenchGrade[] = ['A', 'B', 'C', 'D']

export const scaleOf = (kind: string): GradeScale | undefined => GRADE_SCALES.find((scale) => scale.kind === kind)

/** The step a value is in: a value on a limit is in the better step. */
export const gradeOf = (scale: GradeScale, value: number): BenchGrade => {
  const within = (limit: number) => (scale.better === 'higher' ? value >= limit : value <= limit)
  if (within(scale.limits[0])) return 'A'
  if (within(scale.limits[1])) return 'B'
  if (within(scale.limits[2])) return 'C'
  return 'D'
}

/** The limit as the screen writes it: a thousands separator, and the digits the router's table has (2.19, 1.10, 0.365). */
export const limitNumber = (value: number): string => {
  if (value >= 10) return Math.round(value).toLocaleString('en-US')
  return value >= 1 ? value.toFixed(2) : value.toFixed(3)
}

/** The services whose rows are heavy: one run is minutes of the GPU, so the default run leaves them out. */
export const HEAVY_SERVICES: readonly string[] = ['image-gen', 'music-gen', 'ace-step', 'yue2-turbo', 'hyperflow', 'triposr', 'trellis2', 'haru-server']

export const isHeavy = (service: string): boolean => HEAVY_SERVICES.includes(service)

export type Relation = 'atLeast' | 'atMost' | 'under' | 'over'

/** What a step asks of a value: the limit and how the value stands to it (A to C reach it, D is what is past C). */
export const limitOf = (scale: GradeScale, grade: BenchGrade): { limit: number; relation: Relation } => {
  const higher = scale.better === 'higher'
  if (grade === 'D') return { limit: scale.limits[2], relation: higher ? 'under' : 'over' }
  return { limit: scale.limits[GRADES.indexOf(grade)], relation: higher ? 'atLeast' : 'atMost' }
}

/** The unit written after a graded value, by its metric. */
export const UNIT_AFTER: Record<string, string> = { tokens_per_second: ' tok/s', latency_ms: ' ms', real_time_ratio: '×' }
