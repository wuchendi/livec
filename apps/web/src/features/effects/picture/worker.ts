import type { Engine } from './engine'
import { createEngine } from './engine'
import { createTimeline, pump } from './pump'
import type { Drawn, Feed, FromWorker, ToWorker } from './way'
import { workerStreams } from './way'

const post = (message: FromWorker, transfer: Transferable[] = []) =>
  self.postMessage(message, { transfer })
const fail = (error: unknown) =>
  post({ type: 'failed', message: String(error) })

const canvas = new OffscreenCanvas(1, 1)
let engine: Engine | undefined
let writer: WritableStreamDefaultWriter<VideoFrame> | undefined
let closeFeed: (() => void) | undefined
let pumping: Promise<void> | undefined
let reported: Drawn | undefined
const nextTimestamp = createTimeline()

/** The former camera is stopped but still read, so that pictures on their way get closed. */
function open(feed: Feed) {
  closeFeed?.()
  engine!.resetMask()
  const track = feed instanceof ReadableStream ? undefined : feed
  const { MediaStreamTrackProcessor } = workerStreams()
  const pictures =
    feed instanceof ReadableStream
      ? feed
      : new MediaStreamTrackProcessor!({ track: feed }).readable
  let isOpen = true
  let isNew = true
  let drawn: Drawn | undefined
  closeFeed = () => {
    isOpen = false
    track?.stop()
  }
  pumping = pump(
    pictures.getReader(),
    writer!,
    (picture) => {
      const { displayWidth, displayHeight, timestamp, duration } = picture
      if (isOpen) drawn = engine!.draw(picture, displayWidth, displayHeight)
      if (!isOpen || !drawn) return
      const made = new VideoFrame(canvas, {
        timestamp: nextTimestamp(timestamp, isNew),
        duration: duration ?? undefined,
      })
      isNew = false
      return made
    },
    () => {
      if (
        !isOpen ||
        !drawn ||
        (drawn.id === reported?.id && drawn.isReduced === reported.isReduced)
      )
        return
      reported = drawn
      post({ type: 'picture', drawn })
    },
  ).catch((error) => {
    if (isOpen) fail(error)
  })
}

self.onmessage = ({ data }: MessageEvent<ToWorker>) => {
  try {
    if (data.type === 'start') {
      engine = createEngine(canvas)
      let { writable } = data
      if (!writable) {
        const generator = new (workerStreams().VideoTrackGenerator!)()
        writable = generator.writable
        const { track } = generator
        post({ type: 'track', track }, [track as unknown as Transferable])
      }
      writer = writable.getWriter()
      engine.change(data.change).catch(fail)
      open(data.feed)
    } else if (data.type === 'change') engine!.change(data.change).catch(fail)
    else if (data.type === 'camera') open(data.feed)
    else if (data.type === 'release') {
      closeFeed?.()
      post({ type: 'released' })
    } else if (data.type === 'ping') post({ type: 'pong' })
    else {
      closeFeed?.()
      engine?.close()
      void Promise.resolve(pumping).then(() => self.close())
    }
  } catch (error) {
    fail(error)
  }
}

const gl = new OffscreenCanvas(1, 1).getContext('webgl2')
gl?.getExtension('WEBGL_lose_context')?.loseContext()
const { MediaStreamTrackProcessor, VideoTrackGenerator } = workerStreams()
post({
  type: 'ready',
  hasWebgl: !!gl,
  hasTracks: !!MediaStreamTrackProcessor && !!VideoTrackGenerator,
})
