import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import type { Me } from '@/features/auth/me'
import { http } from '@/shared/lib/http'

export interface MeetingEntry {
  id: string
  name: string
  /** Username; null after the account is deleted. */
  creator: string | null
  has_password: boolean
  /** How many are there now. */
  people: number
}

export interface Meeting {
  id: string
  name: string
  /** Whether this person has to enter the password first. */
  needs_password: boolean
  /** The user or guest who asks; null until somebody without an account enters a name. */
  me: Pick<Me, 'id' | 'username' | 'role'> | null
}

export interface Person {
  id: string
  name: string
  is_removable: boolean
  /** Without an account. */
  is_guest: boolean
}

/** What happens in a meeting now, for those who are there. */
export interface Session {
  host_id: string
  is_locked: boolean
  /** Who shares a screen. */
  screen_id: string | null
  /** Who came first is first. */
  people: Person[]
}

const KEY = ['meetings']

/** Own meetings, or all of them for admins. */
export const useMeetingsQuery = () =>
  useQuery({
    queryKey: [...KEY, 'list'],
    queryFn: () => http<MeetingEntry[]>('GET', '/meetings'),
    refetchInterval: 5000,
  })

/** Read again only on request, so that a change does not interrupt who is in the meeting. */
export const useMeetingQuery = (id: string) =>
  useQuery({
    queryKey: [...KEY, id],
    queryFn: () => http<Meeting>('GET', `/meetings/${id}`),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 0,
  })

function useMeetingMutation<Input, Output>(
  mutationFn: (input: Input) => Promise<Output>,
) {
  const client = useQueryClient()
  return useMutation({
    mutationFn,
    onSettled: () => client.invalidateQueries({ queryKey: KEY }),
  })
}

export interface MeetingValues {
  name: string
  /** Null removes it; missing when it stays the same or there is none. */
  password?: string | null
}

export const useCreateMeetingMutation = () =>
  useMeetingMutation((meeting: MeetingValues) =>
    http<{ id: string }>('POST', '/meetings', meeting),
  )
export const useUpdateMeetingMutation = () =>
  useMeetingMutation(({ id, ...change }: { id: string } & MeetingValues) =>
    http('PATCH', `/meetings/${id}`, change),
  )
export const useDeleteMeetingMutation = () =>
  useMeetingMutation((id: string) => http('DELETE', `/meetings/${id}`))

/** Takes part without an account. A cookie keeps who this is. */
export const useNameGuestMutation = (id: string) =>
  useMeetingMutation((name: string) =>
    http('POST', `/meetings/${id}/guest`, { name }),
  )

/** Exchanges the password for a pass, which the browser keeps as a cookie. */
export const useEnterMeetingMutation = (id: string) =>
  useMeetingMutation((password: string) =>
    http('POST', `/meetings/${id}/enter`, { password }),
  )
