import { AI_SERVICE_TRAITS } from '@sskrc/ai-router-types/aiSettings'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { Bundle } from '../../api/types'

/**
 * A bundle as the form holds it (ai-router-2026-11-01.md section 6): LLM rows
 * the admin declares to be one model, shown to a caller under one name. `key`
 * is the form's own handle on it, so its name can be typed over.
 */
export interface BundleDraft {
  key: string
  id: string
  label: string
  members: string[]
}

export type BundleProblem = 'blank' | 'repeated' | 'is_a_row' | 'no_members'

export const draftsOf = (bundles: readonly Bundle[]): BundleDraft[] => bundles.map((bundle) => ({ key: bundle.id, id: bundle.id, label: bundle.label ?? '', members: [...bundle.members] }))

/** What is sent: a label left empty is left out. */
export const bundlesOf = (drafts: readonly BundleDraft[]): { id: string; label?: string; members: string[] }[] =>
  drafts.map((draft) => ({ id: draft.id.trim(), ...(draft.label.trim() ? { label: draft.label.trim() } : {}), members: draft.members }))

/** Whether the service is an LLM's (a row of it names a model). */
const isLlmService = (service: string): boolean => AI_SERVICE_TRAITS.some((traits) => traits.service === service && traits.family === 'llm')

/** The rows a bundle may hold: an LLM row with a model, named by its id. */
export const bundleRows = (rows: readonly AiEndpoint[]): AiEndpoint[] => rows.filter((row) => isLlmService(row.service) && Boolean(row.model) && Boolean(row.id))

/**
 * What cannot be saved, by the bundle's key. The router checks the rest
 * (a member that is not an LLM row, a name over its length); these are the ones
 * seen without asking: a name is needed, a bundle's name is not another's and
 * not a row's (a policy lists rows and bundles by one kind of name), and a
 * bundle has a row.
 */
export const problemsOf = (drafts: readonly BundleDraft[], rows: readonly AiEndpoint[]): Record<string, BundleProblem> => {
  const found: Record<string, BundleProblem> = {}
  const rowIds = new Set(rows.map((row) => row.id))
  for (const draft of drafts) {
    const id = draft.id.trim()
    if (!id) found[draft.key] = 'blank'
    else if (drafts.some((other) => other.key !== draft.key && other.id.trim() === id)) found[draft.key] = 'repeated'
    else if (rowIds.has(id)) found[draft.key] = 'is_a_row'
    else if (draft.members.length === 0) found[draft.key] = 'no_members'
  }
  return found
}

/** Whether the drafts differ from what the router has. */
export const isChanged = (drafts: readonly BundleDraft[], saved: readonly Bundle[]): boolean => JSON.stringify(bundlesOf(drafts)) !== JSON.stringify(bundlesOf(draftsOf(saved)))

/** What stops `draft` being saved beside `others`, if anything (the router checks the rest). */
export const problemOf = (draft: BundleDraft, others: readonly BundleDraft[], rows: readonly AiEndpoint[]): BundleProblem | undefined =>
  problemsOf([...others, draft], bundleRows(rows))[draft.key]

/** The list sent for `drafts`, in the shape the router answers. */
export const listOf = (drafts: readonly BundleDraft[]): Bundle[] => bundlesOf(drafts).map((bundle) => ({ id: bundle.id, label: bundle.label ?? null, members: bundle.members }))
