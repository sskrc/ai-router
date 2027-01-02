import { describe, expect, it, vi } from 'vitest'
import { copyText } from './copy'
import type { CopyEnv } from './copy'

const page = (works: boolean) => {
  const before = { focus: vi.fn() }
  const area = { value: '', style: {}, setAttribute: vi.fn(), focus: vi.fn(), select: vi.fn(), setSelectionRange: vi.fn() }
  const copied: string[] = []
  const body = { appendChild: vi.fn(), removeChild: vi.fn() }
  const document = {
    activeElement: before,
    body,
    createElement: () => area,
    execCommand: () => {
      if (works) copied.push(area.value)
      return works
    },
  } as unknown as NonNullable<CopyEnv['document']>
  return { document, copied, body, area, before }
}

describe('copyText', () => {
  it('uses the clipboard API when there is one', async () => {
    const { document, copied } = page(true)
    const writeText = vi.fn(async () => {})
    expect(await copyText('secret', { clipboard: { writeText }, document })).toBe(true)
    expect(writeText).toHaveBeenCalledWith('secret')
    expect(copied).toEqual([])
  })

  it('copies through a textarea over plain http, where there is no clipboard API, and cleans up', async () => {
    const { document, copied, body, area, before } = page(true)
    expect(await copyText('secret', { clipboard: undefined, document })).toBe(true)
    expect(copied).toEqual(['secret'])
    expect(body.removeChild).toHaveBeenCalledWith(area)
    expect(before.focus).toHaveBeenCalled()
  })

  it('copies through a textarea when the clipboard API refuses', async () => {
    const { document, copied } = page(true)
    expect(await copyText('secret', { clipboard: { writeText: () => Promise.reject(new Error('denied')) }, document })).toBe(true)
    expect(copied).toEqual(['secret'])
  })

  it('says so when neither way works', async () => {
    expect(await copyText('secret', { clipboard: undefined, document: page(false).document })).toBe(false)
  })
})
