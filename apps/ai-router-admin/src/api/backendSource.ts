import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

/**
 * A Rust source of the backend, for the tests that hold the screen's idea of
 * the router to the router's own: `path` is under `apps/backend-rs`
 * (`router/src/policy.rs`, `core/src/ai_services.rs`). The backend is several
 * crates, and a type moves between them (the kinds of service moved from the
 * router to `rag-core`); a test that reads one fails by naming the path, not
 * by finding nothing to compare and passing.
 *
 * Not a test file: the tests that read the backend import it.
 */
const backendDir = fileURLToPath(new URL('../../../backend-rs/', import.meta.url))

export const backendSource = (path: string): string => {
  let text: string
  try {
    text = readFileSync(`${backendDir}${path}`, 'utf8')
  } catch {
    throw new Error(`apps/backend-rs/${path} is not there: it has moved, and the test that reads it has to follow`)
  }
  if (!text.trim()) throw new Error(`apps/backend-rs/${path} is empty`)
  return text
}

/** The body of a Rust item (`pub enum ServiceKind {`) up to its closing brace at the margin; the item moving away from the file fails the test by name. */
export const itemBody = (source: string, header: string, path: string): string => {
  const rest = source.split(header)[1]
  if (rest === undefined) throw new Error(`apps/backend-rs/${path} has no \`${header}\`: the item has moved, and the test that reads it has to follow`)
  return rest.split('\n}\n')[0]
}
