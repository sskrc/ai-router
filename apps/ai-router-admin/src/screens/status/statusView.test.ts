import { describe, expect, it } from 'vitest'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { ArbiterAnswer, RowStatus } from '../../api/types'
import { gpuCardsOf, sinceMs, troublesOf, unchecked, usedShare } from './statusView'

const row = (patch: Partial<AiEndpoint>): AiEndpoint => ({ service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', id: 'a', model: 'gemma4', ...patch })
const status = (patch: Partial<RowStatus>): RowStatus => ({ id: 'a', service: 'ollama', reach: 'this_machine', liveness: 'up', latency_ms: 3, error: null, busy: null, loaded: null, ...patch })
const label = (service: string) => service
const arbiter = (patch: Partial<ArbiterAnswer> = {}): ArbiterAnswer => ({ gpu: [], windows: [], demands: [], ...patch })

describe('what is wrong', () => {
  it('lists the servers that are down with the router\'s problem, or the general one with its raw text', () => {
    const rows = [row({ id: 'a' }), row({ id: 'b', model: 'x' }), row({ id: 'c', model: 'y' })]
    const statuses = [
      status({ id: 'a' }),
      status({ id: 'b', liveness: 'down', error: 'error sending request', problem: { code: 'refused', detail: 'connection refused' } }),
      status({ id: 'c', liveness: 'down', error: 'boom' }),
    ]
    const found = troublesOf(rows, statuses, label)
    expect(found.map((one) => [one.id, one.problem.code, one.host])).toEqual([['b', 'refused', '127.0.0.1:11434'], ['c', 'unknown', '127.0.0.1:11434']])
    expect(found[1].problem.detail).toBe('boom')
  })

  it('does not call a server not yet checked a problem, and knows when nothing was checked', () => {
    const rows = [row({})]
    expect(troublesOf(rows, [status({ liveness: 'unknown' })], label)).toEqual([])
    expect(unchecked(rows, [status({ liveness: 'unknown' })])).toBe(true)
    expect(unchecked(rows, [status({})])).toBe(false)
    expect(unchecked([], [])).toBe(false)
  })
})

describe('the GPUs', () => {
  it('say a size that is not known as not known, never 0', () => {
    const cards = gpuCardsOf({ gpus: [{ id: 'gpu1', name: 'Tesla P40', vram_total: null, vram_used: null, loaded: [{ row_id: 'a', model: 'gemma4', since: 1_700_000_000_000, in_use: true, vram: null }] }] }, undefined, [row({})], [], label)
    expect(cards[0]).toMatchObject({ name: 'Tesla P40', vramTotal: null, vramUsed: null })
    expect(cards[0].loaded[0]).toMatchObject({ rowId: 'a', vram: null, since: 1_700_000_000_000, inUse: true })
    expect(usedShare(cards[0])).toBeNull()
  })

  it('offer to unload what the router has a way for (a router that does not say has one)', () => {
    const loaded = [
      { row_id: 'a', model: '', since: null, in_use: false, vram: null, unloadable: true },
      { row_id: 'a', model: 'turbo', since: null, in_use: false, vram: null, unloadable: false },
      { row_id: 'a', model: 'old', since: null, in_use: false, vram: null },
    ]
    const cards = gpuCardsOf({ gpus: [{ id: 'gpu1', name: 'gpu1', vram_total: null, vram_used: null, loaded }] }, undefined, [row({})], [], label)
    expect(cards[0].loaded.map((model) => model.unloadable)).toEqual([true, false, true])
  })

  it('works from the arbiter where the router has no GPU call, and keeps an idle GPU as a card', () => {
    const answer = arbiter({
      gpu: [{ group: 'gpu1', models: [{ service: 'ollama', model: 'gemma4', users: 0, size: 4e9, idle_seconds: 12, yield_requested: false }, { service: 'ollama', model: 'big', users: 1, size: null, idle_seconds: null, yield_requested: false }], model_waiting: 2, budget: 24e9 }],
      demands: [{ token: 't', row: 'a', model: { group: 'gpu1', service: 'ollama', model: 'gemma4' }, pending: 3, oldest_age_seconds: 1, score: 1, seen_seconds_ago: 1 }],
    })
    const rows = [row({}), row({ id: 'b', group: 'gpu2', model: 'z' }), row({ id: 'c', group: 'cloud', service: 'anthropic' })]
    const cards = gpuCardsOf(null, answer, rows, [status({ id: 'c', reach: 'hosted_api', service: 'anthropic' })], label)
    expect(cards.map((card) => card.id)).toEqual(['gpu1', 'gpu2'])
    expect(cards[0]).toMatchObject({ vramTotal: 24e9, vramUsed: null, waiting: 5 })
    expect(cards[0].loaded.map((model) => [model.name, model.rowId, model.inUse])).toEqual([['gemma4', 'a', false], ['big', null, true]])
    expect(cards[1]).toMatchObject({ vramTotal: null, vramUsed: null, loaded: [] })
  })

  it('knows the memory in use when every model says its size', () => {
    const answer = arbiter({ gpu: [{ group: 'gpu1', models: [{ service: 'ollama', model: 'gemma4', users: 0, size: 4e9, idle_seconds: 1, yield_requested: false }], model_waiting: 0, budget: 8e9 }] })
    const [card] = gpuCardsOf(null, answer, [row({})], [], label)
    expect(card.vramUsed).toBe(4e9)
    expect(usedShare(card)).toBe(0.5)
  })

  it('reads a time of loading written in seconds or in milliseconds', () => {
    expect(sinceMs(1_700_000_000)).toBe(1_700_000_000_000)
    expect(sinceMs(1_700_000_000_000)).toBe(1_700_000_000_000)
    expect(sinceMs(null)).toBeNull()
  })
})
