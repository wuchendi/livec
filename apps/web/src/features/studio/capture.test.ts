import { beforeEach, expect, it, vi } from 'vitest'
import type { Outputs } from '@/features/effects/start-effects'
import { startEffects } from '@/features/effects/start-effects'
import { FakeStream, FakeTrack } from '@/test/media'
import { captureCamera, captureScreen, produce, switchCamera } from './capture'

vi.mock('@/features/effects/start-effects')

const getUserMedia =
  vi.fn<(constraints: MediaStreamConstraints) => Promise<FakeStream>>()
const getDisplayMedia =
  vi.fn<(options: DisplayMediaStreamOptions) => Promise<FakeStream>>()
const missing = () => new DOMException('', 'NotFoundError')
const mixed = new FakeTrack('audio')
let sources: FakeTrack[]
let isClosed: boolean
let outputs: Outputs
let onChange: (outputs: Outputs) => void

beforeEach(() => {
  getUserMedia.mockReset()
  getDisplayMedia.mockReset()
  sources = []
  isClosed = false
  vi.mocked(startEffects).mockImplementation(
    async (devices, _, __, listener) => {
      outputs = {
        picture: devices.camera && { track: devices.camera, state: 'plain' },
        sound: devices.microphone,
      }
      onChange = listener
      return effects
    },
  )
  vi.stubGlobal('MediaStream', FakeStream)
  vi.stubGlobal(
    'AudioContext',
    class {
      createMediaStreamDestination = () => ({ stream: new FakeStream([mixed]) })
      createMediaStreamSource = (stream: FakeStream) => {
        const [track] = stream.getTracks()
        return {
          connect: () => void sources.push(track!),
          disconnect: () => {
            sources = sources.filter((source) => source !== track)
          },
        }
      }
      close = async () => {
        isClosed = true
      }
    },
  )
  vi.stubGlobal('navigator', {
    userAgent: '',
    mediaDevices: { getUserMedia, getDisplayMedia },
  })
})

const camera = () => new FakeStream([new FakeTrack('video')])

const asTrack = (track: FakeTrack) => track as unknown as MediaStreamTrack
const releaseCamera = vi.fn(async () => {})
const setCamera = vi.fn()
const effects = {
  get outputs() {
    return outputs
  },
  releaseCamera,
  setCamera,
}

it('says that there is no microphone', async () => {
  getUserMedia.mockRejectedValueOnce(missing()).mockResolvedValueOnce(camera())
  const capture = await captureCamera('user')
  expect(capture.notice).toBe('没有找到麦克风，观众听不到声音。')
})

it('sends the outputs of the effects, and the next ones', async () => {
  const opened = [new FakeTrack('video'), new FakeTrack('audio')]
  getUserMedia.mockResolvedValue(new FakeStream(opened))
  const capture = await captureCamera('user')
  const listener = vi.fn()
  const { signal } = new AbortController()
  const { stream } = await produce(capture, signal, vi.fn(), listener)
  expect(stream.getTracks()).toEqual(opened)
  const next: Outputs = {
    picture: { track: asTrack(new FakeTrack('video')), state: 'full' },
    sound: asTrack(new FakeTrack('audio')),
  }
  listener.mockImplementation(() =>
    expect(stream.getTracks()).toEqual([next.picture!.track, next.sound]),
  )
  onChange(next)
  expect(listener).toHaveBeenCalledWith(next)
  capture.release()
  expect(opened.every((track) => track.isStopped)).toBe(true)
})

it('asks for enough pictures of a screen that stands still, where the browser can', async () => {
  const picture = new FakeTrack('video')
  const apply = vi.spyOn(picture, 'applyConstraints')
  apply.mockRejectedValue(new DOMException('', 'OverconstrainedError'))
  getDisplayMedia.mockResolvedValue(new FakeStream([picture]))
  getUserMedia.mockRejectedValue(missing())
  expect((await captureScreen()).picture).toBe(picture)
  expect(apply.mock.lastCall![0]).toMatchObject({
    width: { max: 1920 },
    frameRate: { min: 5, max: 30 },
  })
})

it('mixes the processed microphone into the sound of the screen', async () => {
  const picture = new FakeTrack('video')
  const sound = new FakeTrack('audio')
  const voice = new FakeTrack('audio')
  getDisplayMedia.mockResolvedValue(new FakeStream([picture, sound]))
  getUserMedia.mockResolvedValue(new FakeStream([voice]))
  const capture = await captureScreen()
  expect(capture.notice).toBeUndefined()
  const session = new AbortController()
  const { stream } = await produce(capture, session.signal, vi.fn(), vi.fn())
  const [devices] = vi.mocked(startEffects).mock.lastCall!
  expect(devices.camera).toBeUndefined()
  expect(devices.microphone).toBe(voice)
  expect(stream.getTracks()).toEqual([picture, mixed])
  expect(sources).toEqual([sound, voice])
  const louder = new FakeTrack('audio')
  onChange({ sound: asTrack(louder) })
  expect(sources).toEqual([sound, louder])
  expect(stream.getTracks()).toEqual([picture, mixed])
  session.abort()
  expect(isClosed).toBe(true)
  capture.release()
  expect([picture, sound, voice].every((t) => t.isStopped)).toBe(true)
})

it('shares the screen without a microphone and says so', async () => {
  const shared = camera()
  getDisplayMedia.mockResolvedValue(shared)
  getUserMedia.mockRejectedValue(missing())
  const capture = await captureScreen()
  const { signal } = new AbortController()
  const { stream } = await produce(capture, signal, vi.fn(), vi.fn())
  expect(stream.getTracks()).toEqual(shared.getTracks())
  expect(capture.notice).toBe('没有麦克风和屏幕的声音，观众听不到声音。')
  expect(getDisplayMedia.mock.lastCall![0].video).toEqual({
    width: { max: 1920 },
    height: { max: 1080 },
    frameRate: { max: 30 },
  })
})

async function openFront() {
  const front = camera()
  getUserMedia.mockResolvedValueOnce(front)
  return { capture: await captureCamera('user'), old: front.getTracks()[0]! }
}

it('switches the camera after closing the old one and its copy', async () => {
  const { capture, old } = await openFront()
  const next = camera()
  getUserMedia.mockImplementation(async () => {
    expect(old.isStopped).toBe(true)
    expect(releaseCamera).toHaveBeenCalled()
    return next
  })
  expect(await switchCamera(capture, effects, 'user')).toBe('environment')
  expect(capture.picture).toBe(next.getTracks()[0])
  expect(setCamera).toHaveBeenLastCalledWith(capture.picture)
  capture.release()
  expect(next.getTracks()[0]!.isStopped).toBe(true)
})

it('opens the next camera only when the copy of the former one is gone', async () => {
  const { capture } = await openFront()
  let release = () => {}
  releaseCamera.mockReturnValueOnce(new Promise((r) => (release = r)))
  getUserMedia.mockClear()
  getUserMedia.mockResolvedValueOnce(camera())
  const switching = switchCamera(capture, effects, 'user')
  await Promise.resolve()
  expect(getUserMedia).not.toHaveBeenCalled()
  release()
  expect(await switching).toBe('environment')
})

it('returns to the old camera when the other one does not open', async () => {
  const { capture } = await openFront()
  const again = camera()
  getUserMedia.mockRejectedValueOnce(missing()).mockResolvedValueOnce(again)
  expect(await switchCamera(capture, effects, 'user')).toBe('user')
  expect(setCamera).toHaveBeenLastCalledWith(again.getTracks()[0])
})
