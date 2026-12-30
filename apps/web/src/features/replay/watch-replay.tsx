import { Link } from '@tanstack/react-router'
import { useEffect, useRef, useState } from 'react'
import { connections } from '@/features/player/connections'
import { isRefusal, useRoomQuery } from '@/features/rooms/api'
import { RefusedRoom } from '@/features/rooms/refused-room'
import { Notice } from '@/shared/components/notice'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { Button, buttonVariants } from '@/shared/components/ui/button'
import { explain } from '@/shared/lib/explain'
import { formatDate } from '@/shared/lib/format'
import { cn } from '@/shared/lib/utils'
import { useRecordingsQuery } from './api'

interface Props {
  roomId: string
  recordingId: string
}

export function WatchReplay({ roomId, recordingId }: Props) {
  const { data: detail, error } = useRoomQuery(roomId)
  const back = (
    <Link
      to="/rooms/$roomId"
      params={{ roomId }}
      className={cn(buttonVariants({ variant: 'outline', size: 'sm' }))}
    >
      返回直播间
    </Link>
  )
  const title = `${detail?.room.name ?? '直播间'} · 回放`

  function content() {
    if (detail) return <Replay roomId={roomId} recordingId={recordingId} />
    if (isRefusal(error)) return <RefusedRoom roomId={roomId} refusal={error} />
    return error && <Notice title="打不开回放" description={explain(error)} />
  }

  return (
    <>
      <PageHeader title={title} actions={back} />
      {content()}
    </>
  )
}

function Replay({ roomId, recordingId }: Props) {
  const { data: recordings, error, refetch } = useRecordingsQuery(roomId)
  const [hasFailed, setHasFailed] = useState(false)
  const recording = recordings?.find(({ id }) => id === recordingId)
  if (!recordings) {
    return error && <Notice title="打不开回放" description={explain(error)} />
  }
  if (!recording?.url) {
    return (
      <Notice
        title="看不了这段回放"
        description={recording ? '回放正在生成，请稍等' : '回放不存在或已过期'}
      />
    )
  }
  if (hasFailed) {
    return (
      <Notice title="回放加载失败" description="请检查网络后再试">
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
  return (
    <>
      <ReplayPlayer url={recording.url} onFail={() => setHasFailed(true)} />
      <p className="mt-3 text-sm text-muted-foreground">
        {formatDate(recording.started_ms)} 开播
      </p>
    </>
  )
}

export function ReplayPlayer({
  url,
  onFail,
}: {
  url: string
  onFail: () => void
}) {
  const video = useRef<HTMLVideoElement>(null)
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
  }, [firstUrl])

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
