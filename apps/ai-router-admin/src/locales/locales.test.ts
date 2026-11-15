import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { AI_SERVICE_TRAITS } from '@sskrc/ai-router-types/aiSettings'
import { ERROR_CODES, REASON_CODES } from '../components/errorText'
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
      ...['tokens', 'endpoints', 'bundles', 'arbiter'].map((tab) => `admin.tabs.${tab}`),
      ...['interactive', 'user_job', 'batch'].flatMap((cls) => [`admin.policy.classes.${cls}.label`, `admin.policy.classes.${cls}.meta`]),
      ...['llm', 'embedding', 'whisper', 'ocr', 'faces', 'clip', 'tts', 'separation', 'upscale', 'image-gen', 'video-gen', 'mesh-gen', 'music', 'search'].map((kind) => `admin.policy.services.kinds.${kind}`),
      ...['whole_number', 'class_order'].map((problem) => `admin.policy.problems.${problem}`),
      ...['blank', 'repeated', 'is_a_row', 'no_members'].map((problem) => `admin.bundles.problems.${problem}`),
      ...['urgent', 'drained', 'other_model'].map((why) => `admin.arbiter.yielding.${why}`),
      ...['ja', 'en'].map((language) => `admin.shell.languages.${language}`),
      'admin.shell.toLight',
      'admin.shell.toDark',
      ...AI_SERVICE_TRAITS.map((kind) => `rowEditor.services.${kind.service}.label`),
      ...['up', 'down', 'unknown'].map((state) => `rowEditor.status.liveness.${state}`),
      ...[...ERROR_CODES, 'unexpected'].map((code) => `admin.errors.${code}`),
      ...REASON_CODES.map((code) => `admin.reasons.${code}`),
      ...['hintXApiKey', 'hintEmbedding'].map((key) => `rowEditor.apiKey.${key}`),
      'rowEditor.url.hintPrivate',
      'rowEditor.limits.maxDurationVideo',
    ]
    expect(wanted.filter((key) => !have.has(key))).toEqual([])
  })
})
