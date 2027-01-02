import { useCallback, useEffect, useRef, useState } from 'react'

/** What copying needs from the page; tests hand in stand-ins. */
export interface CopyEnv {
  clipboard?: { writeText: (text: string) => Promise<void> }
  document?: Pick<Document, 'createElement' | 'execCommand' | 'activeElement'> & { body: Pick<HTMLElement, 'appendChild' | 'removeChild'> }
}

const browserEnv = (): CopyEnv => ({
  clipboard: typeof navigator === 'undefined' ? undefined : navigator.clipboard,
  document: typeof document === 'undefined' ? undefined : document,
})

/**
 * The way that works without the async clipboard (a page served over plain http from another machine is not a secure
 * context, so `navigator.clipboard` is missing): a textarea off to the side, selected, and `execCommand('copy')`.
 * Focus goes back to where it was.
 */
export const copyWithTextarea = (text: string, doc: NonNullable<CopyEnv['document']>): boolean => {
  const area = doc.createElement('textarea')
  area.value = text
  area.setAttribute('readonly', '')
  area.setAttribute('aria-hidden', 'true')
  area.style.position = 'fixed'
  area.style.top = '0'
  area.style.left = '-9999px'
  area.style.opacity = '0'
  const before = doc.activeElement as HTMLElement | null
  doc.body.appendChild(area)
  try {
    area.focus()
    area.select()
    area.setSelectionRange(0, text.length)
    return doc.execCommand('copy')
  } catch {
    return false
  } finally {
    doc.body.removeChild(area)
    before?.focus?.()
  }
}

/** Puts `text` on the clipboard: the clipboard API when there is one and it agrees, else the textarea. True when one worked. */
export const copyText = async (text: string, env: CopyEnv = browserEnv()): Promise<boolean> => {
  if (env.clipboard) {
    try {
      await env.clipboard.writeText(text)
      return true
    } catch {
      // Refused (no permission, no focus): the textarea is tried next.
    }
  }
  return env.document ? copyWithTextarea(text, env.document) : false
}

export type CopyState = 'idle' | 'copied' | 'failed'

/** How long "copied" stays on a button. */
export const COPY_FEEDBACK_MS = 2200

/** A copy button's state: `copy(text)` tries and answers whether it worked, and the state says so for a moment. */
export const useCopy = (): { state: CopyState; copy: (text: string) => Promise<boolean> } => {
  const [state, setState] = useState<CopyState>('idle')
  const timer = useRef<number | undefined>(undefined)
  useEffect(() => () => window.clearTimeout(timer.current), [])
  const copy = useCallback(async (text: string) => {
    const ok = await copyText(text)
    setState(ok ? 'copied' : 'failed')
    window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => setState('idle'), COPY_FEEDBACK_MS)
    return ok
  }, [])
  return { state, copy }
}
