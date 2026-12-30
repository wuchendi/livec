import {
  queryOptions,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { HttpError, http } from '@/shared/lib/http'

export type Mode = 'standard' | 'cohost'
export const MODE_LABELS: Record<Mode, string> = {
  standard: '单人直播',
  cohost: '连麦直播',
}

/** Who may enter: everybody, those with the password, or invited users. */
export type Access = 'open' | 'password' | 'private'
export const ACCESS_LABELS: Record<Access, string> = {
  open: '公开',
  password: '密码',
  private: '私密',
}

export type Status = 'ready' | 'live' | 'interrupted' | 'ended'

/** The next broadcast, as the streamer announced it. */
export interface Announcement {
  at_ms: number
  /** May be empty. */
  text: string
}

export interface Room {
  id: string
  name: string
  mode: Mode
  access: Access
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
  announcement: Announcement | null
  /** Address of the cover, or of a picture of the live broadcast. */
  cover: string | null
  /** Whether the room has a cover of its own; only for those who manage it. */
  has_cover: boolean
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

/** Whether the service keeps this person out of the room. */
export const isRefusal = (error: unknown): error is HttpError =>
  error instanceof HttpError &&
  (error.code === 'room_password' || error.code === 'room_private')

/** Starts a lower quality and answers when it has a picture. */
export const startQuality = (id: string, quality: number) =>
  http<Playback>('POST', `/rooms/${id}/playback/${quality}`)

const roomOptions = (id: string) =>
  queryOptions({
    queryKey: ['rooms', id],
    // A refusal is an answer: it replaces the room that was loaded before
    queryFn: () =>
      fetchRoom(id).catch((error: unknown) => {
        if (isRefusal(error)) return error
        throw error
      }),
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
export function useRoomQuery(id: string) {
  const { data, error } = useQuery(roomOptions(id))
  return isRefusal(data) ? { data: undefined, error: data } : { data, error }
}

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

export type RoomValues = Pick<
  Room,
  'name' | 'mode' | 'description' | 'access'
> & {
  /** Missing when it stays the same or the room has none. */
  password?: string
}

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
export const useSetCoverMutation = (id: string) =>
  useRoomMutation((picture: Blob) => http('PUT', `/rooms/${id}/cover`, picture))
export const useRemoveCoverMutation = (id: string) =>
  useRoomMutation(() => http('DELETE', `/rooms/${id}/cover`))
export const useAnnounceMutation = (id: string) =>
  useRoomMutation((announcement: Announcement) =>
    http('PUT', `/rooms/${id}/announcement`, announcement),
  )
export const useUnannounceMutation = (id: string) =>
  useRoomMutation(() => http('DELETE', `/rooms/${id}/announcement`))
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

/** Exchanges the password for a pass, which the browser keeps as a cookie. */
export const useEnterMutation = (id: string) =>
  useRoomMutation((password: string) =>
    http('POST', `/rooms/${id}/entry`, { password }),
  )

/** Users who may enter a private room. */
export const useInvitedQuery = (id: string) =>
  useQuery({
    queryKey: ['rooms', id, 'invitations'],
    queryFn: () =>
      http<{ id: string; username: string }[]>(
        'GET',
        `/rooms/${id}/invitations`,
      ),
  })
export const useInviteMutation = (id: string) =>
  useRoomMutation((username: string) =>
    http('POST', `/rooms/${id}/invitations`, { username }),
  )
export const useUninviteMutation = (id: string) =>
  useRoomMutation((userId: string) =>
    http('DELETE', `/rooms/${id}/invitations/${userId}`),
  )
