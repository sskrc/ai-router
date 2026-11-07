import { describe, expect, it } from 'vitest'
import { routerSource } from '@sskrc/ai-router-types/testing/routerSource'
import { itemBody } from './itemBody'
import { BUILTIN_PROVIDERS, CLASSES, SERVICE_KINDS } from './types'
import { ROUTE_PATTERNS, adminRoutes } from './routes'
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
    expect([...ROUTE_PATTERNS].sort()).toEqual([...new Set(found)].sort())
  })

  it('are the ones the client builds', () => {
    const built = [adminRoutes.tokens, adminRoutes.token('x'), adminRoutes.tokenPolicy('x'), adminRoutes.rotateSessionKey, adminRoutes.endpoints, adminRoutes.bundles, adminRoutes.arbiter].map((path) => path.replace(/\/x(\/|$)/, '/:id$1'))
    expect(built.sort()).toEqual([...ROUTE_PATTERNS].sort())
  })

  it('escape what a token id might hold', () => {
    expect(adminRoutes.token('a/b')).toBe('/admin/tokens/a%2Fb')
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

  it('has the built-in providers the screen offers', () => {
    const line = source.match(/BUILTIN_PROVIDERS: \[&str; \d+\] = \[([^\]]+)\]/)?.[1] ?? ''
    expect([...BUILTIN_PROVIDERS]).toEqual([...line.matchAll(/"(\w+)"/g)].map((match) => match[1]))
  })

  it('has the classes the arbiter has, most urgent first', () => {
    const body = itemBody(routerSource('contract/src/lease.rs'), 'pub enum LeaseClass {', 'contract/src/lease.rs')
    const snake = (name: string) => name.replace(/([a-z])([A-Z])/g, '$1_$2').toLowerCase()
    expect([...CLASSES]).toEqual([...body.matchAll(/^\s{4}(\w+),/gm)].map((match) => snake(match[1])))
  })
})
