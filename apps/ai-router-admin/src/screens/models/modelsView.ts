import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { normalUrl } from '../endpoints/editor/serverModel'

/** What the models screen decides about a removal before it saves. Plain functions, tested apart from the drawing. */

/**
 * Whether taking `removed` out of the table loses a key the router holds: a saved key (`""`) is kept only for a row
 * of the same address, so a server whose every row goes takes its key with it, and so does it to an undo.
 */
export const losesKey = (removed: readonly AiEndpoint[], next: readonly AiEndpoint[]): boolean =>
  removed.some((row) => row.api_key === '' && !next.some((other) => other.api_key === '' && other.service === row.service && normalUrl(other.url) === normalUrl(row.url)))

/** Whether the removal can be taken back by saving the old table: not when a key was in it (the router holds it by the row). */
export const undoable = (removed: readonly AiEndpoint[]): boolean => !removed.some((row) => row.api_key === '')
