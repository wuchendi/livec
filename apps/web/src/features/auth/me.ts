import { useQuery } from '@tanstack/react-query'
import { createContext, use } from 'react'
import { HttpError, http } from '@/shared/lib/http'
import { ME_KEY } from '@/shared/lib/query-client'

/** What an account can have. */
export type AccountRole = 'viewer' | 'streamer' | 'admin'
/** A guest is only in one meeting and has no account. */
export type Role = AccountRole | 'guest'

export const ACCOUNT_ROLE_LABELS: Record<AccountRole, string> = {
  viewer: '观众',
  streamer: '主播',
  admin: '管理员',
}
export const ROLE_LABELS: Record<Role, string> = {
  ...ACCOUNT_ROLE_LABELS,
  guest: '访客',
}

export interface Me {
  id: string
  username: string
  role: Role
  /** Whether this installation offers co-hosting. */
  cohost: boolean
}

async function fetchMe(): Promise<Me | null> {
  try {
    return await http<Me>('GET', '/me')
  } catch (error) {
    if (error instanceof HttpError && error.code === 'signed_out') return null
    throw error
  }
}

/** The signed-in user, or null. The session is a cookie that scripts cannot read, so only the service knows. */
export const useMeQuery = () =>
  useQuery({
    queryKey: ME_KEY,
    queryFn: fetchMe,
    // Notices a changed role or an ended session
    refetchInterval: ({ state }) => (state.data ? 60_000 : false),
  })

/** Set by the `LoginGate`, and by a meeting for its guest; null only on the pages for guests. */
export const MeContext = createContext<Me | null>(null)

/** The signed-in user or the guest of a meeting, for everything that others never see. */
export const useMe = () => use(MeContext)!

/** The signed-in user, or null for a guest. */
export const useMeOrGuest = () => use(MeContext)
