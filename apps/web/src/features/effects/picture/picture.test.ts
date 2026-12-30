import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { FakeStream, FakeTrack } from '@/test/media'
import type { PictureSettings } from '../settings'
import { DEFAULTS } from '../settings'
import type { PictureOutput } from './index'
import { startPicture } from './index'
import type { FromWorker, ToWorker } from './way'
import { chooseWay } from './way'

const engine = vi.hoisted(() => ({
  change: vi.fn(),
  resetMask: vi.fn(),
  draw: vi.fn(),
  close: vi.fn(),
}))
const createEngine = vi.hoisted(() => vi.fn())
vi.mock('./engine', () => ({ createEngine }))

class Camera extends FakeTrack {
  copies: Camera[] = []
  constructor() {
    super('video')
  }
  clone = () => {
    const copy = new Camera()
    this.copies.push(copy)
    return copy
  }
}
const asTrack = (track: FakeTrack) => track as unknown as MediaStreamTrack

class FakeWorker {
  static all: FakeWorker[] = []
  onmessage: ((event: { data: unknown }) => void) | null = null
  onerror: ((event: unknown) => void) | null = null
  sent: ToWorker[] = []
  isTerminated = false
  constructor(readonly url: URL) {
    FakeWorker.all.push(this)
  }
  postMessage(message: ToWorker) {
    this.sent.push(message)
  }
  terminate() {
    this.isTerminated = true
  }
  answer(message: FromWorker) {
    this.onmessage?.({ data: message })
  }
  types = () => this.sent.map(({ type }) => type)
}

class FakeGenerator extends FakeTrack {
  writable = {}
  constructor() {
    super('video')
    made.push(this)
  }
}
let made: FakeTrack[] = []

const settings = (some: Partial<PictureSettings> = {}) => ({
  ...DEFAULTS.picture,
  ...some,
})
const drawn = (id: number, isReduced = false): FromWorker => ({
  type: 'picture',
  drawn: { id, isReduced },
})
const READY = { type: 'ready', hasWebgl: true, hasTracks: false } as const
const WARM = settings({ filter: 'warm' })

let camera: Camera
const onChange = vi.fn<(output: PictureOutput) => void>()
const states = () => onChange.mock.calls.map(([{ state }]) => state)
const worker = () => FakeWorker.all.at(-1)!

beforeEach(() => {
  vi.useFakeTimers()
  vi.resetAllMocks()
  vi.spyOn(console, 'error').mockImplementation(() => {})
  camera = new Camera()
  FakeWorker.all = []
  made = []
  createEngine.mockReturnValue(engine)
  engine.change.mockResolvedValue(undefined)
  vi.stubGlobal('Worker', FakeWorker)
  vi.stubGlobal('OffscreenCanvas', class {})
  vi.stubGlobal('MediaStream', FakeStream)
  vi.stubGlobal('MediaStreamTrackGenerator', FakeGenerator)
  vi.stubGlobal(
    'MediaStreamTrackProcessor',
    class {
      readable = {}
    },
  )
})
afterEach(() => vi.restoreAllMocks())

/** Finishes a picture in every second. */
async function goOn(seconds: number, id = 1) {
  for (let i = 0; i < seconds; i++) {
    worker().answer(drawn(id))
    await vi.advanceTimersByTimeAsync(1000)
  }
}

/** Starts with effects in the worker. */
async function start(first = WARM) {
  const starting = startPicture(asTrack(camera), first, onChange)
  worker().answer(READY)
  worker().answer(drawn(1))
  return starting
}

it('chooses the way by what the page and the worker have', () => {
  const page = {
    MediaStreamTrackProcessor: class {} as never,
    MediaStreamTrackGenerator: class {} as never,
  }
  const both = { hasWebgl: true, hasTracks: true }
  expect(chooseWay(page, { hasWebgl: true, hasTracks: false })).toBe('streams')
  expect(chooseWay({}, both)).toBe('tracks')
  expect(chooseWay({}, { hasWebgl: true, hasTracks: false })).toBe('page')
  expect(chooseWay(page, { hasWebgl: false, hasTracks: true })).toBe('page')
})

it('gives the camera itself while nothing is chosen, and loads nothing', async () => {
  for (const nothing of [
    settings(),
    settings({ filter: 'warm', strength: 0 }),
  ]) {
    const { output } = await startPicture(asTrack(camera), nothing, onChange)
    expect(output).toEqual({ track: camera, state: 'plain' })
  }
  expect(FakeWorker.all).toHaveLength(0)
  expect(onChange).not.toHaveBeenCalled()
})

