import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { http } from '@/shared/lib/http'
import type { Ticket } from './api'

/** The user's latest request in the current broadcast; a null status before the first one. */
export type Seat =
  | { status: null | 'requested' | 'rejected' | 'removed' | 'left' }
  | ({ status: 'accepted' } & Ticket)

export function useSeat(roomId: string) {
  const client = useQueryClient()
  const queryKey = ['seat', roomId]
  const path = `/rooms/${roomId}/stage/seat`
  const { data: seat } = useQuery({
    queryKey,
    queryFn: () => http<Seat>('GET', path),
    refetchInterval: ({ state: { data } }) =>
      data?.status === 'requested' || data?.status === 'accepted'
        ? 2000
        : false,
    // The next broadcast starts without a request
    gcTime: 0,
  })
  const onSettled = () => client.invalidateQueries({ queryKey })
  const request = useMutation({
    mutationFn: () => http('POST', path),
    onSettled,
  })
  const leave = useMutation({
    mutationFn: () => http('DELETE', path),
    onSettled,
  })
  return { seat, request, leave }
}
