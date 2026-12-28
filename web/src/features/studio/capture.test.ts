import { beforeEach, expect, it, vi } from 'vitest'
import { FakeStream, FakeTrack } from '@/test/media'
import { captureCamera, captureScreen, isPhone, switchCamera } from './capture'

const getUserMedia =
  vi.fn<(constraints: MediaStreamConstraints) => Promise<FakeStream>>()
const getDisplayMedia =
  vi.fn<(options: DisplayMediaStreamOptions) => Promise<FakeStream>>()
const missing = () => new DOMException('', 'NotFoundError')
const mixed = new FakeTrack('audio')
let sources: FakeStream[]

beforeEach(() => {
  getUserMedia.mockReset()
  getDisplayMedia.mockReset()
  sources = []
  vi.stubGlobal('MediaStream', FakeStream)
  vi.stubGlobal(
    'AudioContext',
    class {
      createMediaStreamDestination = () => ({ stream: new FakeStream([mixed]) })
      createMediaStreamSource = (stream: FakeStream) => {
        sources.push(stream)
        return { connect: () => {} }
      }
      close = async () => {}
    },
  )
  vi.stubGlobal('navigator', {
    userAgent: '',
    mediaDevices: { getUserMedia, getDisplayMedia },
  })
})

const camera = () => new FakeStream([new FakeTrack('video')])
const microphone = () => new FakeStream([new FakeTrack('audio')])

it('opens the camera alone when there is no microphone', async () => {
  getUserMedia.mockRejectedValueOnce(missing()).mockResolvedValueOnce(camera())
  const capture = await captureCamera('user')
  expect(getUserMedia.mock.lastCall![0].audio).toBeUndefined()
  expect(capture.notice).toBe('没有找到麦克风，观众听不到声音。')
})

it('does not ask again after a refusal', async () => {
  getUserMedia.mockRejectedValue(new DOMException('', 'NotAllowedError'))
  await expect(captureCamera('user')).rejects.toThrow()
  expect(getUserMedia).toHaveBeenCalledTimes(1)
})

it('mixes the microphone into the sound of the screen', async () => {
  const shared = new FakeStream([
    new FakeTrack('video'),
    new FakeTrack('audio'),
  ])
  const voice = microphone()
  getDisplayMedia.mockResolvedValue(shared)
  getUserMedia.mockResolvedValue(voice)
  const capture = await captureScreen()
  expect(sources.map((s) => s.getTracks()[0])).toEqual([
    shared.getAudioTracks()[0],
    voice.getTracks()[0],
  ])
  expect(capture.stream.getAudioTracks()).toEqual([mixed])
  expect(capture.notice).toBeUndefined()
  capture.release()
  expect(
    [...shared.getTracks(), ...voice.getTracks()].every((t) => t.isStopped),
  ).toBe(true)
})

it('shares the screen without a microphone and says so', async () => {
  const shared = camera()
  getDisplayMedia.mockResolvedValue(shared)
  getUserMedia.mockRejectedValue(missing())
  const capture = await captureScreen()
  expect(capture.stream.getTracks()).toEqual(shared.getTracks())
  expect(capture.notice).toBe('没有麦克风和屏幕的声音，观众听不到声音。')
  expect(getDisplayMedia.mock.lastCall![0].video).toEqual({
    width: { max: 1920 },
    height: { max: 1080 },
    frameRate: { max: 30 },
  })
})

it('switches the camera after closing the old one', async () => {
  const stream = camera()
  const old = stream.getTracks()[0]!
  const next = camera()
  getUserMedia.mockImplementation(async () => {
    expect(old.isStopped).toBe(true)
    return next
  })
  const facing = await switchCamera(stream as unknown as MediaStream, 'user')
  expect(facing).toBe('environment')
  expect(stream.getTracks()).toEqual(next.getTracks())
})

it('returns to the old camera when the other one does not open', async () => {
  const stream = camera()
  const again = camera()
  getUserMedia.mockRejectedValueOnce(missing()).mockResolvedValueOnce(again)
  const facing = await switchCamera(stream as unknown as MediaStream, 'user')
  expect(facing).toBe('user')
  expect(stream.getTracks()).toEqual(again.getTracks())
})

it.each([
  ['Mozilla/5.0 (Linux; Android 15; Pixel 9)', '', 5, true],
  ['Mozilla/5.0 (iPhone; CPU iPhone OS 19_0)', 'iPhone', 5, true],
  ['Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)', 'MacIntel', 5, true],
  ['Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)', 'MacIntel', 0, false],
])('knows phones and tablets: %s, %s, %i', (...args) => {
  const [userAgent, platform, maxTouchPoints, expected] = args
  vi.stubGlobal('navigator', { userAgent, platform, maxTouchPoints })
  expect(isPhone()).toBe(expected)
})
