import { useMutation } from '@tanstack/react-query'
import { MonitorIcon, SwitchCameraIcon, VideoIcon } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { Consent } from '@/features/effects/consent'
import type { Facing } from '@/features/effects/devices'
import { CAMERA_ENDED, isPhone } from '@/features/effects/devices'
import { EffectsDialog } from '@/features/effects/effects-dialog'
import { Preview } from '@/features/effects/preview'
import type { Effects, Outputs } from '@/features/effects/start-effects'
import { Button } from '@/shared/components/ui/button'
import { explain } from '@/shared/lib/explain'
import type { Capture, Source } from './capture'
import { captureCamera, captureScreen, produce, switchCamera } from './capture'
import type { Publication } from './publish'
import { publish } from './publish'

/** The service ends a broadcast that is interrupted for longer. */
const GRACE_MS = 30_000
const STATS_MS = 2000

/** Publishes the camera or screen with effects while mounted. */
export function BrowserPublisher({ roomId }: { roomId: string }) {
  const [capture, setCapture] = useState<Capture | null>(null)
  const [outputs, setOutputs] = useState<Outputs>()
  /** Set while the user has to agree to show the room. */
  const [proceed, setProceed] = useState<(() => void) | null>(null)
  const [publication, setPublication] = useState<Publication | null>(null)
  const [isConnected, setIsConnected] = useState(false)
  const session = useRef<AbortController>(undefined)
  const effects = useRef<Effects>(undefined)
  const facing = useRef<Facing>('user')
  const hiddenAt = useRef<number>(undefined)

  useEffect(() => () => session.current?.abort(), [])

  const start = useMutation({
    mutationFn: async (source: Source) => {
      const current = (session.current = new AbortController())
      const { signal } = current
      const opened =
        source === 'screen'
          ? await captureScreen()
          : await captureCamera(facing.current)
      const close = () => {
        opened.release()
        setCapture(null)
        setOutputs(undefined)
        setProceed(null)
        setPublication(null)
        setIsConnected(false)
      }
      // The page may have been left while the browser asked for permission
      if (signal.aborted) return close()
      signal.addEventListener('abort', close)
      stopWhenEnded(opened, current)
      setCapture(opened)
      let published: Publication | undefined
      try {
        const produced = await produce(
          opened,
          signal,
          (proceed) => setProceed(() => proceed),
          (outputs) => {
            setOutputs(outputs)
            published?.update().catch((error) => {
              if (signal.aborted) return
              current.abort()
              toast.error(explain(error))
            })
          },
        )
        effects.current = produced.effects
        setProceed(null)
        setOutputs(produced.effects.outputs)
        published = await publish(
          roomId,
          produced.stream,
          signal,
          setIsConnected,
        )
        // The outputs may have changed just before
        await published.update()
        if (!signal.aborted) setPublication(published)
      } catch (error) {
        // Stopping while connecting is no failure
        if (signal.aborted) return
        current.abort()
        throw error
      }
    },
  })

  const change = useMutation({
    mutationFn: async () => {
      const current = session.current
      if (!capture || !effects.current || !current) return
      const before = facing.current
      try {
        facing.current = await switchCamera(capture, effects.current, before)
        // Stopped meanwhile: the new camera must not stay on
        if (current.signal.aborted) return capture.release()
        stopWhenEnded(capture, current)
      } catch (error) {
        if (current.signal.aborted) return
        current.abort()
        throw error
      }
      if (facing.current === before) toast.error('打不开另一个摄像头')
    },
  })

  const isOpen = capture !== null
  const { mutate } = start
  useEffect(() => {
    // Computers keep the camera in the background
    if (!isPhone()) return
    const onChange = () => {
      if (document.hidden) {
        // Not while the browser still asks for permission
        if (!isOpen) return
        session.current?.abort()
        hiddenAt.current = Date.now()
      } else if (hiddenAt.current !== undefined) {
        const isInTime = Date.now() - hiddenAt.current < GRACE_MS
        hiddenAt.current = undefined
        if (isInTime) mutate('camera')
      }
    }
    document.addEventListener('visibilitychange', onChange)
    return () => document.removeEventListener('visibilitychange', onChange)
  }, [isOpen, mutate])
  useWakeLock(isOpen)

  return (
    <div className="space-y-3">
      {capture && outputs && (
        <Preview
          label="推流预览"
          track={outputs.picture?.track ?? capture.picture}
          notice={outputs.notice}
        />
      )}
      {proceed && <Consent onProceed={proceed} />}
      {capture?.notice && (
        <p role="status" className="text-sm text-destructive">
          {capture.notice}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2">
        {capture ? (
          <>
            <p className="mr-auto text-sm text-muted-foreground tabular-nums">
              <span role="status">
                {!outputs
                  ? !proceed && '正在准备特效…'
                  : isConnected
                    ? '正在推流'
                    : '正在连接…'}
              </span>
              {isConnected && publication && (
                <Statistics publication={publication} />
              )}
            </p>
            {capture.source === 'camera' && isPhone() && (
              <Button
                variant="outline"
                disabled={!publication || change.isPending}
                onClick={() => change.mutate()}
              >
                <SwitchCameraIcon />
                切换摄像头
              </Button>
            )}
            <Button variant="outline" onClick={() => session.current?.abort()}>
              停止推流
            </Button>
          </>
        ) : (
          <>
            <Button
              variant="outline"
              disabled={start.isPending}
              onClick={() => start.mutate('camera')}
            >
              <VideoIcon />
              摄像头
            </Button>
            {!isPhone() && (
              <Button
                variant="outline"
                disabled={start.isPending}
                onClick={() => start.mutate('screen')}
              >
                <MonitorIcon />
                屏幕
              </Button>
            )}
          </>
        )}
        {/* Always at this place, so it stays open while a phone returns to the page */}
        <EffectsDialog
          outputs={outputs}
          isDisabled={!outputs && (start.isPending || capture !== null)}
        />
      </div>
      {!capture && isPhone() && (
        <p className="text-sm text-muted-foreground">
          直播时请停在这个页面。离开或锁屏会中断推流，30 秒内回来会自动继续。
        </p>
      )}
    </div>
  )
}

/** The browser's own "stop sharing" button ends the picture, and so does another app that takes the camera. */
function stopWhenEnded({ picture, source }: Capture, session: AbortController) {
  picture.addEventListener('ended', () => {
    if (session.signal.aborted) return
    session.abort()
    if (source === 'camera') toast.error(`${CAMERA_ENDED}，推流已停止`)
  })
}

/** Keeps the screen of a phone on; where this is not possible, everything else still works. */
function useWakeLock(isNeeded: boolean) {
  useEffect(() => {
    if (!isNeeded) return
    const lock = navigator.wakeLock?.request('screen')
    lock?.catch(() => {})
    return () => void lock?.then((l) => l.release()).catch(() => {})
  }, [isNeeded])
}

function Statistics({ publication }: { publication: Publication }) {
  const [text, setText] = useState('')
  useEffect(() => {
    let bytes: number | undefined
    const timer = setInterval(async () => {
      const stats = await publication.stats()
      if (!stats) return
      // The count starts again with every connection
      const sent = Math.max(0, stats.bytes - (bytes ?? stats.bytes))
      const isFirst = bytes === undefined
      bytes = stats.bytes
      if (isFirst || !stats.width) return
      const rate = (sent * 8) / STATS_MS / 1000
      setText(
        ` · ${stats.width}×${stats.height} · ${Math.round(stats.fps ?? 0)} 帧/秒 · ${rate.toFixed(1)} Mbps`,
      )
    }, STATS_MS)
    return () => clearInterval(timer)
  }, [publication])
  return text
}
