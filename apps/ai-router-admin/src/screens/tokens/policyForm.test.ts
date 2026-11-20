import { describe, expect, it } from 'vitest'
import { PRESETS, draftOf, emptyPolicy, kindOfPolicy, listOf, policyOf, presetPolicy } from './policyForm'
import type { Policy } from '../../api/types'

const wide = (): Policy => ({
  ...emptyPolicy(),
  models: ['*'],
  services: ['llm', 'ocr'],
  external_providers: true,
  default_class: 'user_job',
  max_class: 'user_job',
  concurrency: { interactive: 8, user_job: 3, batch: 1 },
  jobs: true,
  memo: true,
  rate_per_minute: 120,
  admin: true,
})

describe('the policy form', () => {
  it('reads back what it showed', () => {
    for (const policy of [emptyPolicy(), wide()]) {
      const result = policyOf(draftOf(policy))
      expect(result.ok && result.policy).toEqual(policy)
    }
  })

  it('reads a list typed in a box: lines and commas, no blank, no repeat', () => {
    expect(listOf(' a, b\n\nc ,a\n')).toEqual(['a', 'b', 'c'])
    expect(listOf('')).toEqual([])
    const draft = { ...draftOf(emptyPolicy()), models: 'local, cloud\n*' }
    const result = policyOf(draft)
    expect(result.ok && result.policy.models).toEqual(['local', 'cloud', '*'])
  })

  /** The fields of the chat's token went to the chat server (chat-product-split-2026-11-07.md A1, A2): a token of AI-Router has none. */
  it('has none of the chat server\'s fields: neither in the policy nor in the draft', () => {
    const gone = ['tools', 'mcp_servers', 'cors_origins', 'skip_confirmation', 'session_tokens_per_user']
    expect(Object.keys(emptyPolicy()).filter((field) => gone.includes(field))).toEqual([])
    const draft = ['providers', 'toolsOff', 'mcpServers', 'corsOrigins', 'skipConfirmation', 'sessionTokensPerUser']
    expect(Object.keys(draftOf(emptyPolicy())).filter((field) => draft.includes(field))).toEqual([])
    const result = policyOf(draftOf(emptyPolicy()))
    expect(result.ok && Object.keys(result.policy).filter((field) => gone.includes(field))).toEqual([])
  })

  it('lists the services in the router order whatever order they were chosen in', () => {
    const result = policyOf({ ...draftOf(emptyPolicy()), services: ['music', 'llm', 'ocr'] })
    expect(result.ok && result.policy.services).toEqual(['llm', 'ocr', 'music'])
  })

  it('names each field that is not a whole number', () => {
    const draft = draftOf(emptyPolicy())
    const result = policyOf({ ...draft, concurrency: { ...draft.concurrency, batch: '1.5' }, ratePerMinute: '' })
    expect(result).toEqual({
      ok: false,
      problems: { 'concurrency.batch': 'whole_number', ratePerMinute: 'whole_number' },
    })
  })

  it('refuses a default class more urgent than the most the token may ask for', () => {
    const draft = draftOf(emptyPolicy())
    expect(policyOf({ ...draft, defaultClass: 'interactive', maxClass: 'batch' })).toEqual({ ok: false, problems: { defaultClass: 'class_order' } })
    expect(policyOf({ ...draft, defaultClass: 'batch', maxClass: 'interactive' }).ok).toBe(true)
  })

  it('starts a token from a preset that the form reads back, and knows which preset a policy is', () => {
    for (const preset of PRESETS) {
      const policy = presetPolicy(preset)
      const result = policyOf(draftOf(policy))
      expect(result.ok && result.policy, preset).toEqual(policy)
      expect(kindOfPolicy(policy), preset).toBe(preset)
    }
    expect(presetPolicy('index')).toMatchObject({ jobs: false, memo: false, max_class: 'batch' })
    expect(presetPolicy('app')).toMatchObject({ jobs: true, memo: true, admin: false })
    expect(kindOfPolicy({ ...presetPolicy('app'), services: ['llm', 'ocr'] })).toBe('custom')
    expect(kindOfPolicy(emptyPolicy())).toBe('custom')
  })
})
