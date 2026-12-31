import { useQuery } from '@tanstack/react-query'
import { http } from '@/shared/lib/http'

/** An ended broadcast. */
export interface BroadcastFigures {
  id: string
  started_ms: number
  duration_ms: number
  /** Most people online at once. */
  peak: number
  /** Time that all people together had the page open. */
  watched_ms: number
}

/** The peak of each minute; null while the service was down. */
export type Points = (number | null)[]

/** Broadcasts of a room, latest first. */
export const useFiguresQuery = (roomId: string) =>
  useQuery({
    // Below the room, so it is read again when the streamer ends a broadcast
    queryKey: ['rooms', roomId, 'figures'],
    queryFn: () => http<BroadcastFigures[]>('GET', `/rooms/${roomId}/figures`),
    refetchInterval: 30_000,
  })

export const useCourseQuery = (roomId: string, broadcastId: string) =>
  useQuery({
    queryKey: ['course', broadcastId],
    queryFn: () =>
      http<{ points: Points }>(
        'GET',
        `/rooms/${roomId}/figures/${broadcastId}`,
      ),
  })
