import { useMutation, useQuery } from '@tanstack/react-query'
import { create } from 'zustand'
import { createJSONStorage, persist } from 'zustand/middleware'
import { HttpError, http } from '@/shared/lib/http'
import type { Ticket } from './api'

/** A guest's request; its secret stands for the guest until accounts exist. */
export interface Seat {
  id: string
  secret: string
}

interface Seats {
  seats: Record<string, Seat>
  setSeat: (roomId: string, seat?: Seat) => void
}

/** Kept for the browser session, so a reload does not lose the seat. */
export const useSeats = create<Seats>()(
  persist(
    (set) => ({
      seats: {},
      setSeat: (roomId, seat) =>
        set(({ seats }) => {
          const { [roomId]: _, ...others } = seats
          return { seats: seat ? { ...others, [roomId]: seat } : others }
        }),
    }),
    {
      name: 'livec-seats',
      storage: createJSONStorage(() => sessionStorage),
    },
  ),
)

export type SeatState =
  | { status: 'requested' | 'rejected' | 'removed' | 'left' | 'ended' }
  | ({ status: 'accepted' } & Ticket)

async function readSeat({ id, secret }: Seat): Promise<SeatState> {
  try {
    return await http<SeatState>('GET', `/seats/${id}`, undefined, secret)
  } catch (error) {
    // Requests are gone once the broadcast ended
    if (error instanceof HttpError && error.status === 404)
      return { status: 'ended' }
    throw error
  }
}

export function useSeat(roomId: string) {
  const seat = useSeats((state) => state.seats[roomId])
  const setSeat = useSeats((state) => state.setSeat)
  const { data } = useQuery({
    queryKey: ['seat', seat?.id],
    queryFn: () => readSeat(seat!),
    enabled: seat !== undefined,
    refetchInterval: 2000,
  })
  const request = useMutation({
    mutationFn: (name: string) =>
      http<Seat>('POST', `/rooms/${roomId}/stage/requests`, { name }),
    onSuccess: (created) => setSeat(roomId, created),
  })
  const leave = useMutation({
    mutationFn: async () => {
      if (seat)
        await http('DELETE', `/seats/${seat.id}`, undefined, seat.secret)
    },
    onSuccess: () => setSeat(roomId),
  })
  return {
    seat,
    state: seat && data,
    request,
    leave,
    forget: () => setSeat(roomId),
  }
}
