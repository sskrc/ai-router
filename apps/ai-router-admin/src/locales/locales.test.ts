import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { AI_SERVICE_TRAITS } from '@sskrc/ai-router-types/aiSettings'
import { ERROR_CODES, REASON_CODES } from '../components/errorText'
import { DISCOVER_ERROR_CODES } from '../screens/endpoints/editor/serverModel'
import { TABS } from '../hashTab'
import { DOC_PAGES, GLOSSARY } from '../screens/docs/glossary'
import { METRIC_KEYS } from '../screens/benchmark/benchmarkFormat'
import { BENCH_ERROR_CODES, ORDERS } from '../screens/benchmark/benchmarkView'
import { GRADE_SCALES } from '../screens/benchmark/grades'
import en from './en.json'
import ja from './ja.json'

const leaves = (value: unknown, path = ''): string[] =>
  typeof value === 'object' && value !== null ? Object.entries(value).flatMap(([key, child]) => leaves(child, path ? `${path}.${key}` : key)) : [path]

const sources = (dir: string): string[] =>
  readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) return sources(path)
    return /\.(ts|tsx)$/.test(name) && !/\.test\./.test(name) ? [path] : []
  })

describe('the words of the screen', () => {
  it('are written in both languages, key for key', () => {
    expect(leaves(en).sort()).toEqual(leaves(ja).sort())
  })

  it('say the words of the one vocabulary: model, server, GPU, model set, access token, usage limit', () => {
    // The old words of the screens (backend, engine, usage rules, window, permit, lease) are gone from what a person reads (the API's own names stay in the code and in the glossary's API column).
    const old: Record<string, RegExp> = {
      ja: /バックエンド|エンジン|窓|利用ルール|バックグラウンド処理の許可|許可待ち|lease/i,
      en: /\b(backends?|engines?|usage rules?|permits?|permitted|leases?)\b/i,
    }
    const texts = (value: unknown): string[] => (typeof value === 'string' ? [value] : typeof value === 'object' && value !== null ? Object.values(value).flatMap(texts) : [])
    for (const [name, locale] of [['ja', ja], ['en', en]] as const) {
      const found = texts(locale).filter((text) => old[name].test(text))
      expect(found, name).toEqual([])
    }
  })

  it('have no empty text', () => {
    for (const [name, locale] of [['ja', ja], ['en', en]] as const) {
      expect(JSON.stringify(locale), name).not.toMatch(/:\s*""/)
    }
  })

  it('have every key the code asks for by name', () => {
    const have = new Set(leaves(ja))
    const asked = new Set<string>()
    for (const file of sources(new URL('..', import.meta.url).pathname)) {
      for (const match of readFileSync(file, 'utf8').matchAll(/\bt\(\s*['"`]((?:admin|rowEditor)\.[A-Za-z0-9_.]+)['"`]/g)) asked.add(match[1])
    }
    expect([...asked].filter((key) => !have.has(key))).toEqual([])
    expect(asked.size).toBeGreaterThan(100)
  })

  it('have the keys the code builds from a value', () => {
    const have = new Set(leaves(ja))
    const wanted = [
      ...TABS.map((tab) => `admin.tabs.${tab}`),
      ...['interactive', 'user_job', 'batch'].flatMap((cls) => [`admin.policy.classes.${cls}.label`, `admin.policy.classes.${cls}.meta`]),
      ...['llm', 'embedding', 'whisper', 'ocr', 'faces', 'clip', 'tts', 'separation', 'upscale', 'image-gen', 'video-gen', 'mesh-gen', 'music', 'search'].map((kind) => `admin.policy.services.kinds.${kind}`),
      ...['whole_number', 'class_order'].map((problem) => `admin.policy.problems.${problem}`),
      ...['blank', 'repeated', 'is_a_row', 'no_members'].map((problem) => `admin.bundles.problems.${problem}`),
      ...['urgent', 'drained', 'other_model'].map((why) => `admin.dashboard.permits.yielding.${why}`),
      ...['in_use', 'idle', 'yielding'].map((state) => `admin.dashboard.gpu.modelState.${state}`),
      ...['unknown', 'empty', 'checking', 'ok', 'some_down', 'all_down'].flatMap((health) => [`admin.dashboard.health.${health}.title`, `admin.dashboard.health.${health}.detail`]),
      ...['endpoints', 'arbiter', 'tokens', 'benchmarks'].map((source) => `admin.dashboard.sources.${source}`),
      ...BENCH_ERROR_CODES.flatMap((code) => [`admin.benchmark.errors.${code}.what`, `admin.benchmark.errors.${code}.next`]),
      ...['what', 'next'].map((part) => `admin.benchmark.errors.unknown.${part}`),
      ...['A', 'B', 'C', 'D', 'none', 'failed', 'skipped', 'unmeasured', 'measuring'].map((badge) => `admin.benchmark.badge.${badge}`),
      ...METRIC_KEYS.map((key) => `admin.benchmark.metrics.${key}`),
      ...GRADE_SCALES.flatMap((scale) => [`admin.benchmark.guide.kinds.${scale.kind}.label`, `admin.benchmark.guide.kinds.${scale.kind}.what`]),
      ...['atLeast', 'atMost', 'under', 'over'].map((relation) => `admin.benchmark.guide.${relation}`),
      ...ORDERS.flatMap((order) => [`admin.benchmark.order.${order}.label`, `admin.benchmark.order.${order}.meta`]),
      ...['all', 'failed', 'unmeasured'].map((show) => `admin.benchmark.filter.show.${show}`),
      ...['imagesPerSecond', 'queriesPerSecond', 'tokens'].map((unit) => `admin.benchmark.units.${unit}`),
      ...['endpoints', 'benchmarks'].map((source) => `admin.benchmark.sources.${source}`),
      'admin.dashboard.refreshNow',
      'admin.dashboard.refreshing',
      'admin.kinds.picker.addTitle',
      'admin.kinds.picker.changeTitle',
      ...DOC_PAGES.flatMap((page) => [`admin.docs.page.${page}.title`, `admin.docs.page.${page}.lead`]),
      ...GLOSSARY.flatMap((id) => ['screen', 'api', 'meaning'].map((part) => `admin.docs.glossary.rows.${id}.${part}`)),
      ...['ja', 'en'].map((language) => `admin.shell.languages.${language}`),
      'admin.shell.toLight',
      'admin.shell.toDark',
      ...AI_SERVICE_TRAITS.flatMap((kind) => [`admin.kinds.services.${kind.service}.label`, `admin.kinds.services.${kind.service}.meta`]),
      ...['up', 'down', 'unknown'].map((state) => `rowEditor.status.liveness.${state}`),
      ...[...ERROR_CODES, 'unexpected'].map((code) => `admin.errors.${code}`),
      ...REASON_CODES.map((code) => `admin.reasons.${code}`),
      ...['hintXApiKey', 'hintEmbedding', 'hintStrata'].map((key) => `rowEditor.apiKey.${key}`),
      'rowEditor.url.hintPrivate',
      'rowEditor.limits.maxDurationVideo',
      ...DISCOVER_ERROR_CODES.map((code) => `admin.servers.discover.errors.${code}`),
      ...['router_unreachable', 'not_allowed', 'other'].map((code) => `admin.servers.discover.errors.${code}`),
      ...['openai', 'anthropic', 'strata', 'ollama'].map((service) => `admin.servers.add.lead.${service}`),
      ...['ollama', 'anthropic', 'strata'].map((service) => `admin.servers.add.urlHint.${service}`),
      ...AI_SERVICE_TRAITS.flatMap((kind) => kind.thinking_wires).map((wire) => `rowEditor.thinkingWire.${wire}`),
      ...AI_SERVICE_TRAITS.filter((kind) => kind.thinking_wires.length > 0).map((kind) => `rowEditor.thinkingWire.hint.${kind.service}`),
    ]
    expect(wanted.filter((key) => !have.has(key))).toEqual([])
  })
})
