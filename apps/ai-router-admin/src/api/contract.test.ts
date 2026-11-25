import { readdirSync, readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { routerSource } from '@sskrc/ai-router-types/testing/routerSource'
import { itemBody } from './itemBody'
import { CLASSES, DOC_GROUPS, SERVICE_KINDS } from './types'
import { AGREED_ROUTES, ROUTE_PATTERNS, adminRoutes } from './routes'
import { emptyPolicy } from '../screens/tokens/policyForm'

/**
 * The screen's idea of the router, held to the router's source: the routes,
 * the policy's fields, the kinds of service. A change on one side that the
 * other did not follow fails here, the way the web app's contract tests hold
 * its API table to the backend's `.route` lines.
 */
const router = (file: string) => routerSource(`router/src/${file}`)

/** The code of a file before its test module. */
const production = (source: string) => source.split(/#\[cfg\(test\)\]\s*mod tests/)[0]

describe('the routes', () => {
  it('are the router admin routes, all of them', () => {
    const found = [...production(router('admin.rs')).matchAll(/\.route\("(\/admin\/[^"]+)"/g), ...production(router('api.rs')).matchAll(/\.route\("(\/admin\/[^"]+)"/g)].map((match) => match[1])
    // The routes agreed for the screen (activity, gpus) may or may not be built yet: the screen asks and takes "not found" as "not known".
    expect([...ROUTE_PATTERNS].sort()).toEqual([...new Set(found)].filter((path) => !AGREED_ROUTES.includes(path)).sort())
  })

  it('are the ones the client builds', () => {
    const built = [adminRoutes.tokens, adminRoutes.token('x'), adminRoutes.tokenPolicy('x'), adminRoutes.tokenDisabled('x'), adminRoutes.endpoints, adminRoutes.unloadEndpoint, adminRoutes.renameEndpoint, adminRoutes.discoverModels, adminRoutes.modelFacts, adminRoutes.bundles, adminRoutes.arbiter, adminRoutes.benchmarks, adminRoutes.docs, adminRoutes.disabled].map((path) => path.replace(/\/x(\/|$)/, '/:id$1'))
    expect(built.sort()).toEqual([...ROUTE_PATTERNS].sort())
  })

  it('name the agreed ones too, which the client builds', () => {
    expect([...AGREED_ROUTES].sort()).toEqual([adminRoutes.activity, adminRoutes.gpus].sort())
  })

  it('escape what a token id might hold', () => {
    expect(adminRoutes.token('a/b')).toBe('/admin/tokens/a%2Fb')
  })
})

describe('the documents', () => {
  it('have the groups the router gives, in its order', () => {
    const source = production(router('admin_docs.rs'))
    const order = /const GROUP_ORDER: \[&str; 3\] = \[([^\]]*)\]/.exec(source)?.[1] ?? ''
    expect([...order.matchAll(/"([\w-]+)"/g)].map((match) => match[1])).toEqual([...DOC_GROUPS])
  })
})

describe('the policy', () => {
  const source = production(router('policy.rs'))

  it('has the fields the form has', () => {
    const body = itemBody(source, 'pub struct Policy {', 'router/src/policy.rs')
    const fields = [...body.matchAll(/^\s{4}pub (\w+):/gm)].map((match) => match[1])
    expect(Object.keys(emptyPolicy()).sort()).toEqual([...fields].sort())
  })

  it('has the kinds of service the screen offers', () => {
    // The kinds are the contract's (`ai-contract`, ai_services.rs): the router's policy names them, and so does the app's table.
    const body = itemBody(routerSource('contract/src/ai_services.rs'), 'pub enum ServiceKind {', 'contract/src/ai_services.rs')
    const kebab = (name: string) => name.replace(/([a-z])([A-Z])/g, '$1-$2').toLowerCase()
    const kinds = [...body.matchAll(/^\s{4}(\w+),/gm)].map((match) => kebab(match[1]))
    expect([...SERVICE_KINDS]).toEqual(kinds)
  })

  it('has the classes the arbiter has, most urgent first', () => {
    const body = itemBody(routerSource('contract/src/lease.rs'), 'pub enum LeaseClass {', 'contract/src/lease.rs')
    const snake = (name: string) => name.replace(/([a-z])([A-Z])/g, '$1_$2').toLowerCase()
    expect([...CLASSES]).toEqual([...body.matchAll(/^\s{4}(\w+),/gm)].map((match) => snake(match[1])))
  })
})

/**
 * What went to the chat server with A1 and A2 of chat-product-split-2026-11-07.md: the screen has no word of it. A token of AI-Router
 * has no tools, no MCP servers, no origins, no confirmation to skip and no short tokens; the key of the short tokens is gone with them.
 */
describe('what went to the chat server', () => {
  const words = ['skip_confirmation', 'session_tokens_per_user', 'cors_origins', 'mcp_servers', 'rotateSessionKey', 'session-key', 'BUILTIN_PROVIDERS', 'toolsOff', 'skipConfirmation', 'corsOrigins', 'mcpServers', 'sessionTokensPerUser']
  const here = new URL('..', import.meta.url).pathname
  const sources = (dir: string): string[] =>
    readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
      const path = `${dir}/${entry.name}`
      if (entry.isDirectory()) return sources(path)
      return /\.(ts|tsx)$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name) ? [path] : []
    })

  it('are named by no code of the screen', () => {
    const found = sources(here).flatMap((file) => words.filter((word) => readFileSync(file, 'utf8').includes(word)).map((word) => `${file.slice(here.length)}: ${word}`))
    expect(found).toEqual([])
  })

  it('have no words in the screen\'s texts', () => {
    for (const language of ['ja', 'en']) {
      const text = JSON.parse(readFileSync(`${here}locales/${language}.json`, 'utf8')) as { admin: { policy: Record<string, unknown>; tokens: Record<string, unknown> } }
      const policy = Object.keys(text.admin.policy)
      for (const key of ['skip', 'sessionTokens', 'providers', 'toolsOff', 'mcp', 'cors']) expect(policy, `${language}: admin.policy.${key}`).not.toContain(key)
      expect(Object.keys((text.admin.policy.sections ?? {}) as object)).toEqual(['access', 'urgency', 'work'])
      expect(Object.keys(text.admin.tokens), `${language}: admin.tokens.skipChip`).not.toContain('skipChip')
    }
  })
})
