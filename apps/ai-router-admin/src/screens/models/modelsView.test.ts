import { describe, expect, it } from 'vitest'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { ActivityEntry, RowStatus } from '../../api/types'
import { blocksOf, lastFailures, losesKey, stateOf, undoable } from './modelsView'

const row = (patch: Partial<AiEndpoint>): AiEndpoint => ({ service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', id: 'a', model: 'gemma4', ...patch })
const status = (patch: Partial<RowStatus>): RowStatus => ({ id: 'a', service: 'ollama', reach: 'this_machine', liveness: 'up', latency_ms: 3, error: null, busy: null, loaded: null, ...patch })
const call = (patch: Partial<ActivityEntry>): ActivityEntry => ({ at: 1, token_name: null, route: '/v1/x', row_id: 'a', model: null, status: 200, took_ms: 1, waited_ms: null, error: null, ...patch })

describe('the models list', () => {
  it('says a state a person reads: on the GPU, waiting, not answering, not yet known', () => {
    expect(stateOf(status({ loaded: true }))).toBe('loaded')
    expect(stateOf(status({ loaded: false }))).toBe('standby')
    expect(stateOf(status({ loaded: null }))).toBe('standby')
    expect(stateOf(status({ liveness: 'down' }))).toBe('down')
    expect(stateOf(status({ liveness: 'unknown' }))).toBe('unknown')
    expect(stateOf(undefined)).toBe('unknown')
  })

  it('files each model under what it is for and carries its problem', () => {
    const blocks = blocksOf([row({}), row({ id: 'w', service: 'whisper', model: undefined })], [status({}), status({ id: 'w', service: 'whisper', liveness: 'down', error: 'x', problem: { code: 'refused', detail: 'd' } })], (service) => service)
    expect(blocks.map((block) => [block.category, block.lines.map((line) => line.id)])).toEqual([['text', ['a']], ['audio', ['w']]])
    expect(blocks[1].lines[0].problem?.code).toBe('refused')
  })

  it('takes the latest failure of each row, and a call that went well is none', () => {
    const found = lastFailures([call({ at: 9 }), call({ at: 8, status: 502, error: { code: 'upstream_error', message: 'm' } }), call({ at: 7, status: 500 }), call({ row_id: null, status: 500 })])
    expect([...found.keys()]).toEqual(['a'])
    expect(found.get('a')?.at).toBe(8)
  })

  it('knows when a removal takes a saved key with it, and that it then cannot be undone', () => {
    const keyed = row({ id: 'k', api_key: '' })
    expect(losesKey([keyed], [])).toBe(true)
    expect(losesKey([keyed], [row({ id: 'other', api_key: '' })])).toBe(false)
    expect(losesKey([row({})], [])).toBe(false)
    expect(undoable([keyed])).toBe(false)
    expect(undoable([row({}), row({ id: 'b', api_key: 'typed' })])).toBe(true)
  })
})
