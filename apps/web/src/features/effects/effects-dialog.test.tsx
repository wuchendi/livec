import { act, fireEvent, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { FakePicture, FakeStream, FakeTrack } from '@/test/media'
import { EffectsDialog } from './effects-dialog'
import { startPicture } from './picture'
import type { Outputs } from './start-effects'

vi.mock('./picture')

const user = userEvent.setup()
const getUserMedia =
  vi.fn<(constraints: MediaStreamConstraints) => Promise<FakeStream>>()
const asTrack = (track: FakeTrack) => track as unknown as MediaStreamTrack
let tracks: FakeTrack[]
let recorders: FakeRecorder[]

class FakeRecorder {
  state = 'inactive'
  ondataavailable: ((event: { data: Blob }) => void) | null = null
  constructor(readonly stream: FakeStream) {
    recorders.push(this)
  }
  start() {
    this.state = 'recording'
  }
  stop() {
    this.state = 'inactive'
    this.ondataavailable?.({ data: new Blob(['voice']) })
  }
}

beforeEach(() => {
  tracks = []
  recorders = []
  getUserMedia.mockReset()
  getUserMedia.mockImplementation(async () => {
    const opened = [new FakeTrack('video'), new FakeTrack('audio')]
    tracks.push(...opened)
    return new FakeStream(opened)
  })
  vi.mocked(startPicture).mockImplementation(FakePicture.start)
  vi.stubGlobal('MediaStream', FakeStream)
  vi.stubGlobal('MediaRecorder', FakeRecorder)
  Object.defineProperty(HTMLMediaElement.prototype, 'srcObject', {
    value: null,
    writable: true,
    configurable: true,
  })
  Object.defineProperty(navigator, 'mediaDevices', {
    value: { getUserMedia },
    configurable: true,
  })
})
afterEach(() => {
  hide(false)
  vi.restoreAllMocks()
})

function hide(isHidden: boolean) {
  Object.defineProperty(document, 'hidden', {
    value: isHidden,
    configurable: true,
  })
  act(() => void document.dispatchEvent(new Event('visibilitychange')))
}
const openDialog = () =>
  user.click(screen.getByRole('button', { name: '美颜与声音' }))
const shown = () =>
  (
    screen.getByLabelText<HTMLVideoElement>('特效预览')
      .srcObject as unknown as FakeStream
  ).getTracks()[0]
const running = (): Outputs => ({
  picture: { track: asTrack(new FakeTrack('video')), state: 'full' },
  sound: asTrack(new FakeTrack('audio')),
})

it('opens camera and microphone only while it is open', async () => {
  render(<EffectsDialog />)
  expect(getUserMedia).not.toHaveBeenCalled()
  await openDialog()
  await screen.findByLabelText('特效预览')
  expect(shown()).toBe(tracks[0])
  await user.click(screen.getByRole('button', { name: '关闭' }))
  expect(tracks.map((track) => track.isStopped)).toEqual([true, true])
  expect(FakePicture.last!.isStopped).toBe(true)
})

it('closes devices that open after it was closed', async () => {
  let answer!: (stream: FakeStream) => void
  getUserMedia.mockReturnValue(new Promise((resolve) => (answer = resolve)))
  render(<EffectsDialog />)
  await openDialog()
  await user.click(screen.getByRole('button', { name: '关闭' }))
  const late = new FakeTrack('video')
  await act(async () => answer(new FakeStream([late])))
  expect(late.isStopped).toBe(true)
})

it('shows the running outputs without opening anything', async () => {
  const outputs = running()
  const { rerender } = render(<EffectsDialog outputs={outputs} />)
  await openDialog()
  expect(shown()).toBe(outputs.picture!.track)
  rerender(
    <EffectsDialog
      outputs={{
        ...outputs,
        notice: '设备速度不够，特效已简化',
      }}
    />,
  )
  expect(screen.getByText('设备速度不够，特效已简化')).toBeDefined()
  rerender(<EffectsDialog />)
  expect(screen.getByText('摄像头和麦克风现在没有打开。')).toBeDefined()
  expect(getUserMedia).not.toHaveBeenCalled()
})

it('shows only the sound of a shared screen', async () => {
  render(<EffectsDialog outputs={{ sound: running().sound }} />)
  await openDialog()
  expect(screen.getByRole('group', { name: '声音' })).toBeDefined()
  expect(screen.queryByRole('group', { name: '美颜' })).toBeNull()
  expect(screen.queryByLabelText('特效预览')).toBeNull()
})

it('tells that the microphone of the broadcast is off', async () => {
  render(<EffectsDialog outputs={{ picture: running().picture }} />)
  await openDialog()
  expect(screen.getByText('麦克风现在没有打开。')).toBeDefined()
  expect(screen.queryByText('没有找到麦克风。')).toBeNull()
})

it('says why there is no picture', async () => {
  getUserMedia.mockRejectedValue(new DOMException('', 'NotAllowedError'))
  render(<EffectsDialog />)
  await openDialog()
  expect(
    await screen.findByText('没有获得摄像头、麦克风或屏幕的使用权限'),
  ).toBeDefined()
})

it('shows the picture without a microphone', async () => {
  getUserMedia
    .mockRejectedValueOnce(new DOMException('', 'NotFoundError'))
    .mockResolvedValueOnce(new FakeStream([new FakeTrack('video')]))
  render(<EffectsDialog />)
  await openDialog()
  expect(await screen.findByText('没有找到麦克风。')).toBeDefined()
  expect(screen.getByLabelText('特效预览')).toBeDefined()
  expect(screen.queryByRole('group', { name: '声音' })).toBeNull()
})

it('notices when its camera is taken away', async () => {
  render(<EffectsDialog />)
  await openDialog()
  await screen.findByLabelText('特效预览')
  act(() => void tracks[0]!.dispatchEvent(new Event('ended')))
  expect(screen.getByText('摄像头断开了，或者被其他程序占用')).toBeDefined()
  expect(tracks[1]!.isStopped).toBe(true)
})

it('closes the camera of a hidden phone and opens it on return', async () => {
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android')
  render(<EffectsDialog />)
  await openDialog()
  await screen.findByLabelText('特效预览')
  hide(true)
  expect(tracks.map((track) => track.isStopped)).toEqual([true, true])
  hide(false)
  await screen.findByLabelText('特效预览')
  expect(shown()).toBe(tracks[2])
})

it('records 5 s of the sound and plays them', async () => {
  const outputs = running()
  const { unmount } = render(<EffectsDialog outputs={outputs} />)
  await openDialog()
  vi.useFakeTimers()
  const test = () =>
    fireEvent.click(screen.getByRole('button', { name: /试音/ }))
  test()
  expect(recorders[0]!.stream.getTracks()).toEqual([outputs.sound])
  act(() => void vi.advanceTimersByTime(4900))
  expect(screen.queryByLabelText('试音录音')).toBeNull()
  act(() => void vi.advanceTimersByTime(100))
  expect(screen.getByLabelText('试音录音')).toBeDefined()
  test()
  expect(screen.queryByLabelText('试音录音')).toBeNull()
  unmount()
  expect(recorders[1]!.state).toBe('inactive')
})
