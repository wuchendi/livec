import { useEffect, useRef, useState } from 'react'
import { fetchRoom } from '@/features/rooms/api'
import { connections, supportedKinds } from './connections'
import { keepPlaying } from './keep-playing'

/** Plays the live stream of a room while mounted. */
export function LivePlayer({ roomId }: { roomId: string }) {
  const video = useRef<HTMLVideoElement>(null)
  const [isPlaying, setIsPlaying] = useState(false)

  useEffect(
    () =>
      keepPlaying(video.current!, {
        kinds: supportedKinds(),
        connect: connections,
        getUrls: async () => (await fetchRoom(roomId)).playback,
        onPlaying: setIsPlaying,
      }),
    [roomId],
  )

  return (
    <>
      {/* Muted, because browsers block autoplay with sound */}
      <video
        ref={video}
        className="size-full"
        controls
        muted
        playsInline
        onPlaying={() => setIsPlaying(true)}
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
    </>
  )
}
