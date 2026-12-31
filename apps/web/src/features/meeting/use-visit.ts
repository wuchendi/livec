import { useQuery } from '@tanstack/react-query'
import { useEffect, useReducer, useState } from 'react'
import { useMe } from '@/features/auth/me'
import type { LiveKit, Visit } from './visit'
import { createVisit } from './visit'

/** Large, so it loads only for a meeting. */
export const useLiveKitQuery = () =>
  useQuery({
    queryKey: ['livekit'],
    queryFn: () => import('livekit-client'),
    staleTime: Number.POSITIVE_INFINITY,
    structuralSharing: false,
  })

/** Opens the devices, and leaves the meeting when the component goes away. */
export function useVisit(livekit: LiveKit, meetingId: string) {
  const { id } = useMe()
  const [visit, setVisit] = useState<Visit>()
  const [, refresh] = useReducer((count: number) => count + 1, 0)
  useEffect(() => {
    const created = createVisit(livekit, meetingId, id, refresh)
    setVisit(created)
    created.open()
    return created.leave
  }, [livekit, meetingId, id])
  return visit
}
