/**
 * The admin API's paths, in one table (router/src/admin.rs and
 * window_api.rs). A test reads the router's source and holds this to it, so a
 * path that is not a route there, or a route added there and not here, fails.
 */
export const adminRoutes = {
  tokens: '/admin/tokens',
  token: (id: string) => `/admin/tokens/${encodeURIComponent(id)}`,
  tokenPolicy: (id: string) => `/admin/tokens/${encodeURIComponent(id)}/policy`,
  tokenDisabled: (id: string) => `/admin/tokens/${encodeURIComponent(id)}/disabled`,
  endpoints: '/admin/endpoints',
  unloadEndpoint: '/admin/endpoints/unload',
  renameEndpoint: '/admin/endpoints/rename',
  discoverModels: '/admin/models/discover',
  checkModel: '/admin/models/check',
  bundles: '/admin/bundles',
  arbiter: '/admin/arbiter',
  benchmarks: '/admin/benchmarks',
  docs: '/admin/docs',
  activity: '/admin/activity',
  gpus: '/admin/gpus',
  disabled: '/admin/disabled',
} as const

/** The routes the screen was written for before the router had them (admin-ui-usability-2026-11-20.md, "管理 API の取り決め"): the screen asks, and a router that answers not found is shown as "not known". */
export const AGREED_ROUTES: readonly string[] = ['/admin/activity', '/admin/gpus']

/** The routes as the router writes them (`:id` for a path's variable), for the test. */
export const ROUTE_PATTERNS: readonly string[] = [
  '/admin/tokens',
  '/admin/tokens/:id',
  '/admin/tokens/:id/policy',
  '/admin/tokens/:id/disabled',
  '/admin/endpoints',
  '/admin/endpoints/unload',
  '/admin/endpoints/rename',
  '/admin/models/discover',
  '/admin/models/check',
  '/admin/bundles',
  '/admin/arbiter',
  '/admin/benchmarks',
  '/admin/docs',
  '/admin/disabled',
]
