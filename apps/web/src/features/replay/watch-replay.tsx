import { Link } from '@tanstack/react-router'
import type { RefObject } from 'react'
import { useEffect, useRef, useState } from 'react'
import { connections } from '@/features/player/connections'
import type { Room } from '@/features/rooms/api'
import { isRefusal, useRoomQuery } from '@/features/rooms/api'
import { RefusedRoom } from '@/features/rooms/refused-room'
import { Notice } from '@/shared/components/notice'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { Button, buttonVariants } from '@/shared/components/ui/button'
import { explain, explainCode } from '@/shared/lib/explain'
import { formatDate } from '@/shared/lib/format'
import { cn } from '@/shared/lib/utils'
import type { Clip, Media, Recording } from './api'
import { useRecordingsQuery } from './api'
import { ClipActions } from './clip-actions'
import { ClipForm } from './clip-form'
import { ClipLink } from './clip-link'
import { DownloadButton } from './download-button'

interface Props {
  roomId: string
  media: Media
}

const NOUNS = { recordings: '回放', clips: '片段' }

/** The page of a replay or clip. */
export function WatchReplay({ roomId, media }: Props) {
  const { data: detail, error } = useRoomQuery(roomId)
  const noun = NOUNS[media.kind]
  const back = (
    <Link
      to="/rooms/$roomId"
      params={{ roomId }}
      className={cn(buttonVariants({ variant: 'outline', size: 'sm' }))}
    >
      返回直播间
    </Link>
  )
  const title = `${detail?.room.name ?? '直播间'} · ${noun}`

  function content() {
    if (detail) return <Replay room={detail.room} media={media} />
    if (isRefusal(error)) return <RefusedRoom roomId={roomId} refusal={error} />
    return (
      error && <Notice title={`打不开${noun}`} description={explain(error)} />
    )
  }

  return (
    <>
      <PageHeader title={title} actions={back} />
      {content()}
    </>
  )
}

function missingText(recording?: Recording, clip?: Clip) {
  if (clip) {
    return clip.state === 'failed'
      ? '片段没有生成，请删除后重新剪辑'
      : '片段正在生成，请稍等'
  }
  return recording && '回放正在生成，请稍等'
}

function Replay({ room, media }: { room: Room; media: Media }) {
  const { data: recordings, error, refetch } = useRecordingsQuery(room.id)
  const [hasFailed, setHasFailed] = useState(false)
  const video = useRef<HTMLVideoElement>(null)
  const noun = NOUNS[media.kind]
  const isClip = media.kind === 'clips'
  const recording = recordings?.find(({ id, clips }) =>
    isClip ? clips.some((clip) => clip.id === media.id) : id === media.id,
  )
  const clip = recording?.clips.find(({ id }) => id === media.id)
  const url = isClip ? clip?.url : recording?.url
  if (!recordings) {
    return (
      error && <Notice title={`打不开${noun}`} description={explain(error)} />
    )
  }
  if (!recording || !url) {
    const gone = isClip ? 'clip_not_found' : 'recording_not_found'
    return (
      <Notice
        title={`看不了这段${noun}`}
        description={missingText(recording, clip) ?? explainCode(gone)}
      />
    )
  }
  if (hasFailed) {
    return (
      <Notice
        title={`${noun}加载失败`}
        description={error ? explain(error) : '请检查网络后再试'}
      >
        <Button
          variant="outline"
          onClick={async () => {
            // A new address, in case the old one expired
            await refetch()
            setHasFailed(false)
          }}
        >
          重试
        </Button>
      </Notice>
    )
  }
  const { can_manage: canManage } = room
  return (
    <>
      <ReplayPlayer
        url={url}
        video={video}
        onFail={() => {
          setHasFailed(true)
          // Tells whether it was deleted
          void refetch()
        }}
      />
      <div className="mt-3 flex flex-wrap items-center gap-2 text-sm">
        <div className="min-w-0 flex-1 text-muted-foreground">
          {clip && (
            <h2 className="font-medium wrap-anywhere text-foreground">
              {clip.name}
            </h2>
          )}
          {formatDate(recording.started_ms)} 开播
          {clip && (
            <>
              {' · '}
              <Link
                to="/rooms/$roomId/replays/$recordingId"
                params={{ roomId: room.id, recordingId: recording.id }}
                className="inline-block underline underline-offset-4"
              >
                看完整回放
              </Link>
            </>
          )}
        </div>
        {canManage &&
          (clip ? (
            <ClipActions
              roomId={room.id}
              clip={clip}
              startedMs={recording.started_ms}
            />
          ) : (
            <DownloadButton
              roomId={room.id}
              media={media}
              name={room.name}
              startedMs={recording.started_ms}
            />
          ))}
      </div>
      {!isClip && canManage && (
        <ClipForm
          roomId={room.id}
          recordingId={recording.id}
          durationMs={recording.duration_ms!}
          video={video}
        />
      )}
      {!isClip && recording.clips.length > 0 && (
        <section className="mt-6">
          <h2 className="mb-2 text-sm font-medium">片段</h2>
          <ul className="divide-y rounded-lg border text-sm">
            {recording.clips.map((clip) => (
              <li
                key={clip.id}
                className="flex flex-wrap items-center pr-2 [&>.basis-full]:px-4 [&>.basis-full]:pb-3"
              >
                <ClipLink roomId={room.id} clip={clip} />
                {canManage && (
                  <ClipActions
                    roomId={room.id}
                    clip={clip}
                    startedMs={recording.started_ms}
                  />
                )}
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  )
}

export function ReplayPlayer({
  url,
  video,
  onFail,
}: {
  url: string
  video: RefObject<HTMLVideoElement | null>
  onFail: () => void
}) {
  // Every reading of the list signs a new address; changing it would restart playback
  const [firstUrl] = useState(url)
  const fail = useRef(onFail)

  useEffect(() => {
    const controller = new AbortController()
    const { signal } = controller
    const report = () => {
      if (!signal.aborted) fail.current()
    }
    async function start(element: HTMLVideoElement) {
      // Development builds close the first player at once, and two must not share the element
      await null
      if (signal.aborted) return
      const player = await connections.hls(firstUrl, signal, report)
      if (signal.aborted) return
      player.show(element)
      // The attribute `autoplay` waits forever when the picture starts later than the sound.
      // Rejected when the browser blocks it; the viewer can press play
      element.play().catch(() => {})
    }
    start(video.current!).catch(report)
    return () => controller.abort()
  }, [firstUrl, video])

  return (
    <div className="mx-auto mt-4 aspect-video max-w-[calc((100dvh-8rem)*16/9)] overflow-hidden rounded-lg bg-stage">
      <video
        ref={video}
        className="size-full"
        controls
        playsInline
        aria-label="回放画面"
      />
    </div>
  )
}
