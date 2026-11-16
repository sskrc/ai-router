import { useCallback, useSyncExternalStore } from 'react'

/** The screens of the signed-in page, in the order the navigation lists them. The first is where the page opens. */
export const TABS = ['dashboard', 'endpoints', 'bundles', 'tokens', 'docs', 'benchmark'] as const
export type Tab = (typeof TABS)[number]

const subscribe = (onChange: () => void): (() => void) => {
  window.addEventListener('hashchange', onChange)
  return () => window.removeEventListener('hashchange', onChange)
}

/**
 * `#/endpoints` is the backends screen; anything else, an old `#/arbiter` link included, is the dashboard. The place
 * is the address's fragment: the router serves one page for the whole screen. The docs screen names its page and heading
 * after its own tab (`#/docs/openai`, `#/docs/openai/<heading>`); the backends screen takes `#/endpoints/add/<kind>` (the
 * screen opens its add step for that kind and writes its own address back). No other screen has anything after its name.
 */
export const tabOf = (hash: string): Tab =>
  TABS.find((tab) => hash === `#/${tab}` || (tab === 'docs' && hash.startsWith('#/docs/')) || (tab === 'endpoints' && addKindOf(hash) !== undefined)) ?? TABS[0]

const ADD_PREFIX = '#/endpoints/add/'

/** The address that opens the backends screen with the "add a backend" step for one kind already done (the docs' "add this kind"). */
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
