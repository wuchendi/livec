import { Volume2Icon } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { fetchRoom, startQuality } from '@/features/rooms/api'
import { Button } from '@/shared/components/ui/button'
import { explain } from '@/shared/lib/explain'
import { HttpError, http } from '@/shared/lib/http'
import type { Automatic } from './automatic'
import { createAutomatic } from './automatic'
import { connections, supportedKinds } from './connections'
import type { Player, Quality } from './keep-playing'
import { keepPlaying } from './keep-playing'
import { measurePlayback } from './measure'
import type { Choice } from './quality-menu'
import { QualityMenu } from './quality-menu'

const DECIDE_MS = 500

interface Props {
  roomId: string
  /** At first true, because browsers block autoplay with sound. */
  isMuted: boolean
  onMutedChange: (isMuted: boolean) => void
  /** Lower qualities that can be watched now. */
  qualities: number[]
  choice: Choice
  onChoiceChange: (choice: Choice) => void
}

/** Plays the live stream of a room while mounted. */
export function LivePlayer({
  roomId,
  isMuted,
  onMutedChange,
  qualities,
  choice,
  onChoiceChange,
}: Props) {
  const video = useRef<HTMLVideoElement>(null)
  const player = useRef<Player>(null)
  const automatic = useRef<Automatic>(null)
  const offered = useRef(qualities)
  const [isPlaying, setIsPlaying] = useState(false)
  const [playing, setPlaying] = useState<Quality>('original')
  /** The chosen quality could not be played; it is tried again after an interruption or a new choice. */
  const [hasFailed, setHasFailed] = useState(false)
  const isOffered = typeof choice === 'string' || qualities.includes(choice)
  const selected = hasFailed || !isOffered ? 'original' : choice

  useEffect(() => {
    offered.current = qualities
  }, [qualities])

  useEffect(() => {
    const element = video.current!
    let isLive = true
    const current = keepPlaying(element, {
      kinds: supportedKinds(),
      connect: connections,
      getUrls: async (quality) => {
        if (quality !== 'original') return startQuality(roomId, quality)
        const { room, playback } = await fetchRoom(roomId)
        isLive = room.status === 'live'
        return playback
      },
      onPlaying: setIsPlaying,
      onQuality: setPlaying,
      onFailed: (error) => {
        if (automatic.current)
          return automatic.current.failed(performance.now(), current.quality())
        setHasFailed(true)
        // An interruption ends lower qualities too, and the page tells about it
        if (isLive)
          toast(
            error instanceof HttpError
              ? explain(error)
              : '这个清晰度中断了，已切回原画',
          )
      },
    })
    player.current = current
    const stopMeasuring = measurePlayback(current, (report) => {
      // Only statistics; nobody needs to know when they get lost
      http('POST', `/rooms/${roomId}/playback`, report).catch(() => {})
    })
    return () => {
      stopMeasuring()
      current.stop()
    }
  }, [roomId])

  // After the effect above, which makes the player
  useEffect(() => {
    const current = player.current!
    if (selected !== 'auto') return current.setQuality(selected)
    const chooser = createAutomatic()
    automatic.current = chooser
    let quality: Quality = 'original'
    current.setQuality(quality)
    const timer = setInterval(() => {
      const connection = current.connection()
      const isWatched = connection && !current.isPaused() && !document.hidden
      const next = chooser.update(
        performance.now(),
        isWatched
          ? {
              connection,
              quality: current.quality(),
              position: current.position(),
              packets: connection.packets?.(),
            }
          : undefined,
        offered.current,
      )
      if (next !== quality) current.setQuality(next)
      quality = next
    }, DECIDE_MS)
    return () => {
      clearInterval(timer)
      automatic.current = null
    }
  }, [selected])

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
      {/* Between the controls that phones show in the corners */}
      <div className="pointer-events-none absolute inset-x-14 top-3 flex flex-wrap justify-center gap-2 *:pointer-events-auto">
        {isPlaying && isMuted && (
          <Button
            onClick={() => {
              // Right here, because Safari allows it only during the click
              video.current!.muted = false
            }}
          >
            <Volume2Icon />
            打开声音
          </Button>
        )}
        {qualities.length > 0 && (
          <QualityMenu
            choice={selected}
            playing={playing}
            qualities={qualities}
            onChange={(next) => {
              setHasFailed(false)
              onChoiceChange(next)
            }}
          />
        )}
      </div>
    </>
  )
}
