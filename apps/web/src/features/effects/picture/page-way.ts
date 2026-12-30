import type { Engine } from './engine'
import type { Change, Report, Way } from './way'

const INTERVAL_MS = 1000 / 30
/** Of `readyState`. */
const HAVE_CURRENT_DATA = 2

/** Draws on a canvas in the page. Its clock is in a worker, so it goes on in a background tab. */
export function openPageWay(
  camera: MediaStreamTrack,
  change: Change,
  report: Report,
): Way {
  const video = document.createElement('video')
  video.muted = true
  video.playsInline = true
  let isStopped = false
  let engine: Engine | undefined
  let clock: Worker | undefined
  let output: MediaStreamTrack | undefined
  let due = 0
  // Only for the pace: pictures of a slow camera are drawn repeatedly. Browsers may stop telling, so drawing does not wait for it
  let isNew = false
  let isTold = false
  let reported: { id: number; time: number } | undefined

  function show(track: MediaStreamTrack) {
    video.srcObject = new MediaStream([track])
    // Without a picture, the caller gives up
    video.play().catch(() => {})
  }

  function watch() {
    video.requestVideoFrameCallback?.(() => {
      isNew = isTold = true
      if (!isStopped) watch()
    })
  }

  function tick() {
    if (isStopped) return
    try {
      if (video.readyState >= HAVE_CURRENT_DATA) {
        const isCounted = isNew || !isTold || document.hidden
        isNew = false
        const { videoWidth, videoHeight } = video
        const drawn = engine!.draw(video, videoWidth, videoHeight, isCounted)
        const time = video.currentTime
        if (drawn && (drawn.id !== reported?.id || time !== reported.time)) {
          reported = { id: drawn.id, time }
          report.picture(output!, drawn)
        }
      }
    } catch (error) {
      return report.fail(error)
    }
    const now = performance.now()
    due = Math.max(due + INTERVAL_MS, now)
    clock?.postMessage(due - now)
  }

  async function start() {
    const { createEngine } = await import('./engine')
    if (isStopped) return
    const canvas = document.createElement('canvas')
    engine = createEngine(canvas)
    output = canvas.captureStream().getVideoTracks()[0]!
    clock = new Worker(new URL('./clock.ts', import.meta.url), {
      type: 'module',
    })
    clock.onmessage = tick
    clock.onerror = () => report.fail(new Error('The clock did not start'))
    clock.postMessage(0)
    await engine.change(change)
  }

  show(camera)
  watch()
  start().catch(report.fail)

  return {
    change(next) {
      change = next
      engine?.change(next).catch(report.fail)
    },
    // It reads the camera itself
    releaseCamera: async () => {},
    setCamera(next) {
      engine?.resetMask()
      show(next)
    },
    stop() {
      isStopped = true
      clock?.terminate()
      video.srcObject = null
      output?.stop()
      engine?.close()
    },
  }
}
