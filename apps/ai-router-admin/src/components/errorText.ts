import type { AdminApiError } from '../api/client'

/** The codes the router answers with that the screen has words for. */
export const ERROR_CODES = [
  'invalid_token',
  'admin_required',
  'invalid_policy',
  'invalid_token_request',
  'invalid_endpoints',
  'invalid_bundles',
  'invalid_json',
  'own_token',
  'not_found',
  'internal',
  'unreachable',
] as const

const KNOWN: ReadonlySet<string> = new Set(ERROR_CODES)

/** The translation key of what an error says: its code if the screen knows it, else the plain "unexpected". */
export const errorKey = (error: AdminApiError): string => `admin.errors.${KNOWN.has(error.code) ? error.code : 'unexpected'}`
