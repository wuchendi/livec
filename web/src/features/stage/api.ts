import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { http } from '@/shared/lib/http'

/** Address and token for joining the stage. */
export interface Ticket {
  url: string
  token: string
}

export interface Member {
  id: string
  name: string
  status: 'requested' | 'accepted'
}

export const requestHostTicket = (roomId: string) =>
  http<Ticket>('POST', `/rooms/${roomId}/stage`)

const membersKey = (roomId: string) => ['members', roomId]

/** Waiting requests and guests on stage. */
export const useMembersQuery = (roomId: string) =>
  useQuery({
    queryKey: membersKey(roomId),
    queryFn: () => http<Member[]>('GET', `/rooms/${roomId}/stage`),
    refetchInterval: 2000,
  })

type Decision = 'accept' | 'mute' | 'dismiss'

export function useDecideMutation(roomId: string) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: ({ id, decision }: { id: string; decision: Decision }) => {
      const path = `/rooms/${roomId}/stage/members/${id}`
      return decision === 'dismiss'
        ? http('DELETE', path)
        : http('POST', `${path}/${decision}`)
    },
    onSettled: () => client.invalidateQueries({ queryKey: membersKey(roomId) }),
  })
}
