import { describe, expect, it } from 'vitest'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { losesKey, undoable } from './modelsView'

const row = (patch: Partial<AiEndpoint>): AiEndpoint => ({ service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', id: 'a', model: 'gemma4', ...patch })

describe('a removal', () => {
  it('knows when a removal takes a saved key with it, and that it then cannot be undone', () => {
    const keyed = row({ id: 'k', api_key: '' })
    expect(losesKey([keyed], [])).toBe(true)
    expect(losesKey([keyed], [row({ id: 'other', api_key: '' })])).toBe(false)
    expect(losesKey([row({})], [])).toBe(false)
    expect(undoable([keyed], [])).toBe(false)
    expect(undoable([keyed], [row({ id: 'other', api_key: '' })])).toBe(true)
    expect(undoable([row({}), row({ id: 'b', api_key: 'typed' })], [])).toBe(true)
  })
})
