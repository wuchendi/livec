import type { PictureSettings } from '../settings'

/** Settings on their way to the drawing code. */
export interface Change {
  id: number
  settings: PictureSettings
  /** Changes with the image, because blobs lose their identity on the way to a worker. */
  imageId: number
}

export interface Drawn {
  /** Of the change that the picture was drawn with. */
  id: number
  isReduced: boolean
}

/** Where pictures are drawn. It never reports before it was returned. */
export interface Way {
  change: (change: Change) => void
  /** The last picture stays until the next camera. */
  releaseCamera: () => Promise<void>
  setCamera: (camera: MediaStreamTrack) => void
  /** Releases everything, also the output track. */
  stop: () => void
}

export interface Report {
  /** After every new picture, so that a silent way can be noticed. */
  picture: (track: MediaStreamTrack, drawn: Drawn) => void
  fail: (error: unknown) => void
}

/** Chrome and Edge have both classes in the page. */
interface PageStreams {
  MediaStreamTrackProcessor?: new (init: {
    track: MediaStreamTrack
  }) => { readable: ReadableStream<VideoFrame> }
  MediaStreamTrackGenerator?: new (init: {
    kind: 'video'
  }) => MediaStreamTrack & { writable: WritableStream<VideoFrame> }
}
/** Safari follows the standard and has both in workers only. */
interface WorkerStreams {
  MediaStreamTrackProcessor?: PageStreams['MediaStreamTrackProcessor']
  VideoTrackGenerator?: new () => {
    track: MediaStreamTrack
    writable: WritableStream<VideoFrame>
  }
}
export const pageStreams = () => globalThis as PageStreams
export const workerStreams = () => globalThis as WorkerStreams

export interface WorkerAbilities {
  hasWebgl: boolean
  hasTracks: boolean
}

/** `streams` and `tracks` name what goes to the worker and back; `page` works without it. */
export function chooseWay(
  { MediaStreamTrackProcessor, MediaStreamTrackGenerator }: PageStreams,
  { hasWebgl, hasTracks }: WorkerAbilities,
): 'streams' | 'tracks' | 'page' {
  if (!hasWebgl) return 'page'
  if (MediaStreamTrackProcessor && MediaStreamTrackGenerator) return 'streams'
  return hasTracks ? 'tracks' : 'page'
}

export type Feed = ReadableStream<VideoFrame> | MediaStreamTrack

export type ToWorker =
  | {
      type: 'start'
      feed: Feed
      writable?: WritableStream<VideoFrame>
      change: Change
    }
  | { type: 'camera'; feed: Feed }
  | { type: 'release' }
  | { type: 'change'; change: Change }
  | { type: 'stop' }

export type FromWorker =
  | ({ type: 'ready' } & WorkerAbilities)
  | { type: 'track'; track: MediaStreamTrack }
  | { type: 'picture'; drawn: Drawn }
  | { type: 'failed'; message: string }
  | { type: 'released' }
