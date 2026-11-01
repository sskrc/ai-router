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
  tools: { providers: { 'builtin:web': true, 'builtin:code': false, 'mcp:docs': true }, tools: { run_code: false } },
  mcp_servers: ['docs'],
  files_bytes: 100 * 1024 * 1024,
  files_ttl_seconds: 7200,
  rate_per_minute: 120,
  cors_origins: ['https://app.example.com'],
  admin: true,
  skip_confirmation: true,
  session_tokens_per_user: 8,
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
    const draft = { ...draftOf(emptyPolicy()), models: 'local, cloud\n*', toolsOff: 'run_code\nhttp_request', mcpServers: 'docs\ndocs' }
    const result = policyOf(draft)
    expect(result.ok && result.policy.models).toEqual(['local', 'cloud', '*'])
    expect(result.ok && result.policy.tools.tools).toEqual({ run_code: false, http_request: false })
    expect(result.ok && result.policy.mcp_servers).toEqual(['docs'])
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

  it('switches a tool off and leaves a tool that was only named as on', () => {
    const policy = { ...emptyPolicy(), tools: { providers: {}, tools: { a: false, b: true } } }
    const result = policyOf(draftOf(policy))
    expect(result.ok && result.policy.tools.tools).toEqual({ a: false })
  })
})
