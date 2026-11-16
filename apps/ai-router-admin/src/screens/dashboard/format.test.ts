import { describe, expect, it } from 'vitest'
import { emptyPolicy } from '../tokens/policyForm'
import { bytesText, spanText, tokenNameOf } from './arbiterView'

describe('the arbiter view', () => {
  it('writes a size at the unit that reads best', () => {
    expect(bytesText(12_348_030_976)).toBe('12 GiB')
    expect(bytesText(3_149_597_244)).toBe('2.9 GiB')
    expect(bytesText(512 * 1024 ** 2)).toBe('512 MiB')
    expect(bytesText(1.5 * 1024 ** 2)).toBe('1.5 MiB')
    expect(bytesText(2048)).toBe('2 KiB')
    expect(bytesText(0)).toBe('0 KiB')
  })

  it('writes a span of seconds', () => {
    expect([0, 45, 60, 65, 3599, 3600, 7380].map(spanText)).toEqual(['0s', '45s', '1m 00s', '1m 05s', '59m 59s', '1h 00m', '2h 03m'])
    expect(spanText(-5)).toBe('0s')
  })

  it('names a token by its name, or by its id when the list has no such token', () => {
    const tokens = [{ id: 'abc', name: 'RAG-System', created_at: 0, revoked_at: null, policy: emptyPolicy() }]
    expect(tokenNameOf(tokens, 'abc')).toBe('RAG-System')
    expect(tokenNameOf(tokens, 'zzz')).toBe('zzz')
    expect(tokenNameOf(undefined, 'abc')).toBe('abc')
  })
})
