/**
 * The admin API's paths, in one table (router/src/admin.rs and
 * window_api.rs). A test reads the router's source and holds this to it, so a
 * path that is not a route there, or a route added there and not here, fails.
 */
export const adminRoutes = {
  tokens: '/admin/tokens',
  token: (id: string) => `/admin/tokens/${encodeURIComponent(id)}`,
  tokenPolicy: (id: string) => `/admin/tokens/${encodeURIComponent(id)}/policy`,
  rotateSessionKey: '/admin/session-key/rotate',
  endpoints: '/admin/endpoints',
  bundles: '/admin/bundles',
  arbiter: '/admin/arbiter',
} as const

/** The routes as the router writes them (`:id` for a path's variable), for the test. */
export const ROUTE_PATTERNS: readonly string[] = [
  '/admin/tokens',
  '/admin/tokens/:id',
  '/admin/tokens/:id/policy',
  '/admin/session-key/rotate',
  '/admin/endpoints',
  '/admin/bundles',
  '/admin/arbiter',
]
