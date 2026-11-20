import { useCallback, useSyncExternalStore } from 'react'

/** The screens of the signed-in page, in the order the navigation lists them. The first is where the page opens. */
export const TABS = ['status', 'models', 'tokens', 'activity', 'benchmark', 'docs'] as const

/** The ones the navigation lists first; the rest are the tools under them. */
export const MAIN_TABS: readonly Tab[] = ['status', 'models', 'tokens', 'activity']
export type Tab = (typeof TABS)[number]

const subscribe = (onChange: () => void): (() => void) => {
  window.addEventListener('hashchange', onChange)
  return () => window.removeEventListener('hashchange', onChange)
}

/**
 * `#/models` is the models screen; anything else, an old `#/arbiter` or `#/dashboard` link included, is the status screen. The place
 * is the address's fragment: the router serves one page for the whole screen. The docs screen names its page and heading
 * after its own tab (`#/docs/openai`, `#/docs/openai/<heading>`); the models screen takes `#/models/add/<kind>` (the
 * screen opens its add step for that kind and writes its own address back). No other screen has anything after its name.
 */
export const tabOf = (hash: string): Tab =>
  TABS.find((tab) => hash === `#/${tab}` || (tab === 'docs' && hash.startsWith('#/docs/')) || (tab === 'models' && addKindOf(hash) !== undefined)) ?? TABS[0]

const ADD_PREFIX = '#/models/add/'

/** The address that opens the models screen with the "add a model" step for one kind already done (the docs' "add this kind"). */
export const addKindHref = (service: string): string => `${ADD_PREFIX}${encodeURIComponent(service)}`

/** The kind an `#/endpoints/add/<service>` address names; nothing for any other address. */
export const addKindOf = (hash: string): string | undefined => {
  if (!hash.startsWith(ADD_PREFIX)) return undefined
  try {
    return decodeURIComponent(hash.slice(ADD_PREFIX.length)) || undefined
  } catch {
    return undefined
  }
}

export const hrefOf = (tab: Tab): string => `#/${tab}`

export const useTab = (): Tab => useSyncExternalStore(subscribe, useCallback(() => tabOf(window.location.hash), []), () => TABS[0])
