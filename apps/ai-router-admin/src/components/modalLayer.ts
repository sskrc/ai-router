import { useCallback, useRef } from 'react'
import type { KeyboardEvent } from 'react'
import { isImeComposing } from './ime'

/**
 * A modal dialog keeps the rest of the page out of reach while it is open.
 *
 * `aria-modal="true"` only tells assistive technology to stop reading outside the dialog; Tab and the pointer
 * still went to the page behind it. While a dialog is open, the page's root (`#root`) and any dialog opened
 * before it carry `inert`, focus goes into the dialog and comes back to where it was when the dialog closes,
 * and Escape closes it.
 *
 * Dialogs are drawn into `<body>` (see `Dialog`), so what is underneath is the body's other children, except
 * a backdrop, which sits next to the card and still has to take the click that closes it. Dialogs can close
 * in any order, so `inert` is counted per element (`data-inert-count`) and taken off when the last dialog
 * that wanted it closes. An element that was inert before any dialog opened is left alone.
 */

const COUNT = 'data-inert-count'

const underneath = (dialog: HTMLElement): Element[] =>
  Array.from(dialog.ownerDocument.body.children).filter((sibling) => sibling !== dialog && (sibling.id === 'root' || sibling.matches('[aria-modal="true"]')))

/** Opens a layer for `dialog`; the returned function closes it. */
export const openModalLayer = (dialog: HTMLElement): (() => void) => {
  const { ownerDocument: document } = dialog
  const returnFocus = document.activeElement instanceof HTMLElement && !dialog.contains(document.activeElement) ? document.activeElement : null
  const owned: Element[] = []
  for (const element of underneath(dialog)) {
    const count = Number(element.getAttribute(COUNT)) || 0
    if (count === 0) {
      if (element.hasAttribute('inert')) continue
      element.setAttribute('inert', '')
    }
    element.setAttribute(COUNT, String(count + 1))
    owned.push(element)
  }
  // The dialog itself is `tabindex="-1"`: focusable by script and by a click on its text, not by Tab.
  if (!dialog.hasAttribute('tabindex')) dialog.setAttribute('tabindex', '-1')
  if (!dialog.contains(document.activeElement)) dialog.focus({ preventScroll: true })

  // Focus that goes nowhere (a Tab past the last control, the focused element taken away with its content, a
  // click on a backdrop) lands on `<body>`, where Escape is not heard: put it back on the dialog while this is
  // the top one. A move to another element has a `relatedTarget` and is left alone.
  const isTop = () => Array.from(document.body.children).filter((child) => child.matches('[aria-modal="true"]')).pop() === dialog
  const keepFocus = () => {
    const active = document.activeElement
    if ((!active || active === document.body) && dialog.isConnected && isTop()) dialog.focus({ preventScroll: true })
  }
  const watch = new MutationObserver(keepFocus)
  watch.observe(dialog, { childList: true, subtree: true })
  const onFocusOut = (event: FocusEvent) => {
    if (event.relatedTarget === null) queueMicrotask(() => { if (document.hasFocus()) keepFocus() })
  }
  dialog.addEventListener('focusout', onFocusOut)

  let closed = false
  return () => {
    if (closed) return
    closed = true
    watch.disconnect()
    dialog.removeEventListener('focusout', onFocusOut)
    for (const element of owned) {
      const count = (Number(element.getAttribute(COUNT)) || 1) - 1
      if (count > 0) {
        element.setAttribute(COUNT, String(count))
      } else {
        element.removeAttribute(COUNT)
        element.removeAttribute('inert')
      }
    }
    // Back to where focus was, unless the person has since put it somewhere outside the dialog on purpose.
    const active = document.activeElement
    const focusWasInDialog = !active || active === document.body || dialog.contains(active)
    if (focusWasInDialog && returnFocus?.isConnected && !returnFocus.closest('[inert]')) returnFocus.focus({ preventScroll: true })
  }
}

/**
 * `{ layerRef, onKeyDown }` for the element that carries `role="dialog"` and `aria-modal="true"`: give both
 * to it. The dialog is open exactly while that element is mounted. Escape closes it (not while an input method
 * is composing, and not a repeat of a key held down), and no key typed in it goes further up. A menu inside
 * the dialog that takes Escape for itself stops it before it gets here.
 */
export const useModalLayer = <T extends HTMLElement = HTMLElement>(onEscape: () => void) => {
  const close = useRef<(() => void) | null>(null)
  const layerRef = useCallback((element: T | null) => {
    close.current?.()
    close.current = null
    if (!element) return undefined
    const closeThis = openModalLayer(element)
    close.current = closeThis
    return () => {
      if (close.current !== closeThis) return
      close.current = null
      closeThis()
    }
  }, [])
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    event.stopPropagation()
    if (event.key !== 'Escape' || isImeComposing(event)) return
    event.preventDefault()
    if (!event.repeat) onEscape()
  }
  return { layerRef, onKeyDown }
}
