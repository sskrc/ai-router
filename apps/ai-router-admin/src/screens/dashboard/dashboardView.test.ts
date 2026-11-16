import { describe, expect, it } from 'vitest'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { ArbiterAnswer, RowStatus, TokenRow } from '../../api/types'
import { emptyPolicy } from '../tokens/policyForm'
import { blocksOf, countsOf, gpuTotalsOf, gpuViewsOf, healthOf, itemsOf, takenShare, tokenCountsOf, troubleFirst } from './dashboardView'

const row = (patch: Partial<AiEndpoint> & { id: string }): AiEndpoint => ({ service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', ...patch })
const status = (id: string, patch: Partial<RowStatus> = {}): RowStatus => ({ id, service: 'ollama', reach: 'this_machine', liveness: 'up', latency_ms: 12, error: null, busy: null, loaded: null, ...patch })
const label = (service: string) => `[${service}]`

describe('the backends as the dashboard lists them', () => {
  const rows = [
    row({ id: 'chat', model: 'gemma', label: 'Gemma' }),
    row({ id: 'asr', service: 'whisper' }),
    row({ id: 'cloud-chat', service: 'anthropic', group: 'cloud', model: 'claude' }),
    row({ id: 'ocr', service: 'yomitoku' }),
    row({ id: 'voice', service: 'tts-wrapper', group: 'remote1' }),
    row({ id: 'mystery', service: 'from-the-future' }),
  ]
  const statuses = [
    status('chat'),
    status('asr', { liveness: 'down', latency_ms: null, error: 'refused' }),
    status('cloud-chat', { reach: 'hosted_api', latency_ms: 480 }),
    status('voice', { reach: 'other_node', liveness: 'unknown', latency_ms: null }),
  ]

  it('names each by its own name, takes its state and where it runs from the router, and calls a row without a state unchecked', () => {
    const items = itemsOf(rows, statuses, label)
    expect(items.map((item) => [item.id, item.name, item.liveness, item.reach, item.latencyMs])).toEqual([
      ['chat', 'Gemma', 'up', 'this_machine', 12],
      ['asr', '[whisper]', 'down', 'this_machine', null],
      ['cloud-chat', 'claude', 'up', 'hosted_api', 480],
      ['ocr', '[yomitoku]', 'unknown', 'this_machine', null],
      ['voice', '[tts-wrapper]', 'unknown', 'other_node', null],
      ['mystery', '[from-the-future]', 'unknown', 'other_node', null],
    ])
    expect(items[1].error).toBe('refused')
  })

  it('counts them and says how the whole stands', () => {
    const counts = countsOf(itemsOf(rows, statuses, label))
    expect(counts).toEqual({ total: 6, up: 2, down: 1, unknown: 3 })
    expect(healthOf(counts)).toBe('some_down')
    expect(healthOf({ total: 0, up: 0, down: 0, unknown: 0 })).toBe('empty')
    expect(healthOf({ total: 3, up: 0, down: 3, unknown: 0 })).toBe('all_down')
    expect(healthOf({ total: 3, up: 0, down: 0, unknown: 3 })).toBe('checking')
    expect(healthOf({ total: 3, up: 2, down: 0, unknown: 1 })).toBe('ok')
    expect(healthOf({ total: 2, up: 1, down: 1, unknown: 0 })).toBe('some_down')
  })

  it('puts the ones that are down first, then the unchecked, keeping the table\'s order otherwise', () => {
    const sorted = troubleFirst([
      { id: 'a', liveness: 'up' as const },
      { id: 'b', liveness: 'unknown' as const },
      { id: 'c', liveness: 'down' as const },
      { id: 'd', liveness: 'up' as const },
      { id: 'e', liveness: 'down' as const },
    ])
    expect(sorted.map((item) => item.id)).toEqual(['c', 'e', 'b', 'a', 'd'])
  })

  it('files them by purpose, a purpose with a backend down first and the unknown service last', () => {
    const blocks = blocksOf(itemsOf(rows, statuses, label))
    expect(blocks.map((block) => block.category)).toEqual(['audio', 'text', 'vision', 'other'])
    expect(blocks[0].counts).toEqual({ total: 2, up: 0, down: 1, unknown: 1 })
    expect(blocks[0].items.map((item) => item.id)).toEqual(['asr', 'voice'])
    expect(blocks[1].items.map((item) => item.id)).toEqual(['chat', 'cloud-chat'])
    expect(blocksOf([])).toEqual([])
  })
})

describe('the GPUs', () => {
  const rows = [row({ id: 'gemma', model: 'gemma4:e4b', label: 'Gemma 4' }), row({ id: 'asr', service: 'whisper' })]
  const key = { group: 'gpu1', service: 'ollama', model: 'gemma4:e4b' }
  const tokens: TokenRow[] = [
    { id: 't1', name: 'RAG-System', created_at: 0, revoked_at: null, policy: emptyPolicy() },
    { id: 't2', name: 'old', created_at: 0, revoked_at: 5, policy: emptyPolicy() },
    { id: 't3', name: 'ops', created_at: 0, revoked_at: null, policy: { ...emptyPolicy(), admin: true } },
  ]
  const arbiter: ArbiterAnswer = {
    gpu: [
      {
        group: 'gpu1',
        budget: 10 * 1024 ** 3,
        model_waiting: 2,
        models: [
          { service: 'ollama', model: 'gemma4:e4b', users: 1, size: 4 * 1024 ** 3, idle_seconds: null, yield_requested: false },
          { service: 'whisper', model: '', users: 0, size: 1 * 1024 ** 3, idle_seconds: 30, yield_requested: false },
          { service: 'clip', model: '', users: 1, size: null, idle_seconds: null, yield_requested: true },
        ],
      },
    ],
    windows: [{ id: 'w1', token: 't1', row: 'gemma', model: key, age_seconds: 90, pending: 4, in_flight: 1, max_in_flight: 2, yielding: null, expires_in_seconds: 40 }],
    demands: [
      { token: 't1', row: 'gemma', model: key, pending: 7, oldest_age_seconds: 12, score: 1, seen_seconds_ago: 3 },
      { token: 'gone', row: 'asr', model: { group: 'gpu9', service: 'whisper', model: '' }, pending: 1, oldest_age_seconds: 1, score: 0, seen_seconds_ago: 1 },
    ],
  }

  it('says what is on each GPU, who uses it, and what waits, in the names of the rows and tokens', () => {
    const [gpu1, gpu9] = gpuViewsOf(arbiter, tokens, rows, label)
    expect(gpu1.models.map((model) => [model.name, model.state])).toEqual([['Gemma 4', 'in_use'], ['[whisper]', 'idle'], ['[clip]', 'yielding']])
    expect(gpu1.taken).toBe(5 * 1024 ** 3)
    expect(takenShare(gpu1)).toBe(0.5)
    expect(gpu1.waitingForModel).toBe(2)
    expect(gpu1.permits).toEqual([{ id: 'w1', tokenName: 'RAG-System', backend: 'Gemma 4', pending: 4, inFlight: 1, maxInFlight: 2, ageSeconds: 90, yielding: null, expiresInSeconds: 40 }])
    expect(gpu1.permitWaits).toEqual([{ tokenName: 'RAG-System', backend: 'Gemma 4', pending: 7, oldestSeconds: 12, seenSecondsAgo: 3 }])
    // A group only a wait names is still shown, with no model and an unknown room.
    expect(gpu9.group).toBe('gpu9')
    expect(gpu9.models).toEqual([])
    expect(gpu9.permitWaits[0].tokenName).toBe('gone')
    expect(takenShare(gpu9)).toBeNull()
  })

  it('totals the models, those in use, and everything that waits', () => {
    expect(gpuTotalsOf(gpuViewsOf(arbiter, tokens, rows, label))).toEqual({ loaded: 3, inUse: 2, waiting: 2 + 7 + 1 })
    expect(gpuTotalsOf([])).toEqual({ loaded: 0, inUse: 0, waiting: 0 })
  })

  it('counts the tokens that work, the revoked, and the admin ones', () => {
    expect(tokenCountsOf(tokens)).toEqual({ active: 2, revoked: 1, admin: 1 })
    expect(tokenCountsOf([])).toEqual({ active: 0, revoked: 0, admin: 0 })
  })
})
