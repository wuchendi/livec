import type { Change, Feed, FromWorker, Report, ToWorker, Way } from './way'
import { chooseWay, pageStreams } from './way'

const PING_MS = 10_000

/** Draws in a worker. `giveUp` is called when the browser cannot do that. */
export function openWorkerWay(
  camera: MediaStreamTrack,
  change: Change,
  report: Report,
  giveUp: () => void,
): Way {
  const worker = new Worker(new URL('./worker.ts', import.meta.url), {
    type: 'module',
  })
  let way: 'streams' | 'tracks' | undefined
  let copy: MediaStreamTrack | undefined
  let output: MediaStreamTrack | undefined
  let released: (() => void) | undefined
  let unanswered = 0

  const post = (message: ToWorker, transfer: unknown[] = []) =>
    worker.postMessage(message, transfer as Transferable[])

  /** Sends a copy of the camera, because a track that moves to a worker is gone from the page, and because the end of a copy ends its stream. */
  function send(create: (feed: Feed) => ToWorker, transfer: unknown[] = []) {
    const former = copy
    copy = camera.clone()
    try {
      const feed =
        way === 'streams'
          ? new (pageStreams().MediaStreamTrackProcessor!)({ track: copy })
              .readable
          : copy
      post(create(feed), [feed, ...transfer])
    } finally {
      former?.stop()
    }
  }

  function start() {
    if (way === 'tracks')
      return send((feed) => ({ type: 'start', feed, change }))
    const generator = new (pageStreams().MediaStreamTrackGenerator!)({
      kind: 'video',
    })
    output = generator
    const { writable } = generator
    send((feed) => ({ type: 'start', feed, writable, change }), [writable])
  }

  worker.onmessage = ({ data }: MessageEvent<FromWorker>) => {
    if (data.type === 'ready') {
      const chosen = chooseWay(pageStreams(), data)
      if (chosen === 'page') return giveUp()
      way = chosen
      try {
        start()
      } catch {
        giveUp()
      }
    } else if (data.type === 'track') output = data.track
    else if (data.type === 'picture') report.picture(output!, data.drawn)
    else if (data.type === 'failed') report.fail(new Error(data.message))
    else if (data.type === 'released') released?.()
    else unanswered = 0
  }
  worker.onerror = (event) => {
    event.preventDefault()
    report.fail(new Error(event.message || 'The worker did not start'))
  }
  // A worker that dies does not always tell
  const watchdog = setInterval(() => {
    if (unanswered++ === 2) report.fail(new Error('The worker is silent'))
    post({ type: 'ping' })
  }, PING_MS)

  return {
    change(next) {
      change = next
      if (way) post({ type: 'change', change })
    },
    releaseCamera() {
      copy?.stop()
      if (way !== 'tracks') return Promise.resolve()
      // A copy that moved to the worker has to be stopped there
      post({ type: 'release' })
      return new Promise((resolve) => (released = resolve))
    },
    setCamera(next) {
      camera = next
      if (way) send((feed) => ({ type: 'camera', feed }))
    },
    stop() {
      clearInterval(watchdog)
      worker.onmessage = worker.onerror = null
      copy?.stop()
      output?.stop()
      released?.()
      post({ type: 'stop' })
      setTimeout(() => worker.terminate(), 2000)
    },
  }
}
