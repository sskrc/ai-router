import type { BenchMetric } from '../../api/types'
import { spanText } from '../dashboard/format'

/**
 * How the benchmark writes a number: with its unit, and in the words of a person (`tok/s`, `12 ms`, `2.4×`).
 * The words of a metric's name and unit are in the locale files (`admin.benchmark.metrics.*`); the functions take
 * the translator so that they can be tested with a stand-in.
 */

export type Translate = (key: string, options?: Record<string, unknown>) => string

/** The metrics the router sends (section 6.3 of `docs/api/admin-api.md`), by key. */
export const METRIC_KEYS = [
  'tokens_per_second',
  'first_token_ms',
  'output_tokens',
  'latency_ms',
  'real_time_ratio',
  'images_per_second',
  'queries_per_second',
  'duration_ms',
] as const

/** A time in milliseconds as `45 ms`, `1.2 s`, `38 s` or `4m 05s`. */
export const durationText = (ms: number): string => {
  if (ms < 1000) return `${Math.round(ms)} ms`
  if (ms < 10_000) return `${(ms / 1000).toFixed(1)} s`
  if (ms < 60_000) return `${Math.round(ms / 1000)} s`
  return spanText(ms / 1000)
}

/** A rate or ratio to three figures: `1.23`, `12.3`, `123`. */
const figures = (value: number): string => {
  if (!Number.isFinite(value)) return '—'
  if (value >= 100) return String(Math.round(value))
  if (value >= 10) return value.toFixed(1)
  return value.toFixed(2)
}

export interface MetricText {
  /** The locale key of the metric's name, or null for a metric this screen does not know. */
  nameKey: string | null
  /** The key the router sent, shown when the screen has no name for it. */
  key: string
  /** The number with its unit. */
  value: string
}

/** One metric as the screen says it: what it is and `value unit`. A unit the screen does not know is written as the router sent it. */
export const metricText = (metric: BenchMetric, t: Translate): MetricText => {
  const known = (METRIC_KEYS as readonly string[]).includes(metric.key)
  const nameKey = known ? `admin.benchmark.metrics.${metric.key}` : null
  let value: string
  switch (metric.unit) {
    case 'ms':
      value = durationText(metric.value)
      break
    case 'tokens/s':
      value = `${figures(metric.value)} tok/s`
      break
    case 'x real time':
      value = `${figures(metric.value)}×`
      break
    case 'images/s':
      value = t('admin.benchmark.units.imagesPerSecond', { value: figures(metric.value) })
      break
    case 'queries/s':
      value = t('admin.benchmark.units.queriesPerSecond', { value: figures(metric.value) })
      break
    case 'tokens':
      value = t('admin.benchmark.units.tokens', { value: Math.round(metric.value) })
      break
    default:
      value = `${figures(metric.value)} ${metric.unit}`.trim()
  }
  return { nameKey, key: metric.key, value }
}

type RelativeUnit = 'second' | 'minute' | 'hour' | 'day'

/** How long ago, in the largest whole unit: `{ value: -3, unit: 'hour' }`. Under a minute is "now" (a unit of seconds). */
export const relativeOf = (thenSeconds: number, nowMs: number): { value: number; unit: RelativeUnit } => {
  const ago = Math.max(0, Math.floor(nowMs / 1000 - thenSeconds))
  if (ago < 60) return { value: -ago, unit: 'second' }
  if (ago < 3600) return { value: -Math.floor(ago / 60), unit: 'minute' }
  if (ago < 86_400) return { value: -Math.floor(ago / 3600), unit: 'hour' }
  return { value: -Math.floor(ago / 86_400), unit: 'day' }
}

/** `3 hours ago` in the page's language; under ten seconds is `now`. */
export const agoText = (thenSeconds: number, nowMs: number, language: string): string => {
  const { value, unit } = relativeOf(thenSeconds, nowMs)
  const format = new Intl.RelativeTimeFormat(language, { numeric: 'auto' })
  return unit === 'second' && value > -10 ? format.format(0, 'second') : format.format(value, unit)
}

/** The date and time to the minute, in the page's language. */
export const dateTimeText = (thenSeconds: number, language: string): string =>
  new Date(thenSeconds * 1000).toLocaleString(language, { year: 'numeric', month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' })
