import { describe, expect, it } from 'vitest'
import type { ActivityEntry } from '../../api/types'
import { filterEntries, modelNameOf, succeeded, tokenNamesOf } from './activityView'

const entry = (patch: Partial<ActivityEntry>): ActivityEntry => ({ at: 1, token_name: 'chat', route: '/v1/chat/completions', row_id: 'a', model: 'gemma4', status: 200, took_ms: 10, waited_ms: null, error: null, ...patch })

describe('the activity list', () => {
  const entries = [entry({}), entry({ status: 502, error: { code: 'upstream_error', message: 'x' } }), entry({ token_name: 'index', row_id: 'b', status: 429 }), entry({ token_name: null, row_id: null })]

  it('says whether a call ended well', () => {
    expect(entries.map(succeeded)).toEqual([true, false, false, true])
  })

  it('shows only the failed calls, one model\'s, one token\'s, and all of them when nothing is asked', () => {
    const all = { failed: false, rowId: '', token: '' }
    expect(filterEntries(entries, all)).toHaveLength(4)
    expect(filterEntries(entries, { ...all, failed: true })).toHaveLength(2)
    expect(filterEntries(entries, { ...all, rowId: 'b' })).toHaveLength(1)
    expect(filterEntries(entries, { ...all, token: 'chat', failed: true })).toHaveLength(1)
  })

  it('names a model by its row, else by what the call said', () => {
    const rows = [{ service: 'ollama', url: 'http://x', group: 'gpu1', id: 'a', model: 'gemma4', label: 'Gemma' }]
    expect(modelNameOf(entry({}), rows, (service) => service)).toBe('Gemma')
    expect(modelNameOf(entry({ row_id: null, model: 'other' }), rows, (service) => service)).toBe('other')
    expect(modelNameOf(entry({ row_id: null, model: null }), rows, (service) => service)).toBe('')
  })

  it('lists the tokens that made the calls, once each', () => {
    expect(tokenNamesOf(entries)).toEqual(['chat', 'index'])
  })
})
