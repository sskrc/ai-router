import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { AI_ENDPOINT_SERVICES, AI_SERVICE_TRAITS } from '@sskrc/ai-router-types/aiSettings'
import en from '../locales/en.json'
import ja from '../locales/ja.json'
import { CATEGORY_ICONS, CATEGORY_IDS, KINDS, REACHES, categoryOf, iconOfKind, kindInfo, kindsByCategory, placeOf } from './catalog'

const manifest = JSON.parse(readFileSync(new URL('../../../../deploy/ai-services.json', import.meta.url), 'utf8')) as {
  services: { name: string; family: string; runtime?: string }[]
}

describe('the table of kinds', () => {
  it('names every service a row may have, once, as deploy/ai-services.json does', () => {
    const named = KINDS.map((kind) => kind.service)
    expect(new Set(named).size).toBe(named.length)
    expect([...named].sort()).toEqual([...AI_ENDPOINT_SERVICES].sort())
    expect([...named].sort()).toEqual(manifest.services.map((service) => service.name).sort())
    expect(AI_SERVICE_TRAITS.map((traits) => traits.service).sort()).toEqual([...named].sort())
  })

  it('files each kind under a purpose, and every purpose has a kind', () => {
    expect(KINDS.every((kind) => (CATEGORY_IDS as readonly string[]).includes(kind.category))).toBe(true)
    expect(kindsByCategory().map((group) => group.category)).toEqual([...CATEGORY_IDS])
    expect(kindsByCategory().flatMap((group) => group.kinds)).toHaveLength(KINDS.length)
    expect(categoryOf('whisper')).toBe('audio')
    expect(categoryOf('hyperflow')).toBe('video3d')
    expect(categoryOf('something-new')).toBe('other')
  })

  it('gives no two kinds, and no kind and purpose, the same icon', () => {
    const icons = [...KINDS.map((kind) => kind.icon), ...Object.values(CATEGORY_ICONS)]
    expect(new Set(icons).size).toBe(icons.length)
    expect(iconOfKind('ollama')).toBe(kindInfo('ollama')?.icon)
    expect(iconOfKind('something-new')).toBe(CATEGORY_ICONS.other)
  })

  it('says where each kind runs the way the setup does: the ones it installs run here, the others are someone else\'s', () => {
    for (const service of manifest.services) {
      const places = kindInfo(service.name)?.places ?? []
      expect(places.length, service.name).toBeGreaterThan(0)
      expect(places.every((place) => REACHES.includes(place))).toBe(true)
      if (service.runtime) expect(places[0], service.name).toBe('this_machine')
      // `openai` is also a llama-server of this machine, and `ollama` has a runtime; no other engine of someone else's runs here.
      else if (service.name !== 'openai') expect(places, service.name).not.toContain('this_machine')
    }
  })

  it('prefers what the router found of an address to the kind\'s usual place', () => {
    expect(placeOf('whisper', undefined)).toBe('this_machine')
    expect(placeOf('whisper', 'other_node')).toBe('other_node')
    expect(placeOf('anthropic', undefined)).toBe('hosted_api')
    expect(placeOf('something-new', undefined)).toBe('other_node')
  })

  it('has words in both languages for each purpose, kind and place', () => {
    for (const [name, locale] of [['ja', ja], ['en', en]] as const) {
      const kinds = locale.admin.kinds
      for (const id of [...CATEGORY_IDS, 'other'] as const) {
        expect(kinds.categories[id].label, `${name} ${id}`).toBeTruthy()
        expect(kinds.categories[id].meta, `${name} ${id}`).toBeTruthy()
      }
      for (const kind of KINDS) {
        expect(kinds.services[kind.service].label, `${name} ${kind.service}`).toBeTruthy()
        expect(kinds.services[kind.service].meta, `${name} ${kind.service}`).toBeTruthy()
      }
      for (const place of REACHES) expect(kinds.places[place].label, `${name} ${place}`).toBeTruthy()
    }
  })
})
