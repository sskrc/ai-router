import { describe, expect, it } from 'vitest'
import { agoText, durationText, metricText, relativeOf } from './benchmarkFormat'

const t = (key: string, options?: Record<string, unknown>) => `${key}${options ? `:${JSON.stringify(options)}` : ''}`
const metric = (key: string, value: number, unit: string) => metricText({ key, value, unit }, t)

describe('a metric with its unit', () => {
  it('writes tokens per second to three figures', () => {
    expect(metric('tokens_per_second', 38.246, 'tokens/s').value).toBe('38.2 tok/s')
    expect(metric('tokens_per_second', 123.4, 'tokens/s').value).toBe('123 tok/s')
    expect(metric('tokens_per_second', 4.5, 'tokens/s').value).toBe('4.50 tok/s')
  })

  it('writes times as ms, then seconds, then minutes', () => {
    expect(metric('first_token_ms', 420.4, 'ms').value).toBe('420 ms')
    expect(metric('latency_ms', 1234, 'ms').value).toBe('1.2 s')
    expect(metric('duration_ms', 45_000, 'ms').value).toBe('45 s')
    expect(metric('duration_ms', 245_000, 'ms').value).toBe('4m 05s')
    expect(durationText(999)).toBe('999 ms')
  })

  it('writes a real-time ratio as a multiple', () => {
    expect(metric('real_time_ratio', 2.4567, 'x real time').value).toBe('2.46×')
  })

  it('has the screen say the unit of a rate and a count, in the page\'s language', () => {
    expect(metric('images_per_second', 3.21, 'images/s').value).toBe('admin.benchmark.units.imagesPerSecond:{"value":"3.21"}')
    expect(metric('queries_per_second', 120, 'queries/s').value).toBe('admin.benchmark.units.queriesPerSecond:{"value":"120"}')
    expect(metric('output_tokens', 127.6, 'tokens').value).toBe('admin.benchmark.units.tokens:{"value":128}')
  })

  it('names the metrics it knows by a key of the words, and writes the router\'s own key for one it does not', () => {
    expect(metric('tokens_per_second', 1, 'tokens/s').nameKey).toBe('admin.benchmark.metrics.tokens_per_second')
    const unknown = metric('brand_new', 5, 'widgets')
    expect(unknown).toMatchObject({ nameKey: null, key: 'brand_new', value: '5.00 widgets' })
  })

  it('does not write a number that is not one', () => {
    expect(metric('tokens_per_second', Number.NaN, 'tokens/s').value).toBe('— tok/s')
  })
})

describe('how long ago', () => {
  const now = Date.parse('2026-11-16T12:00:00Z')
  const at = (secondsAgo: number) => now / 1000 - secondsAgo

  it('counts in the largest whole unit', () => {
    expect(relativeOf(at(5), now)).toEqual({ value: -5, unit: 'second' })
    expect(relativeOf(at(59), now)).toEqual({ value: -59, unit: 'second' })
    expect(relativeOf(at(60), now)).toEqual({ value: -1, unit: 'minute' })
    expect(relativeOf(at(7200 + 59), now)).toEqual({ value: -2, unit: 'hour' })
    expect(relativeOf(at(3 * 86_400), now)).toEqual({ value: -3, unit: 'day' })
  })

  it('does not go negative for a clock a little behind', () => {
    expect(relativeOf(at(-30), now)).toEqual({ value: -0, unit: 'second' })
  })

  it('is written in the page\'s language, and "now" under ten seconds', () => {
    expect(agoText(at(3 * 3600), now, 'en')).toBe('3 hours ago')
    expect(agoText(at(3 * 3600), now, 'ja')).toBe('3 時間前')
    expect(agoText(at(4), now, 'en')).toBe('now')
    expect(agoText(at(40), now, 'en')).toBe('40 seconds ago')
  })
})
