import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { ActivityEntry } from '../../api/types'
import { rowName } from '../endpoints/editor/endpointRows'

/** The entries a person asked to see: only the failed ones, one model's, one token's. A filter left empty keeps everything. */
export const filterEntries = (entries: readonly ActivityEntry[], filter: { failed: boolean; rowId: string; token: string }): ActivityEntry[] =>
  entries.filter((entry) => (!filter.failed || entry.error !== null || entry.status >= 400) && (!filter.rowId || entry.row_id === filter.rowId) && (!filter.token || entry.token_name === filter.token))

/** Whether a call ended well: no error and a status under 400. */
export const succeeded = (entry: ActivityEntry): boolean => entry.error === null && entry.status < 400

/** What a call asked for, by the name the person knows (the model's name), else what the call itself said. */
export const modelNameOf = (entry: ActivityEntry, rows: readonly AiEndpoint[], labelOf: (service: string) => string): string => {
  const row = entry.row_id ? rows.find((one) => one.id === entry.row_id) : undefined
  return row ? rowName(row, labelOf(row.service)) : (entry.model ?? '')
}

/** The names a token filter offers: the tokens that made the calls shown, once each, in the order they first appear. */
export const tokenNamesOf = (entries: readonly ActivityEntry[]): string[] => [...new Set(entries.flatMap((entry) => (entry.token_name ? [entry.token_name] : [])))]
