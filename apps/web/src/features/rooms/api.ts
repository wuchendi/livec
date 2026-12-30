import {
  queryOptions,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { http } from '@/shared/lib/http'

export type Mode = 'standard' | 'cohost'
export const MODE_LABELS: Record<Mode, string> = {
  standard: '单人直播',
  cohost: '连麦直播',
}

export type Status = 'ready' | 'live' | 'interrupted' | 'ended'

export interface Room {
  id: string
  name: string
  mode: Mode
  description: string
  /** How long people wait between two messages; 0 for no pause. */
  chat_pause_seconds: number
  /** People in the room, without the owner. */
  online: number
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

/** Signed addresses; `whep` is null for the original of co-host rooms. */
export interface Playback {
  whep: string | null
  flv: string
  hls: string
}

export interface RoomDetail {
  room: Room
  playback: Playback
  /** Lines of the lower qualities that can be watched now. */
  qualities: number[]
}

export const isActive = (room: Room) =>
  room.status !== null && room.status !== 'ended'

const POLL_MS = 3000

export const fetchRoom = (id: string) => http<RoomDetail>('GET', `/rooms/${id}`)

/** Starts a lower quality and answers when it has a picture. */
export const startQuality = (id: string, quality: number) =>
  http<Playback>('POST', `/rooms/${id}/playback/${quality}`)

const roomOptions = (id: string) =>
  queryOptions({
    queryKey: ['rooms', id],
    queryFn: () => fetchRoom(id),
    refetchInterval: POLL_MS,
  })

/** Rooms to watch, the user's own ones, or every room for admins. */
export type Scope = 'watch' | 'own' | 'all'

export const useRoomsQuery = (scope: Scope) =>
  useQuery({
    queryKey: ['rooms', 'list', scope],
    queryFn: () => http<Room[]>('GET', `/rooms?scope=${scope}`),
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

export type RoomValues = Pick<Room, 'name' | 'mode' | 'description'>

export const useCreateRoomMutation = () =>
  useRoomMutation((room: RoomValues) =>
    http<{ id: string }>('POST', '/rooms', room),
  )
export const useUpdateRoomMutation = () =>
  useRoomMutation(
    ({
      id,
      ...change
    }: { id: string } & Partial<
      RoomValues & Pick<Room, 'chat_pause_seconds'>
    >) => http('PATCH', `/rooms/${id}`, change),
  )
export const useDeleteRoomMutation = () =>
  useRoomMutation((id: string) => http('DELETE', `/rooms/${id}`))
export const useStartBroadcastMutation = () =>
  useRoomMutation((id: string) => http('POST', `/rooms/${id}/broadcast`))
export const useEndBroadcastMutation = () =>
  useRoomMutation((id: string) => http('DELETE', `/rooms/${id}/broadcast`))
/** Gives the address for OBS, without the host. */
export const useResetStreamKeyMutation = () =>
  useRoomMutation((id: string) =>
    http<{ url: string }>('POST', `/rooms/${id}/stream-key`),
  )
