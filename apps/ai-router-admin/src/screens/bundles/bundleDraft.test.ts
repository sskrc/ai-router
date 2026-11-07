import { describe, expect, it } from 'vitest'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { bundleRows, bundlesOf, draftsOf, isChanged, problemsOf } from './bundleDraft'

const row = (id: string, service: string, model?: string): AiEndpoint => ({ id, service, url: `http://127.0.0.1/${id}`, group: 'gpu1', ...(model ? { model } : {}) })

describe('the bundle form', () => {
  const rows = [row('local', 'ollama', 'gemma4'), row('cloud', 'openai', 'gemma4'), row('ocr', 'yomitoku'), row('bare', 'ollama')]

  it('offers the LLM rows that have a model', () => {
    expect(bundleRows(rows).map((one) => one.id)).toEqual(['local', 'cloud'])
  })

  it('sends a trimmed name and leaves an empty label out', () => {
    const drafts = draftsOf([{ id: 'gemma', label: null, members: ['local'] }, { id: 'b', label: 'B', members: ['cloud'] }])
    drafts[0].id = ' gemma4 '
    expect(bundlesOf(drafts)).toEqual([{ id: 'gemma4', members: ['local'] }, { id: 'b', label: 'B', members: ['cloud'] }])
  })

  it('says what cannot be saved, bundle by bundle', () => {
    const drafts = draftsOf([
      { id: 'a', label: null, members: ['local'] },
      { id: 'a ', label: null, members: ['cloud'] },
      { id: 'local', label: null, members: ['cloud'] },
      { id: 'empty', label: null, members: [] },
      { id: ' ', label: null, members: ['cloud'] },
      { id: 'fine', label: null, members: ['cloud'] },
    ]).map((draft, index) => ({ ...draft, key: String(index) }))
    expect(problemsOf(drafts, bundleRows(rows))).toEqual({ '0': 'repeated', '1': 'repeated', '2': 'is_a_row', '3': 'no_members', '4': 'blank' })
  })

  it('knows when nothing was changed', () => {
    const saved = [{ id: 'gemma', label: 'Gemma', members: ['local', 'cloud'] }]
    expect(isChanged(draftsOf(saved), saved)).toBe(false)
    const edited = draftsOf(saved)
    edited[0].members = ['local']
    expect(isChanged(edited, saved)).toBe(true)
    expect(isChanged([], saved)).toBe(true)
  })
})
