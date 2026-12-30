import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { http } from '@/shared/lib/http'

export interface Clip {
  id: string
  name: string
  /** Where it starts in the replay. */
  start_ms: number
  /** Null unless it is ready, like the address. */
  duration_ms: number | null
  url: string | null
  /** Viewers only get those that are ready. */
  state: 'ready' | 'preparing' | 'failed'
}

export interface Recording {
  id: string
  started_ms: number
  /** Null while the replay is being prepared, like the address. */
  duration_ms: number | null
  url: string | null
  clips: Clip[]
}

const recordingsKey = (roomId: string) => ['recordings', roomId]

export const useRecordingsQuery = (roomId: string) =>
  useQuery({
    queryKey: recordingsKey(roomId),
    queryFn: () => http<Recording[]>('GET', `/rooms/${roomId}/recordings`),
    refetchInterval: ({ state: { data } }) =>
      data?.some(({ clips }) => clips.some((c) => c.state === 'preparing'))
        ? 2000
        : 10_000,
  })

/** A change of clips; the list is read again afterwards. */
function useClipMutation<Input>(
  roomId: string,
  mutationFn: (input: Input) => Promise<unknown>,
) {
  const client = useQueryClient()
  return useMutation({
    mutationFn,
    onSettled: () =>
      client.invalidateQueries({ queryKey: recordingsKey(roomId) }),
  })
}

export const useCreateClipMutation = (roomId: string, recordingId: string) =>
  useClipMutation(
    roomId,
    (clip: { name: string; start_ms: number; end_ms: number }) =>
      http('POST', `/rooms/${roomId}/recordings/${recordingId}/clips`, clip),
  )
export const useRenameClipMutation = (roomId: string, clipId: string) =>
  useClipMutation(roomId, (name: string) =>
    http('PATCH', `/rooms/${roomId}/clips/${clipId}`, { name }),
  )
export const useDeleteClipMutation = (roomId: string, clipId: string) =>
  useClipMutation(roomId, () =>
    http('DELETE', `/rooms/${roomId}/clips/${clipId}`),
  )

/** What plays, by its part of the path. */
export interface Media {
  kind: 'recordings' | 'clips'
  id: string
}

/** The MP4 file of a replay or clip. */
export type MediaFile =
  | { state: 'none' | 'preparing' }
  | { state: 'failed'; code: string }
  | { state: 'ready'; url: string; bytes: number }

const filePath = (roomId: string, { kind, id }: Media) =>
  `/rooms/${roomId}/${kind}/${id}/file`

export const useFileQuery = (roomId: string, media: Media) =>
  useQuery({
    queryKey: ['file', media.id],
    queryFn: () => http<MediaFile>('GET', filePath(roomId, media)),
    refetchInterval: ({ state: { data } }) =>
      data?.state === 'preparing' && 2000,
    // People look at other tabs meanwhile
    refetchIntervalInBackground: true,
  })

/** Asks for the file and tells whether it is there already. */
export function useRequestFileMutation(roomId: string, media: Media) {
  const client = useQueryClient()
  const queryKey = ['file', media.id]
  return useMutation({
    mutationFn: () => http<MediaFile>('POST', filePath(roomId, media)),
    onSuccess: async (file) => {
      // An older answer must not replace this one
      await client.cancelQueries({ queryKey })
      client.setQueryData(queryKey, file)
    },
  })
}
