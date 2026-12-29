import { Volume2Icon } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { fetchRoom } from '@/features/rooms/api'
import { Button } from '@/shared/components/ui/button'
import { http } from '@/shared/lib/http'
import { connections, supportedKinds } from './connections'
import { keepPlaying } from './keep-playing'
import { measurePlayback } from './measure'

interface Props {
  roomId: string
  /** At first true, because browsers block autoplay with sound. */
  isMuted: boolean
  onMutedChange: (isMuted: boolean) => void
}

/** Plays the live stream of a room while mounted. */
export function LivePlayer({ roomId, isMuted, onMutedChange }: Props) {
  const video = useRef<HTMLVideoElement>(null)
  const [isPlaying, setIsPlaying] = useState(false)

  useEffect(() => {
    const element = video.current!
    const stopMeasuring = measurePlayback(element, (report) => {
      // Only statistics; nobody needs to know when they get lost
      http('POST', `/rooms/${roomId}/playback`, report).catch(() => {})
    })
    const stopPlaying = keepPlaying(element, {
      kinds: supportedKinds(),
      connect: connections,
      getUrls: async () => (await fetchRoom(roomId)).playback,
      onPlaying: setIsPlaying,
    })
    return () => {
      stopMeasuring()
      stopPlaying()
    }
  }, [roomId])

  return (
    <>
      <video
        ref={video}
        className="size-full"
        controls
        muted={isMuted}
        playsInline
        onPlaying={() => setIsPlaying(true)}
        onVolumeChange={({ currentTarget }) =>
          onMutedChange(currentTarget.muted)
        }
        aria-label="直播画面"
      />
      {!isPlaying && (
        <p
          role="status"
          className="pointer-events-none absolute inset-0 grid place-items-center"
        >
          正在连接…
        </p>
      )}
      {isPlaying && isMuted && (
        <Button
          className="absolute top-3 left-3"
          onClick={() => {
            // Right here, because Safari allows it only during the click
            video.current!.muted = false
          }}
        >
          <Volume2Icon />
          打开声音
        </Button>
      )}
    </>
  )
}
