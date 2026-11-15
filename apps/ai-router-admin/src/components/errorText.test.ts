import { describe, expect, it } from 'vitest'
import { AdminApiError } from '../api/client'
import { reasonsOf } from './errorText'

describe('the reasons of a refused table', () => {
  const detail = (...reasons: string[]) => `the endpoint table is not usable: ${reasons.join('; ')}`

  it('are the ones the screen has words for, each with its field', () => {
    const error = new AdminApiError(400, 'invalid_endpoints', detail(
      '{"field":"ai_endpoints.2.url","code":"needs_private_address"}',
      '{"field":"ai_endpoints.3.group","code":"group_of_its_own"}',
      '{"field":"ai_endpoints.4.url","code":"needs_private_address"}',
    ))
    expect(reasonsOf(error)).toEqual([
      { key: 'admin.reasons.needs_private_address', field: 'ai_endpoints.2.url' },
      { key: 'admin.reasons.needs_private_address', field: 'ai_endpoints.4.url' },
    ])
  })

  it('are none when the router gave no detail or one that is not a reason', () => {
    expect(reasonsOf(new AdminApiError(400, 'invalid_endpoints'))).toEqual([])
    expect(reasonsOf(new AdminApiError(400, 'invalid_endpoints', 'row 0: unknown field'))).toEqual([])
  })
})
