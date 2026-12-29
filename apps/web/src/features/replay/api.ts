import { useQuery } from '@tanstack/react-query'
import { http } from '@/shared/lib/http'

export interface Recording {
  id: string
  started_ms: number
  /** Null while the replay is being prepared, like the address. */
  duration_ms: number | null
  url: string | null
}

export const useRecordingsQuery = (roomId: string) =>
  useQuery({
    queryKey: ['recordings', roomId],
    queryFn: () => http<Recording[]>('GET', `/rooms/${roomId}/recordings`),
    refetchInterval: 10_000,
  })
