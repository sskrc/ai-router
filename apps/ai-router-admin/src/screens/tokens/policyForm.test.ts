import { describe, expect, it } from 'vitest'
import { draftOf, emptyPolicy, listOf, policyOf } from './policyForm'
import type { Policy } from '../../api/types'

const wide = (): Policy => ({
  ...emptyPolicy(),
  models: ['*'],
  services: ['llm', 'ocr'],
  external_providers: true,
  default_class: 'user_job',
  max_class: 'user_job',
  concurrency: { interactive: 8, user_job: 3, batch: 1 },
  files_bytes: 100 * 1024 * 1024,
  files_ttl_seconds: 7200,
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

  it('keeps a size that is not a whole number of MiB exactly', () => {
    const policy = { ...emptyPolicy(), files_bytes: 1536 * 1024 }
    expect(draftOf(policy).filesMb).toBe('1.5')
    const result = policyOf(draftOf(policy))
    expect(result.ok && result.policy.files_bytes).toBe(1536 * 1024)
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
    const result = policyOf({ ...draft, concurrency: { ...draft.concurrency, batch: '1.5' }, ratePerMinute: '', filesTtlSeconds: '-3', filesMb: 'x' })
    expect(result).toEqual({
      ok: false,
      problems: { 'concurrency.batch': 'whole_number', ratePerMinute: 'whole_number', filesTtlSeconds: 'whole_number', filesMb: 'whole_number' },
    })
  })

  it('refuses a default class more urgent than the most the token may ask for', () => {
    const draft = draftOf(emptyPolicy())
    expect(policyOf({ ...draft, defaultClass: 'interactive', maxClass: 'batch' })).toEqual({ ok: false, problems: { defaultClass: 'class_order' } })
    expect(policyOf({ ...draft, defaultClass: 'batch', maxClass: 'interactive' }).ok).toBe(true)
  })
})
