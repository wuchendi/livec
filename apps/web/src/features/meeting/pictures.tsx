import type { Participant, Track } from 'livekit-client'
import { AudioLinesIcon, CrownIcon, MicOffIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { useEffect, useRef, useState } from 'react'
import { useMe } from '@/features/auth/me'
import { Media } from '@/features/realtime/media'
import { cn } from '@/shared/lib/utils'
import { arrange, GAP } from './arrange'
import { OwnPicture } from './own-controls'
import type { Visit } from './visit'

/** The track of a person that can be played now. */
function playable(person: Participant, source: `${Track.Source}`) {
  for (const publication of person.trackPublications.values())
    if (`${publication.source}` === source && !publication.isMuted)
      return publication.track
}

function useSize() {
  const element = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })
  useEffect(() => {
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry!.contentRect
      setSize({ width, height })
    })
    observer.observe(element.current!)
    return () => observer.disconnect()
  }, [])
  return { element, ...size }
}

/** Everybody, and large the shared screen where there is one. */
export function Pictures({ visit }: { visit: Visit }) {
  const { element, width, height } = useSize()
  const me = useMe()
  const { room, session } = visit
  const others = [...(room?.remoteParticipants.values() ?? [])]
  const everybody = room ? [room.localParticipant, ...others] : []
  const sharing = everybody.find((person) => playable(person, 'screen_share'))
  const {
    columns,
    width: tile,
    isScrolling,
  } = arrange(others.length + 1, width, height)
  const isWide = width > height
  const tiles = (style: { width: number } | undefined, className?: string) => (
    <>
      <Tile
        name={`${me.username}（我）`}
        isHost={session?.host_id === me.id}
        isMuted={!visit.devices.microphone.isOn}
        isSpeaking={room?.localParticipant.isSpeaking}
        style={style}
        className={className}
      >
        <OwnPicture visit={visit} />
      </Tile>
      {others.map((person) => {
        const picture = playable(person, 'camera')
        return (
          <Tile
            key={person.identity}
            name={person.name}
            isHost={session?.host_id === person.identity}
            isMuted={!playable(person, 'microphone')}
            isSpeaking={person.isSpeaking}
            style={style}
            className={className}
          >
            {picture ? (
              <Media track={picture} className="object-cover" />
            ) : (
              <p className="grid size-full place-items-center text-sm">
                摄像头已关闭
              </p>
            )}
          </Tile>
        )
      })}
    </>
  )
  return (
    <div ref={element} className="min-h-0 min-w-0 flex-1">
      {sharing ? (
        <div className={cn('flex size-full gap-2', !isWide && 'flex-col')}>
          <figure className="relative min-h-0 min-w-0 flex-1 overflow-hidden rounded-lg bg-stage text-stage-foreground">
            <Media
              track={playable(sharing, 'screen_share')!}
              className="object-contain"
            />
            <figcaption className="absolute top-2 left-2 rounded-md bg-stage/70 px-2 py-0.5 text-xs">
              {sharing === room?.localParticipant
                ? '你正在共享屏幕'
                : `${sharing.name} 的屏幕`}
            </figcaption>
          </figure>
          <ul
            aria-label="会议中的人"
            className={cn(
              'flex shrink-0 gap-2',
              isWide
                ? 'w-1/5 max-w-52 min-w-28 flex-col overflow-y-auto'
                : 'overflow-x-auto',
            )}
          >
            {tiles(undefined, isWide ? 'w-full' : 'w-32')}
          </ul>
        </div>
      ) : (
        <ul
          aria-label="会议中的人"
          className={cn(
            'mx-auto flex size-full flex-wrap justify-center gap-2',
            isScrolling ? 'content-start overflow-y-auto' : 'content-center',
          )}
          style={{ maxWidth: columns * tile + (columns - 1) * GAP }}
        >
          {tiles({ width: tile })}
        </ul>
      )}
    </div>
  )
}

interface TileProps {
  name?: string
  isHost: boolean
  isMuted: boolean
  isSpeaking?: boolean
  style?: { width: number }
  className?: string
  children: ReactNode
}

function Tile({
  name,
  isHost,
  isMuted,
  isSpeaking,
  style,
  className,
  children,
}: TileProps) {
  return (
    <li
      className={cn(
        'relative aspect-video shrink-0 overflow-hidden rounded-lg bg-stage text-stage-foreground',
        className,
      )}
      style={style}
    >
      {children}
      {isSpeaking && (
        <span
          aria-hidden
          className="absolute inset-0 rounded-lg border-3 border-speaking"
        />
      )}
      <p className="absolute bottom-1.5 left-1.5 flex max-w-[calc(100%-0.75rem)] items-center gap-1 rounded-md bg-stage/70 px-2 py-0.5 text-xs">
        {isHost && (
          <CrownIcon aria-label="主持人" className="size-3 shrink-0" />
        )}
        {isMuted && (
          <MicOffIcon aria-label="已静音" className="size-3 shrink-0" />
        )}
        {isSpeaking && (
          <AudioLinesIcon aria-label="正在说话" className="size-3 shrink-0" />
        )}
        <span className="truncate">{name}</span>
      </p>
    </li>
  )
}

/** What the others say, and the sound of a shared screen. Apart from the pictures, which can be hidden. */
export function Sounds({ visit }: { visit: Visit }) {
  const others = [...(visit.room?.remoteParticipants.values() ?? [])]
  return (
    <div hidden>
      {others.flatMap((person) =>
        [...person.audioTrackPublications.values()].map(
          ({ track, trackSid }) =>
            track && <Media key={trackSid} track={track} />,
        ),
      )}
    </div>
  )
}
