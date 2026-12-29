import { act, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { open, ROOM, read, serve } from '@/test/app'
import { FakeStream, FakeTrack } from '@/test/media'
import { publish } from './publish'

vi.mock('./publish')

const user = userEvent.setup()
const replaceVideo = vi.fn(async () => {})
const devices = vi.fn(async () => new FakeStream([new FakeTrack('video')]))
let sessions: AbortSignal[]

function show(isHidden: boolean) {
  Object.defineProperty(document, 'hidden', {
    value: isHidden,
    configurable: true,
  })
  act(() => void document.dispatchEvent(new Event('visibilitychange')))
}

beforeEach(() => {
  sessions = []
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
  vi.mocked(publish).mockImplementation(async (_, __, signal, onConnected) => {
    sessions.push(signal)
    onConnected(true)
    return {
      replaceVideo,
      stats: async () => ({ width: 1280, height: 720, fps: 30, bytes: 0 }),
    }
  })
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
  await waitFor(() => expect(replaceVideo).toHaveBeenCalledTimes(1))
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
      replaceVideo,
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
