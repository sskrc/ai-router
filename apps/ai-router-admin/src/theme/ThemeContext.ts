import { createContext, useContext } from 'react'
import type { ResolvedTheme, ThemePreference } from './theme'

export type ThemeContextValue = {
  /** What the person chose: 'system' follows the OS. */
  preference: ThemePreference
  /** What is actually painted right now. */
  theme: ResolvedTheme
  setPreference: (preference: ThemePreference) => void
  /** Steps to the next theme, leaving 'system' behind. */
  toggleTheme: () => void
}

export const ThemeContext = createContext<ThemeContextValue | null>(null)

const FALLBACK: ThemeContextValue = { preference: 'system', theme: 'dark', setPreference: () => {}, toggleTheme: () => {} }

/** Falls back to a dark, no-op context instead of throwing: a theme is never important enough to blank a page over. */
export const useTheme = (): ThemeContextValue => useContext(ThemeContext) ?? FALLBACK
