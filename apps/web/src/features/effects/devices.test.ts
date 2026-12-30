import { beforeEach, expect, it, vi } from 'vitest'
import { FakeStream, FakeTrack } from '@/test/media'
import { isPhone, openDevices } from './devices'

const getUserMedia =
  vi.fn<(constraints: MediaStreamConstraints) => Promise<FakeStream>>()

beforeEach(() => {
  getUserMedia.mockReset()
  vi.stubGlobal('navigator', { userAgent: '', mediaDevices: { getUserMedia } })
})

it('asks once for both devices, with the chosen noise suppression', async () => {
  const camera = new FakeTrack('video')
  const microphone = new FakeTrack('audio')
  getUserMedia.mockResolvedValue(new FakeStream([camera, microphone]))
  expect(await openDevices('user')).toMatchObject({ camera, microphone })
  expect(getUserMedia).toHaveBeenCalledTimes(1)
  expect(getUserMedia.mock.lastCall![0]).toMatchObject({
    video: { facingMode: 'user' },
    audio: { echoCancellation: true, noiseSuppression: true },
  })
})

it('opens the camera alone when there is no microphone', async () => {
  getUserMedia
    .mockRejectedValueOnce(new DOMException('', 'NotFoundError'))
    .mockResolvedValueOnce(new FakeStream([new FakeTrack('video')]))
  expect((await openDevices('user')).microphone).toBeUndefined()
  expect(getUserMedia.mock.lastCall![0].audio).toBeUndefined()
})

it('does not ask again after a refusal', async () => {
  getUserMedia.mockRejectedValue(new DOMException('', 'NotAllowedError'))
  await expect(openDevices('user')).rejects.toThrow()
  expect(getUserMedia).toHaveBeenCalledTimes(1)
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
