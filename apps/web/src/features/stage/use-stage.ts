import { useMutation } from '@tanstack/react-query'
import type { Room } from 'livekit-client'
import { useEffect, useReducer, useRef, useState } from 'react'
import { toast } from 'sonner'
import { openDevices } from '@/features/effects/devices'
import type { Ticket } from './api'
import type { OwnDevice } from './own-device'
import { createOwnDevice } from './own-device'

export interface OwnDevices {
  camera: OwnDevice
  microphone: OwnDevice
}

/** The connection to the stage, with the own devices. It closes when the component goes away. */
export function useStage() {
  const [room, setRoom] = useState<Room | null>(null)
  const [devices, setDevices] = useState<OwnDevices | null>(null)
  const [, refresh] = useReducer((count: number) => count + 1, 0)
  const session = useRef<AbortController>(undefined)

  useEffect(() => () => session.current?.abort(), [])

  const join = useMutation({
    mutationFn: async (getTicket: () => Promise<Ticket>) => {
      const current = (session.current = new AbortController())
      const { signal } = current
      try {
        const livekit = await import('livekit-client')
        // Opened first, so a refused permission never takes a place on stage
        const { camera, microphone, sound } = await openDevices('user')
        if (signal.aborted) {
          camera.stop()
          microphone?.stop()
          return
        }
        if (!microphone) toast.warning('没有找到麦克风，别人听不到你的声音')
        const own: OwnDevices = {
          camera: createOwnDevice(livekit, 'camera', signal, refresh),
          microphone: createOwnDevice(livekit, 'microphone', signal, refresh),
        }
        setDevices(own)
        signal.addEventListener('abort', () => setDevices(null))
        await Promise.all([
          own.camera.start({ camera, sound }),
          microphone && own.microphone.start({ microphone, sound }),
        ])
        if (signal.aborted) return
        const { url, token } = await getTicket()
        if (signal.aborted) return
        const { Room, RoomEvent } = livekit
        const stage = new Room({ adaptiveStream: true, dynacast: true })
        signal.addEventListener('abort', () => {
          void stage.disconnect()
          setRoom(null)
        })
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
        await stage.connect(url, token)
        if (signal.aborted) return
        // Not before, because a failure to connect emits it, too
        stage.on(RoomEvent.Disconnected, () => current.abort())
        setRoom(stage)
        await own.camera.publish(stage.localParticipant)
        await own.microphone.publish(stage.localParticipant)
      } catch (error) {
        // Leaving meanwhile is no failure
        if (signal.aborted) return
        current.abort()
        throw error
      }
    },
  })

  return {
    room,
    devices,
    join,
    leave() {
      session.current?.abort()
      // The browser may still ask for permission
      join.reset()
    },
  }
}
