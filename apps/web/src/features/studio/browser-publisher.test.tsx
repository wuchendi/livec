import {
  act,
  cleanup,
  renderHook,
  screen,
  waitFor,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { openBlackPicture, startPicture } from '@/features/effects/picture'
import type { PictureSettings } from '@/features/effects/settings'
import { DEFAULTS } from '@/features/effects/settings'
import { useSettings } from '@/features/effects/storage'
import { open, ROOM, read, serve } from '@/test/app'
import { FakePicture, FakeStream, FakeTrack } from '@/test/media'
import { publish } from './publish'

vi.mock('./publish')
vi.mock('@/features/effects/picture')

const user = userEvent.setup()
const update = vi.fn(async () => {})
let cameras: FakeTrack[]
const devices = vi.fn(async () => {
  const camera = new FakeTrack('video')
  cameras.push(camera)
  return new FakeStream([camera])
})
let sessions: AbortSignal[]
let streams: MediaStream[]
const sent = () => streams.at(-1)!.getVideoTracks()[0]

function choosePicture(some: Partial<PictureSettings>) {
  const { result } = renderHook(() => useSettings())
  const picture = { ...DEFAULTS.picture, ...some }
  act(() => result.current[1]({ ...DEFAULTS, picture }))
}

function show(isHidden: boolean) {
  Object.defineProperty(document, 'hidden', {
    value: isHidden,
    configurable: true,
  })
  act(() => void document.dispatchEvent(new Event('visibilitychange')))
}

beforeEach(() => {
  sessions = []
  streams = []
  cameras = []
  update.mockClear()
  vi.mocked(startPicture).mockImplementation(FakePicture.start)
  choosePicture({})
  vi.stubGlobal('MediaStream', FakeStream)
  Object.defineProperty(HTMLMediaElement.prototype, 'srcObject', {
    value: null,
    writable: true,
    configurable: true,
  })
  Object.defineProperty(navigator, 'mediaDevices', {
    value: { getUserMedia: devices },
    configurable: true,
  })
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android')
  vi.mocked(publish).mockImplementation(
    async (_, stream, signal, onConnected) => {
      sessions.push(signal)
      streams.push(stream)
      onConnected(true)
      return {
        update,
        stats: async () => ({ width: 1280, height: 720, fps: 30, bytes: 0 }),
      }
    },
  )
  serve((request) => read(request, { ...ROOM, status: 'live' }))
})
afterEach(() => show(false))

async function start() {
  open('/studio/r1')
  await user.click(await screen.findByRole('button', { name: '摄像头' }))
  await screen.findByText(/正在推流/)
}

it('offers only the camera on a phone, and says what is missing', async () => {
  open('/studio/r1')
  await screen.findByRole('button', { name: '摄像头' })
  expect(screen.queryByRole('button', { name: '屏幕' })).toBeNull()
  await user.click(screen.getByRole('button', { name: '摄像头' }))
  expect(
    await screen.findByText('没有找到麦克风，观众听不到声音。'),
  ).toBeDefined()
})

it('switches the camera of the open connection', async () => {
  await start()
  await user.click(screen.getByRole('button', { name: '切换摄像头' }))
  await waitFor(() => expect(sent()).toBe(cameras[1]))
  // Once after connecting
  expect(update).toHaveBeenCalledTimes(2)
  expect(cameras[0]!.isStopped).toBe(true)
  expect(sessions).toHaveLength(1)
})

it('stops on a hidden phone and continues on return', async () => {
  await start()
  show(true)
  expect(sessions[0]!.aborted).toBe(true)
  show(false)
  await waitFor(() => expect(sessions).toHaveLength(2))
  expect(sessions[1]!.aborted).toBe(false)
})

it('does not open the camera after the grace period', async () => {
  await start()
  const now = Date.now()
  const clock = vi.spyOn(Date, 'now').mockReturnValue(now)
  show(true)
  clock.mockReturnValue(now + 30_000)
  show(false)
  clock.mockRestore()
  expect(await screen.findByRole('button', { name: '摄像头' })).toBeDefined()
  expect(sessions).toHaveLength(1)
})

it('shows what is sent', async () => {
  let bytes = 0
  vi.mocked(publish).mockImplementation(async (_, __, ___, onConnected) => {
    onConnected(true)
    return {
      update,
      stats: async () => ({
        width: 1280,
        height: 720,
        fps: 29.7,
        bytes: (bytes += 1_000_000),
      }),
    }
  })
  await start()
  expect(
    await screen.findByText(
      /1280×720 · 30 帧\/秒 · 4\.0 Mbps/,
      {},
      { timeout: 5000 },
    ),
  ).toBeDefined()
}, 10_000)

const drawn = () => new FakeTrack('video') as unknown as MediaStreamTrack

/** Clicks the camera with an effect chosen, whose first picture is not there yet. */
async function prepare(some: Partial<PictureSettings> = { filter: 'warm' }) {
  choosePicture(some)
  FakePicture.last = undefined
  open('/studio/r1')
  await user.click(await screen.findByRole('button', { name: '摄像头' }))
  expect(await screen.findByText('正在准备特效…')).toBeDefined()
  await waitFor(() => expect(FakePicture.last).toBeDefined())
  return FakePicture.last!
}

it('publishes only the picture with effects, and follows its changes', async () => {
  const picture = await prepare()
  expect(publish).not.toHaveBeenCalled()
  expect(screen.queryByLabelText('推流预览')).toBeNull()
  const first = drawn()
  act(() => picture.show(first, 'full'))
  await screen.findByText(/正在推流/)
  expect(sent()).toBe(first)
  update.mockClear()
  act(() => picture.show(cameras[0] as unknown as MediaStreamTrack, 'failed'))
  expect(sent()).toBe(cameras[0])
  expect(update).toHaveBeenCalledTimes(1)
  // Once at the preview and once as a toast
  await waitFor(() =>
    expect(
      screen.getAllByText('特效已停止，现在是摄像头的原始画面'),
    ).toHaveLength(2),
  )
  expect(sessions).toHaveLength(1)
})

it('stops while effects are prepared', async () => {
  const picture = await prepare()
  await user.click(screen.getByRole('button', { name: '停止推流' }))
  expect(picture.isStopped).toBe(true)
  expect(cameras[0]!.isStopped).toBe(true)
  const camera = await screen.findByRole<HTMLButtonElement>('button', {
    name: '摄像头',
  })
  await waitFor(() => expect(camera.disabled).toBe(false))
  expect(publish).not.toHaveBeenCalled()
})

it('stops when the camera itself ends, not its output', async () => {
  const picture = await prepare()
  act(() => picture.show(drawn(), 'full'))
  await screen.findByText(/正在推流/)
  act(() => void cameras[0]!.dispatchEvent(new Event('ended')))
  expect(sessions[0]!.aborted).toBe(true)
  expect(
    await screen.findByText('摄像头断开了，或者被其他程序占用，推流已停止'),
  ).toBeDefined()
})

it('switches the camera behind the effects', async () => {
  const picture = await prepare()
  const output = drawn()
  act(() => picture.show(output, 'full'))
  await screen.findByText(/正在推流/)
  await user.click(screen.getByRole('button', { name: '切换摄像头' }))
  await waitFor(() => expect(picture.camera).toBe(cameras[1]))
  expect(picture.isReleased).toBe(true)
  expect(sent()).toBe(output)
})

it('stops loudly when an output cannot be sent', async () => {
  await start()
  update.mockRejectedValueOnce(new Error())
  act(() => FakePicture.last!.show(drawn(), 'full'))
  await waitFor(() => expect(sessions[0]!.aborted).toBe(true))
  expect(await screen.findByText('连接失败，请检查网络后再试')).toBeDefined()
})

it('changes effects during the broadcast with the same camera', async () => {
  await start()
  await user.click(screen.getByRole('button', { name: '美颜与声音' }))
  expect(await screen.findByLabelText('特效预览')).toBeDefined()
  expect(cameras).toHaveLength(1)
  // The dialog stays while a phone leaves and returns, for example to choose a picture
  show(true)
  expect(screen.getByText('摄像头和麦克风现在没有打开。')).toBeDefined()
  show(false)
  expect(await screen.findByLabelText('特效预览')).toBeDefined()
  expect(cameras).toHaveLength(2)
})

it('closes the camera when the page is left while effects are prepared', async () => {
  const picture = await prepare()
  cleanup()
  expect(picture.isStopped).toBe(true)
  expect(cameras[0]!.isStopped).toBe(true)
})

const HIDDEN = { filter: 'warm', background: 'blur' } as const
const plain = () => cameras.at(-1) as unknown as MediaStreamTrack
const proceed = () => screen.findByRole('button', { name: '不用特效继续' })

it('publishes a room that should be hidden only with consent, without opening the devices again', async () => {
  const picture = await prepare(HIDDEN)
  act(() => picture.show(plain(), 'failed'))
  await user.click(await proceed())
  await screen.findByText(/正在推流/)
  expect(sent()).toBe(cameras[0])
  expect(cameras).toHaveLength(1)
  expect(screen.queryByRole('button', { name: '不用特效继续' })).toBeNull()
  expect(
    screen.getByText('背景特效已停止，现在画面里能看到你的房间'),
  ).toBeDefined()
})

it('releases the devices when the streamer does not agree', async () => {
  const picture = await prepare(HIDDEN)
  act(() => picture.show(plain(), 'failed'))
  await proceed()
  expect(screen.queryByText('正在准备特效…')).toBeNull()
  await user.click(screen.getByRole('button', { name: '停止推流' }))
  expect(cameras[0]!.isStopped).toBe(true)
  expect(screen.queryByRole('button', { name: '不用特效继续' })).toBeNull()
  expect(publish).not.toHaveBeenCalled()
})

it('publishes without a question when another effect fails', async () => {
  const picture = await prepare()
  act(() => picture.show(plain(), 'failed'))
  await screen.findByText(/正在推流/)
  expect(sent()).toBe(cameras[0])
})

it('goes on without the room when a background fails during the broadcast', async () => {
  const picture = await prepare(HIDDEN)
  const black = drawn()
  vi.mocked(openBlackPicture).mockReturnValue({ track: black, stop: vi.fn() })
  act(() => picture.show(drawn(), 'full'))
  await screen.findByText(/正在推流/)
  act(() => picture.show(plain(), 'failed'))
  expect(sent()).toBe(black)
  expect(sessions[0]!.aborted).toBe(false)
  expect(
    (await screen.findAllByText(/^背景特效已停止，画面已隐藏/)).length,
  ).toBeGreaterThan(0)
})

it('asks again when a phone returns and the background fails', async () => {
  const picture = await prepare(HIDDEN)
  act(() => picture.show(drawn(), 'full'))
  await screen.findByText(/正在推流/)
  show(true)
  show(false)
  await waitFor(() => expect(FakePicture.last).not.toBe(picture))
  act(() => FakePicture.last!.show(plain(), 'failed'))
  await user.click(await proceed())
  await waitFor(() => expect(sessions).toHaveLength(2))
})
