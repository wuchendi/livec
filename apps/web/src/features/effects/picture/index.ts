import type { PictureSettings } from '../settings'
import { openPageWay } from './page-way'
import type { Change, Report, Way } from './way'
import { openWorkerWay } from './worker-way'

export type { BlackPicture } from './black'
export { openBlackPicture } from './black'

/** `reduced` has cheaper effects, because the device is too slow. `failed` is the plain camera, although effects are chosen. */
export type PictureState = 'plain' | 'full' | 'reduced' | 'failed'

export interface PictureOutput {
  track: MediaStreamTrack
  state: PictureState
}

export interface PictureEffects {
  readonly output: PictureOutput
  /** The former picture goes on until the first one with these settings. Tries again after a failure. */
  change: (settings: PictureSettings) => void
  /** Stops the own copy of the camera. Resolves when another one can open: phones often allow only one. */
  releaseCamera: () => Promise<void>
  setCamera: (camera: MediaStreamTrack) => void
  stop: () => void
}

/** Seconds without a picture, until the first one with new settings and after it. */
const PATIENCE = 20
const SILENCE = 5

const changesNothing = (settings: PictureSettings) =>
  !settings.smooth &&
  !settings.brighten &&
  (settings.filter === 'none' || !settings.strength) &&
  settings.background === 'none'

/**
 * Puts effects on the picture of a camera. Resolves with the first output, so the room is never shown before its background is there.
 * The caller owns the camera and stops it after `stop`. The signal stops too, and rejects while there is no output. To pause the picture, disable the output, because the camera may be read through a copy.
 */
export function startPicture(
  camera: MediaStreamTrack,
  settings: PictureSettings,
  onChange: (output: PictureOutput) => void,
  signal?: AbortSignal,
): Promise<PictureEffects> {
  let output: PictureOutput | undefined
  let way: Way | undefined
  /** Shows its last picture until the way in the page has one. */
  let silentWay: Way | undefined
  let isInWorker = false
  let change: Change = { id: 0, imageId: 0, settings }
  let watch: ReturnType<typeof setInterval> | undefined
  let isWaiting = false
  let silence = 0
  let isStopped = false
  let resolve: (effects: PictureEffects) => void

  function show(track: MediaStreamTrack, state: PictureState) {
    if (output?.track === track && output.state === state) return
    const isFirst = !output
    output = { track, state }
    if (isFirst) resolve(effects)
    else onChange(output)
  }

  function detach() {
    const former = [silentWay, way]
    silentWay = way = undefined
    clearInterval(watch)
    return () => {
      for (const each of former) each?.stop()
    }
  }

  /** Shows the plain camera before the processed track ends. */
  function showCamera(state: 'plain' | 'failed') {
    const stopFormer = detach()
    show(camera, state)
    stopFormer()
  }

  function fail(error: unknown) {
    console.error('Picture effects failed', error)
    showCamera('failed')
  }

  function wait() {
    isWaiting = true
    silence = 0
  }

  /** The worker does not come back, because it would fail again. */
  function goToPage() {
    silentWay = way
    void silentWay?.releaseCamera()
    wait()
    open(false)
  }

  /** Acts when no picture comes from a camera that delivers. Counts seconds, because the clock goes on while a device sleeps. */
  function check() {
    if (output && (camera.muted || camera.readyState === 'ended')) silence = 0
    else if (++silence >= (isWaiting ? PATIENCE : SILENCE)) {
      if (isInWorker) goToPage()
      else fail(new Error('No picture in time'))
    }
  }

  /** Runs a report only while its way is in use, so a failure counts once. */
  function open(inWorker: boolean) {
    isInWorker = inWorker
    const ifCurrent =
      <T extends unknown[]>(run: (...args: T) => void) =>
      (...args: T) => {
        if (way === own) run(...args)
      }
    const report: Report = {
      picture: ifCurrent((track, { id, isReduced }) => {
        if (id === change.id) isWaiting = false
        if (!isWaiting) silence = 0
        show(track, isReduced ? 'reduced' : 'full')
        silentWay?.stop()
        silentWay = undefined
      }),
      fail: ifCurrent(fail),
    }
    const own = inWorker
      ? openWorkerWay(camera, change, report, ifCurrent(goToPage))
      : openPageWay(camera, change, report)
    way = own
  }

  function apply(next: PictureSettings) {
    const isSameImage = next.image === change.settings.image
    change = {
      id: change.id + 1,
      imageId: change.imageId + (isSameImage ? 0 : 1),
      settings: { ...next },
    }
    if (changesNothing(next)) return showCamera('plain')
    clearInterval(watch)
    watch = setInterval(check, 1000)
    wait()
    if (way) way.change(change)
    else open('OffscreenCanvas' in globalThis)
  }

  const effects: PictureEffects = {
    get output() {
      return output!
    },
    change(next) {
      if (!isStopped) apply(next)
    },
    releaseCamera: async () => way?.releaseCamera(),
    setCamera(next) {
      if (isStopped) return
      camera = next
      silence = 0
      if (way) way.setCamera(next)
      if (output!.state === 'plain' || output!.state === 'failed')
        show(next, output!.state)
    },
    stop() {
      isStopped = true
      detach()()
    },
  }

  return new Promise((done, reject) => {
    resolve = done
    signal?.addEventListener('abort', () => {
      effects.stop()
      reject(signal.reason)
    })
    apply(settings)
  })
}