it('resolves only with the first finished picture', async () => {
  let isKnown = false
  const starting = startPicture(asTrack(camera), WARM, onChange)
  void starting.then(() => (isKnown = true))
  worker().answer(READY)
  await vi.advanceTimersByTimeAsync(5000)
  expect(isKnown).toBe(false)
  worker().answer(drawn(1))
  const { output } = await starting
  expect(output).toEqual({ track: made[0], state: 'full' })
  await goOn(60)
  expect(output.state).toBe('full')
})

it('keeps the plain camera until the first picture, and returns to it at once', async () => {
  const effects = await startPicture(asTrack(camera), settings(), onChange)
  effects.change(WARM)
  worker().answer(READY)
  expect(effects.output.track).toBe(camera)
  worker().answer(drawn(2))
  worker().answer(drawn(2, true))
  expect(effects.output).toEqual({ track: made[0], state: 'reduced' })
  // The camera is shown before the processed track ends
  onChange.mockImplementationOnce(() => expect(made[0]!.isStopped).toBe(false))
  effects.change(settings())
  expect(states()).toEqual(['full', 'reduced', 'plain'])
  expect(made[0]!.isStopped).toBe(true)
  expect(camera.copies[0]!.isStopped).toBe(true)
  expect(camera.isStopped).toBe(false)
  worker().answer(drawn(2))
  await vi.advanceTimersByTimeAsync(2000)
  expect(worker().isTerminated).toBe(true)
  expect(effects.output.state).toBe('plain')
})

it('tells the worker when the image is another one', async () => {
  const image = new Blob(['a'])
  const effects = await start(settings({ background: 'image', image }))
  effects.change(settings({ background: 'image', image, smooth: 1 }))
  effects.change(settings({ background: 'image', image: new Blob(['b']) }))
  const ids = worker().sent.flatMap((m) =>
    'change' in m ? [m.change.imageId] : [],
  )
  expect(ids[1]).toBe(ids[0])
  expect(ids[2]).not.toBe(ids[1])
})

it('keeps the output for another camera, and stops only its own copies', async () => {
  const effects = await start()
  const next = new Camera()
  effects.setCamera(asTrack(next))
  expect(worker().types()).toEqual(['start', 'camera'])
  expect(effects.output.track).toBe(made[0])
  expect(camera.copies[0]!.isStopped).toBe(true)
  effects.stop()
  expect(next.copies[0]!.isStopped).toBe(true)
  expect([camera.isStopped, next.isStopped]).toEqual([false, false])
  effects.change(settings({ smooth: 1 }))
  expect(FakeWorker.all).toHaveLength(1)
})

it('closes its copy before another camera opens, and keeps the output', async () => {
  const effects = await start()
  await effects.releaseCamera()
  expect(camera.copies[0]!.isStopped).toBe(true)
  expect(made[0]!.isStopped).toBe(false)
  effects.setCamera(asTrack(new Camera()))
  expect(worker().types().at(-1)).toBe('camera')
})

it('waits until a worker has closed the copy that moved there', async () => {
  vi.stubGlobal('MediaStreamTrackGenerator', undefined)
  const starting = startPicture(asTrack(camera), WARM, onChange)
  worker().answer({ ...READY, hasTracks: true })
  worker().answer({ type: 'track', track: asTrack(new FakeTrack('video')) })
  worker().answer(drawn(1))
  const effects = await starting
  const isFree = vi.fn()
  void effects.releaseCamera().then(isFree)
  await vi.advanceTimersByTimeAsync(100)
  expect(worker().types().at(-1)).toBe('release')
  expect(isFree).not.toHaveBeenCalled()
  worker().answer({ type: 'released' })
  await vi.advanceTimersByTimeAsync(0)
  expect(isFree).toHaveBeenCalled()
  // A worker that is gone holds no camera
  const release = effects.releaseCamera()
  effects.stop()
  await release
})

it('stops with the signal, also before the first picture', async () => {
  const session = new AbortController()
  const starting = startPicture(asTrack(camera), WARM, onChange, session.signal)
  worker().answer(READY)
  session.abort()
  await expect(starting).rejects.toBe(session.signal.reason)
  expect(camera.copies[0]!.isStopped).toBe(true)
  expect(made[0]!.isStopped).toBe(true)
  await vi.advanceTimersByTimeAsync(2000)
  expect(worker().isTerminated).toBe(true)
})

it('passes on another camera while nothing is chosen', async () => {
  const effects = await startPicture(asTrack(camera), settings(), onChange)
  const next = new Camera()
  effects.setCamera(asTrack(next))
  expect(onChange.mock.calls).toEqual([[{ track: next, state: 'plain' }]])
})

