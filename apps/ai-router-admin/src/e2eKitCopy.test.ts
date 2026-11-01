import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * `apps/e2e-kit/chrome.mjs` is a copy of the generic half of RAG-System's
 * `apps/frontend-web/e2e/lib.mjs` (the Chrome of the checks and what acts on a
 * page), kept here so that the checks of the AI-Router's packages do not read a
 * file of the other repository. A fix to one has to reach the other, and the
 * two repositories cannot read each other's file, so each holds its own copy to
 * the same fingerprint of the functions below. The same test, with the same
 * list and the same fingerprint, is RAG-System's
 * `apps/frontend-web/src/__tests__/e2eLibCopy.test.ts`.
 *
 * When this fails, the helpers changed here: make the same change to the other
 * repository's copy, then replace the fingerprint in both tests.
 */

const GENERIC = ['sleep', 'launch', 'evaluate', 'waitFor', 'frames', 'boxOf', 'byText', 'byLabel', 'clickAt', 'click', 'dblclick', 'selectRow', 'openRow', 'key', 'wheel', 'shot', 'text', 'stepper', 'save', 'tap', 'tapAt', 'touchDrag', 'pinch', 'doubleTap', 'openTouch']
const FINGERPRINT = 'ff5345c40dea3a76'

/** The top-level declaration of an exported helper: from its line to the next line that starts at the margin. */
const declaration = (text: string, name: string): string => {
  const lines = text.split('\n')
  const start = lines.findIndex((line) => new RegExp(`^export (async )?function ${name}\\b|^export const ${name} =`).test(line))
  if (start < 0) throw new Error(`${name} is not an exported helper of the file: the list above has to follow it`)
  let end = start + 1
  while (end < lines.length && !/^[^\s})\]]/.test(lines[end])) end += 1
  return lines.slice(start, end).join('\n').trimEnd()
}

describe('the browser helpers shared with RAG-System\'s checks', () => {
  it('are the text the copy was made from (change both, then the fingerprint in both tests)', () => {
    const text = readFileSync(fileURLToPath(new URL('../../e2e-kit/chrome.mjs', import.meta.url)), 'utf8')
    const fingerprint = createHash('sha256').update(GENERIC.map((name) => declaration(text, name)).join('\n\n')).digest('hex').slice(0, 16)
    expect(fingerprint).toBe(FINGERPRINT)
  })
})
