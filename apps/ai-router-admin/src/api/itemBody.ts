/**
 * The body of a Rust item (`pub enum ServiceKind {`) up to its closing brace
 * at the margin; the item moving away from the file fails the test by name.
 * `source` is a file read through the AI types' `routerSource`, `path` its place
 * under the router's `apps/backend-rs` for the message.
 */
export const itemBody = (source: string, header: string, path: string): string => {
  const rest = source.split(header)[1]
  if (rest === undefined) throw new Error(`apps/backend-rs/${path} has no \`${header}\`: the item has moved, and the test that reads it has to follow`)
  return rest.split('\n}\n')[0]
}
