/**
 * The admin's token, kept for this tab only (`sessionStorage`): closing the tab
 * signs out, and no other tab or script of another origin can read it. Every
 * read and write is guarded: a private window or blocked site data throws,
 * and the screen must still work for the tab that is open.
 */
const KEY = 'ai-router-admin-token'

export const readToken = (): string | null => {
  try {
    return sessionStorage.getItem(KEY)
  } catch {
    return null
  }
}

export const writeToken = (token: string | null): void => {
  try {
    if (token === null) sessionStorage.removeItem(KEY)
    else sessionStorage.setItem(KEY, token)
  } catch {
    // Kept in memory for this page all the same.
  }
}
