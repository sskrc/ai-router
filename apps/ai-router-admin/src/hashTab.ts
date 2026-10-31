import { useCallback, useSyncExternalStore } from 'react'

/** The screens of the signed-in page, in the order the header lists them. */
export const TABS = ['tokens', 'endpoints', 'bundles', 'arbiter'] as const
export type Tab = (typeof TABS)[number]

const subscribe = (onChange: () => void): (() => void) => {
  window.addEventListener('hashchange', onChange)
  return () => window.removeEventListener('hashchange', onChange)
}

/** `#/endpoints` is the endpoints screen; anything else is the first. The place is the address's fragment: the router serves one page for the whole screen. */
export const tabOf = (hash: string): Tab => TABS.find((tab) => hash === `#/${tab}`) ?? TABS[0]

export const hrefOf = (tab: Tab): string => `#/${tab}`

export const useTab = (): Tab => useSyncExternalStore(subscribe, useCallback(() => tabOf(window.location.hash), []), () => TABS[0])
