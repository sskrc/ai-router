import { describe, expect, it } from 'vitest'
import { TABS, addKindHref, addKindOf, hrefOf, tabOf } from './hashTab'

describe('the place in the address', () => {
  it('opens the status screen, and an address nobody knows (an old #/arbiter or #/dashboard too) is the status screen', () => {
    expect(TABS[0]).toBe('status')
    for (const hash of ['', '#', '#/', '#/arbiter', '#/dashboard', '#/endpoints', '#/bundles', '#/nothing', '#/models/extra']) expect(tabOf(hash)).toBe('status')
  })

  it('finds each screen by the address it writes for itself', () => {
    for (const tab of TABS) expect(tabOf(hrefOf(tab))).toBe(tab)
    expect(hrefOf('models')).toBe('#/models')
  })

  it('lets the docs screen name its page and heading after its own tab, and no other screen', () => {
    for (const hash of ['#/docs', '#/docs/openai', '#/docs/openai/%E8%A6%8B%E5%87%BA%E3%81%97']) expect(tabOf(hash)).toBe('docs')
    for (const hash of ['#/docsx', '#/tokens/openai', '#/docs.']) expect(tabOf(hash)).not.toBe('docs')
  })

  it('opens the models screen with the add step for a kind, and for no other address', () => {
    expect(tabOf(addKindHref('openai'))).toBe('models')
    expect(addKindOf(addKindHref('image-gen'))).toBe('image-gen')
    for (const hash of ['#/models', '#/models/add/', '#/models/add/%E0%A4%A', '#/docs/openai']) expect(addKindOf(hash)).toBeUndefined()
    expect(tabOf('#/models/add/')).toBe('status')
  })
})
