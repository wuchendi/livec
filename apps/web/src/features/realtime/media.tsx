import type { Track } from 'livekit-client'
import { useEffect, useRef } from 'react'
import { cn } from '@/shared/lib/utils'

interface Props {
  track: Track
  /** Of a picture, such as how it fills its place. */
  className?: string
}

/** Plays a track. LiveKit gets pictures only while they can be seen, in the size of the element. */
export function Media({ track, className }: Props) {
  const element = useRef<HTMLVideoElement & HTMLAudioElement>(null)
  useEffect(() => {
    const target = element.current!
    track.attach(target)
    return () => {
      track.detach(target)
    }
  }, [track])
  return track.kind === 'audio' ? (
    <audio ref={element} />
  ) : (
    <video
      ref={element}
      className={cn('size-full', className)}
      muted
      playsInline
    />
  )
}
