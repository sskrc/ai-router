import { createContext, useContext } from 'react'
import type { AdminApi } from './api/client'

/** What a screen of the signed-in page has: the calls made with the admin's token, and the way out. */
export interface Session {
  api: AdminApi
  signOut: () => void
}

export const SessionContext = createContext<Session | null>(null)

export const useSession = (): Session => {
  const session = useContext(SessionContext)
  if (!session) throw new Error('useSession outside the signed-in page')
  return session
}
