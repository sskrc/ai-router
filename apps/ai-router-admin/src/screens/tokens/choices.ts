import type { Choice } from './ModelChoice'

/**
 * The models a token may be allowed: each model of the table (named by its row id, which is what a policy lists), then the
 * model sets.
 */
const choicesFor = (
  models: readonly { id: string; label: string; meta: string }[],
  sets: readonly { id: string; label: string; meta: string }[],
): Choice[] => [...models.map((model) => ({ ...model, set: false })), ...sets.map((set) => ({ ...set, set: true }))]

export default choicesFor
