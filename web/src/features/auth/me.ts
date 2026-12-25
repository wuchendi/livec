import { useQuery } from '@tanstack/react-query'
import { http } from '@/shared/lib/http'
import { useSession } from '@/shared/lib/session'

export type Role = 'viewer' | 'streamer' | 'admin'

export const ROLE_LABELS: Record<Role, string> = {
  viewer: '观众',
  streamer: '主播',
  admin: '管理员',
}

export interface Me {
  id: string
  username: string
  role: Role
}

/** The signed-in user; nothing while signed out. */
export function useMeQuery() {
  const token = useSession((session) => session.token)
  return useQuery({
    queryKey: ['me', token],
    queryFn: () => http<Me>('GET', '/me'),
    enabled: token !== '',
    // Notices a changed role or an ended session
    refetchInterval: 60_000,
  })
}

/** The signed-in user, for everything inside the `LoginGate`. */
export const useMe = () => useMeQuery().data!