it('uses the track that a worker with its own classes sends', async () => {
  vi.stubGlobal('MediaStreamTrackGenerator', undefined)
  const starting = startPicture(asTrack(camera), WARM, onChange)
  worker().answer({ ...READY, hasTracks: true })
  expect(worker().sent[0]).toMatchObject({ feed: camera.copies[0] })
  const track = new FakeTrack('video')
  worker().answer({ type: 'track', track: asTrack(track) })
  worker().answer(drawn(1))
  expect((await starting).output.track).toBe(track)
})

const failures: [string, () => void][] = [
  ['an error', () => worker().answer({ type: 'failed', message: 'lost' })],
  ['a dead worker', () => worker().onerror?.(new Event('error'))],
]
it.each(failures)(
  'returns to the camera once after %s, and can try again',
  async (_, breakIt) => {
    const effects = await start()
    const broken = worker()
    const { onerror } = broken
    breakIt()
    broken.answer({ type: 'failed', message: 'again' })
    onerror?.(new Event('error'))
    await vi.advanceTimersByTimeAsync(60_000)
    expect(onChange.mock.calls).toEqual([[{ track: camera, state: 'failed' }]])
    expect(made[0]!.isStopped).toBe(true)
    expect(broken.isTerminated).toBe(true)

    effects.change(WARM)
    worker().answer(READY)
    worker().answer(drawn(2))
    expect(effects.output).toEqual({ track: made[1], state: 'full' })
    effects.stop()
  },
)

it('can try again right when it hears of a failure', async () => {
  const effects = await start()
  onChange.mockImplementationOnce(() => effects.change(WARM))
  worker().answer({ type: 'failed', message: 'lost' })
  expect(FakeWorker.all).toHaveLength(2)
  worker().answer(READY)
  worker().answer(drawn(2))
  expect(effects.output).toEqual({ track: made[1], state: 'full' })
  expect(made[1]!.isStopped).toBe(false)
})

it('waits for pictures while the camera is muted, ended or just changed', async () => {
  fakePage()
  const effects = await start()
  camera.muted = true
  await vi.advanceTimersByTimeAsync(60_000)
  effects.change(WARM)
  await vi.advanceTimersByTimeAsync(60_000)
  camera.muted = false
  await vi.advanceTimersByTimeAsync(3000)
  await goOn(1, 2)
  camera.stop()
  await vi.advanceTimersByTimeAsync(60_000)
  const next = new Camera()
  effects.setCamera(asTrack(next))
  await vi.advanceTimersByTimeAsync(3000)
  expect(FakeWorker.all).toHaveLength(1)
  await vi.advanceTimersByTimeAsync(2000)
  expect(FakeWorker.all).toHaveLength(2)
  // The way in the page waits too
  next.muted = true
  await vi.advanceTimersByTimeAsync(60_000)
  expect(onChange).not.toHaveBeenCalled()
  next.muted = false
  await vi.advanceTimersByTimeAsync(20_000)
  expect(onChange.mock.calls).toEqual([[{ track: next, state: 'failed' }]])
})

/** What the way in the page needs. */
function fakePage() {
  const output = new FakeTrack('video')
  const video = document.createElement('video')
  vi.spyOn(video, 'play').mockResolvedValue(undefined)
  Object.defineProperties(video, {
    readyState: { value: 4 },
    srcObject: { value: null, writable: true },
    currentTime: { value: 0, writable: true },
  })
  const canvas = { captureStream: () => new FakeStream([output]) }
  vi.spyOn(document, 'createElement').mockImplementation(
    (name: string) => (name === 'video' ? video : canvas) as HTMLElement,
  )
  engine.draw.mockReturnValue({ id: 1, isReduced: false })
  /** The worker is then the clock. */
  const tick = () => worker().onmessage?.({ data: null })
  return { tick, output, video }
}

it('goes on in the page after 5 s without a picture from the worker', async () => {
  const { tick, output, video } = fakePage()
  const effects = await start()
  const silent = worker()
  await vi.advanceTimersByTimeAsync(5000)
  expect(FakeWorker.all).toHaveLength(2)
  // The last picture stays until the page has one, and the camera is read once
  await vi.advanceTimersByTimeAsync(15_000)
  silent.answer(drawn(1, true))
  silent.answer({ type: 'failed', message: 'late' })
  expect(onChange).not.toHaveBeenCalled()
  expect(made[0]!.isStopped).toBe(false)
  expect(camera.copies[0]!.isStopped).toBe(true)

  onChange.mockImplementationOnce(() => expect(made[0]!.isStopped).toBe(false))
  for (let time = 1; time <= 60; time++) {
    Object.assign(video, { currentTime: time })
    tick()
    await vi.advanceTimersByTimeAsync(1000)
  }
  expect(onChange.mock.calls).toEqual([[{ track: output, state: 'full' }]])
  expect(made[0]!.isStopped).toBe(true)
  expect(silent.isTerminated).toBe(true)
  effects.change(settings({ smooth: 1 }))
  expect(engine.change).toHaveBeenCalledTimes(2)
  expect(FakeWorker.all).toHaveLength(2)
})

