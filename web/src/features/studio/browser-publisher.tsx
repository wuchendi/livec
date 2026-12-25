import { useMutation } from '@tanstack/react-query'
import { MonitorIcon, VideoIcon } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Button } from '@/shared/components/ui/button'
import type { Source } from './publish'
import { capture, publish } from './publish'

/** Publishes the camera or screen while mounted. */
export function BrowserPublisher({ roomId }: { roomId: string }) {
  const [stream, setStream] = useState<MediaStream | null>(null)
  const [isConnected, setIsConnected] = useState(false)
  const session = useRef<AbortController>(undefined)

  useEffect(() => () => session.current?.abort(), [])

  const start = useMutation({
    mutationFn: async (source: Source) => {
      const current = (session.current = new AbortController())
      const media = await capture(source)
      const close = () => {
        media.getTracks().forEach((track) => track.stop())
        setStream(null)
        setIsConnected(false)
      }
      // The page may have been left while the browser asked for permission
      if (current.signal.aborted) return close()
      current.signal.addEventListener('abort', close)
      // The browser's own "stop sharing" button ends the track
      media
        .getVideoTracks()[0]
        ?.addEventListener('ended', () => current.abort())
      setStream(media)
      try {
        await publish(roomId, media, current.signal, setIsConnected)
      } catch (error) {
        current.abort()
        throw error
      }
    },
  })

  if (stream) {
    return (
      <div className="space-y-3">
        <video
          ref={(element) => {
            if (element) element.srcObject = stream
          }}
          className="aspect-video w-full rounded-xl bg-stage"
          autoPlay
          muted
          playsInline
          aria-label="推流预览"
        />
        <div className="flex items-center justify-between">
          <p role="status" className="text-sm text-muted-foreground">
            {isConnected ? '正在推流' : '正在连接…'}
          </p>
          <Button variant="outline" onClick={() => session.current?.abort()}>
            停止推流
          </Button>
        </div>
      </div>
    )
  }
  return (
    <div className="flex flex-wrap gap-2">
      <Button
        variant="outline"
        disabled={start.isPending}
        onClick={() => start.mutate('camera')}
      >
        <VideoIcon />
        摄像头
      </Button>
      <Button
        variant="outline"
        disabled={start.isPending}
        onClick={() => start.mutate('screen')}
      >
        <MonitorIcon />
        屏幕
      </Button>
    </div>
  )
}
