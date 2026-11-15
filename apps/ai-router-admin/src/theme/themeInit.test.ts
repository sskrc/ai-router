import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { DEFAULT_THEME, THEMES, THEME_STORAGE_KEY, isThemePreference, nextTheme } from './theme'

/**
 * assets/theme-init.js carries a hand-written copy of the theme table: it stamps `data-theme` before the
 * module graph loads, and nothing importable exists that early. A copy nobody checks drifts (a theme added in
 * theme.ts works after hydration and flashes dark before it), so the table, the order the OS is asked in, the
 * storage key and the fallback are held to the original here. The script is read as text, not run.
 */
const script = readFileSync(fileURLToPath(new URL('../../assets/theme-init.js', import.meta.url)), 'utf8')

/** `var NAME = 'value';` */
const literal = (name: string): string | null => script.match(new RegExp(`var\\s+${name}\\s*=\\s*'([^']*)'`))?.[1] ?? null

/** `var NAME = [['a', 'b'], ...];` */
const pairs = (name: string): string[][] | null => {
  const body = script.match(new RegExp(`var\\s+${name}\\s*=\\s*\\[([\\s\\S]*?)\\];`))?.[1]
  return body === undefined ? null : [...body.matchAll(/\[\s*'([^']*)'\s*,\s*'([^']*)'\s*\]/g)].map((match) => [match[1], match[2]])
}

/** `var NAME = ['a', 'b'];` */
const list = (name: string): string[] | null => {
  const body = script.match(new RegExp(`var\\s+${name}\\s*=\\s*\\[([^\\]]*)\\];`))?.[1]
  return body === undefined ? null : [...body.matchAll(/'([^']*)'/g)].map((match) => match[1])
}

describe('pre-paint theme script', () => {
  it('lists the same themes, in the same order, as theme.ts', () => {
    expect(pairs('THEMES')).toEqual(THEMES.map((theme) => [theme.id, theme.scheme]))
  })

  it('asks the OS about dark before light, as systemTheme does', () => {
    expect(list('SCHEMES')).toEqual(['dark', 'light'])
  })

  it('reads the preference from the same storage key, which is this screen\'s own', () => {
    expect(literal('STORAGE_KEY')).toBe(THEME_STORAGE_KEY)
    expect(THEME_STORAGE_KEY).toBe('ai-router-admin-theme')
  })

  it('falls back to the same theme on silence', () => {
    expect(literal('DEFAULT_THEME')).toBe(DEFAULT_THEME)
  })

  it('stamps the attribute the token blocks key off', () => {
    expect(script).toMatch(/document\.documentElement\.dataset\.theme\s*=/)
  })
})

describe('theme table', () => {
  it('steps to the next theme and wraps', () => {
    expect(nextTheme('dark')).toBe('light')
    expect(nextTheme('light')).toBe('dark')
  })

  it('takes only a theme or "system" as a stored preference', () => {
    expect(['system', 'dark', 'light'].every(isThemePreference)).toBe(true)
    expect(['', 'sepia', null, 3].some(isThemePreference)).toBe(false)
  })
})