it.each([
  ['draws nothing', () => {}],
  [
    'fails',
    (tick: () => void) => {
      engine.draw.mockImplementation(() => {
        throw new Error('lost')
      })
      tick()
    },
  ],
])('returns to the camera once when the page %s either', async (_, breakIt) => {
  const { tick, output } = fakePage()
  await start()
  const silent = worker()
  await vi.advanceTimersByTimeAsync(5000)
  const clock = worker()
  breakIt(tick)
  await vi.advanceTimersByTimeAsync(60_000)
  expect(onChange.mock.calls).toEqual([[{ track: camera, state: 'failed' }]])
  for (const track of [made[0]!, output, camera.copies[0]!])
    expect(track.isStopped).toBe(true)
  for (const { isTerminated } of [silent, clock])
    expect(isTerminated).toBe(true)
  expect(engine.close).toHaveBeenCalledOnce()
  expect(camera.isStopped).toBe(false)
})

it('releases both ways when it stops between them', async () => {
  const { output } = fakePage()
  const effects = await start()
  await vi.advanceTimersByTimeAsync(5000)
  effects.stop()
  await vi.advanceTimersByTimeAsync(2000)
  expect([made[0]!.isStopped, output.isStopped]).toEqual([true, true])
  expect(FakeWorker.all.map((w) => w.isTerminated)).toEqual([true, true])
})

it('gives each way 20 s for its first picture, at the start and after a change', async () => {
  const { tick, output } = fakePage()
  const starting = startPicture(asTrack(camera), WARM, onChange)
  worker().answer(READY)
  await vi.advanceTimersByTimeAsync(19_000)
  expect(FakeWorker.all).toHaveLength(1)
  await vi.advanceTimersByTimeAsync(21_000)
  const effects = await starting
  expect(effects.output).toEqual({ track: camera, state: 'failed' })
  expect(onChange).not.toHaveBeenCalled()

  effects.change(WARM)
  const second = worker()
  second.answer(READY)
  second.answer(drawn(2))
  effects.change(settings({ background: 'blur' }))
  second.answer(drawn(2, true))
  await vi.advanceTimersByTimeAsync(19_000)
  expect(worker()).toBe(second)
  await vi.advanceTimersByTimeAsync(1000)
  engine.draw.mockReturnValue({ id: 3, isReduced: false })
  tick()
  expect(states()).toEqual(['full', 'reduced', 'full'])
  expect(effects.output.track).toBe(output)
})

/** The way in the page, up to its first tick. */
async function startInPage() {
  const page = fakePage()
  const starting = startPicture(asTrack(camera), WARM, onChange)
  worker().answer({ ...READY, hasWebgl: false })
  await vi.waitFor(() => expect(FakeWorker.all).toHaveLength(2))
  return { starting, ...page }
}

it('draws in the page where the worker cannot, by the clock of a worker', async () => {
  const { starting, tick, output, video } = await startInPage()
  tick()
  const effects = await starting
  expect(effects.output).toEqual({ track: output, state: 'full' })
  tick()
  expect(engine.draw).toHaveBeenCalledTimes(2)
  effects.setCamera(asTrack(new Camera()))
  expect(engine.resetMask).toHaveBeenCalled()
  expect(effects.output.track).toBe(output)

  const clock = worker()
  effects.stop()
  expect(clock.isTerminated).toBe(true)
  expect(output.isStopped).toBe(true)
  expect(video.srcObject).toBeNull()
  expect(engine.close).toHaveBeenCalled()
  expect(camera.isStopped).toBe(false)
})

it('returns to the camera when the page draws nothing new', async () => {
  const { starting, tick, video } = await startInPage()
  tick()
  await starting
  for (let time = 1; time <= 10; time++) {
    Object.assign(video, { currentTime: time })
    tick()
    await vi.advanceTimersByTimeAsync(1000)
  }
  expect(onChange).not.toHaveBeenCalled()
  // The last picture is drawn again and again
  for (let i = 0; i < 5; i++) {
    tick()
    await vi.advanceTimersByTimeAsync(1000)
  }
  expect(states()).toEqual(['failed'])
})

it('returns to the camera when drawing in the page fails', async () => {
  const { starting, tick, output } = await startInPage()
  tick()
  await starting
  engine.draw.mockImplementation(() => {
    throw new Error('lost')
  })
  tick()
  tick()
  expect(states()).toEqual(['failed'])
  expect(output.isStopped).toBe(true)
  expect(engine.close).toHaveBeenCalledOnce()
})
