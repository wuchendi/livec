import {
  queryOptions,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { http } from '@/shared/lib/http'

export type Mode = 'standard' | 'cohost'
export type Status = 'ready' | 'live' | 'interrupted' | 'ended'

export interface Room {
  id: string
  name: string
  mode: Mode
  /** State of the latest broadcast; null before the first one. */
  status: Status | null
  /** `forced` when somebody other than the owner stopped it. */
  end_reason: 'stopped' | 'forced' | 'publisher_lost' | 'never_started' | null
  /** When the latest broadcast first went live. */
  live_ms: number | null
  can_manage: boolean
  /** Username; only for those who manage the room. */
  owner: string | null
}

export interface RoomDetail {
  room: Room
  playback: { expires: number; flv: string; hls: string; whep: string }
}

export const isActive = (room: Room) =>
  room.status !== null && room.status !== 'ended'

const POLL_MS = 3000

export const fetchRoom = (id: string) => http<RoomDetail>('GET', `/rooms/${id}`)

const roomOptions = (id: string) =>
  queryOptions({
    queryKey: ['rooms', id],
    queryFn: () => fetchRoom(id),
    refetchInterval: POLL_MS,
  })

export const useRoomsQuery = () =>
  useQuery({
    queryKey: ['rooms'],
    queryFn: () => http<Room[]>('GET', '/rooms'),
    refetchInterval: POLL_MS,
  })
export const useRoomQuery = (id: string) => useQuery(roomOptions(id))

/** A change of rooms; every list and detail is read again afterwards. */
function useRoomMutation<Input, Output>(
  mutationFn: (input: Input) => Promise<Output>,
) {
  const client = useQueryClient()
  return useMutation({
    mutationFn,
    onSettled: () => client.invalidateQueries({ queryKey: ['rooms'] }),
  })
}

export const useCreateRoomMutation = () =>
  useRoomMutation((room: { name: string; mode: Mode }) =>
    http<{ id: string }>('POST', '/rooms', room),
  )
export const useUpdateRoomMutation = () =>
  useRoomMutation(
    ({ id, ...change }: { id: string; name: string; mode: Mode }) =>
      http('PATCH', `/rooms/${id}`, change),
  )
export const useDeleteRoomMutation = () =>
  useRoomMutation((id: string) => http('DELETE', `/rooms/${id}`))
export const useStartBroadcastMutation = () =>
  useRoomMutation((id: string) =>
    http<{ id: string }>('POST', `/rooms/${id}/broadcast`),
  )
export const useEndBroadcastMutation = () =>
  useRoomMutation((id: string) => http('DELETE', `/rooms/${id}/broadcast`))
export const useResetStreamKeyMutation = () =>
  useRoomMutation((id: string) =>
    http<{ stream_key: string }>('POST', `/rooms/${id}/stream-key`),
  )
