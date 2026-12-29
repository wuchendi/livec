import { useMutation } from '@tanstack/react-query'
import type { Room } from 'livekit-client'
import { useEffect, useReducer, useRef, useState } from 'react'
import type { Ticket } from './api'

/** The connection to the stage. It closes when the component goes away. */
export function useStage() {
  const [room, setRoom] = useState<Room | null>(null)
  const [, refresh] = useReducer((count: number) => count + 1, 0)
  const session = useRef<AbortController>(undefined)

  useEffect(() => () => session.current?.abort(), [])

  const join = useMutation({
    mutationFn: async (getTicket: () => Promise<Ticket>) => {
      const current = new AbortController()
      session.current = current
      const { createLocalTracks, Room, RoomEvent } = await import(
        'livekit-client'
      )
      // Opened first, so a refused permission never takes a place on stage
      const tracks = await createLocalTracks({
        audio: true,
        video: { resolution: { width: 1280, height: 720, frameRate: 30 } },
      })
      const stage = new Room({ adaptiveStream: true, dynacast: true })
      const close = () => {
        for (const track of tracks) track.stop()
        void stage.disconnect()
        setRoom((shown) => (shown === stage ? null : shown))
      }
      for (const event of [
        RoomEvent.ParticipantConnected,
        RoomEvent.ParticipantDisconnected,
        RoomEvent.TrackSubscribed,
        RoomEvent.TrackUnsubscribed,
        RoomEvent.TrackMuted,
        RoomEvent.TrackUnmuted,
        RoomEvent.LocalTrackPublished,
        RoomEvent.AudioPlaybackStatusChanged,
        RoomEvent.Reconnecting,
        RoomEvent.Reconnected,
      ] as const)
        stage.on(event, refresh)
      stage.on(RoomEvent.Disconnected, close)
      try {
        const { url, token } = await getTicket()
        await stage.connect(url, token)
        if (current.signal.aborted) return close()
        current.signal.addEventListener('abort', close)
        setRoom(stage)
        for (const track of tracks)
          await stage.localParticipant.publishTrack(track)
      } catch (error) {
        close()
        throw error
      }
    },
  })

  return { room, join, leave: () => session.current?.abort() }
}
