import {
  act,
  cleanup,
  renderHook,
  screen,
  waitFor,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { Mock } from 'vitest'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { openBlackPicture, startPicture } from '@/features/effects/picture'
import type {
  PictureSettings,
  SoundSettings,
} from '@/features/effects/settings'
import { DEFAULTS } from '@/features/effects/settings'
import { useSettings } from '@/features/effects/storage'
import { open, ROOM, read, serve } from '@/test/app'
import {
  FakeAudioContext,
  FakeAudioNode,
  FakePicture,
  FakeStream,
  FakeTrack,
} from '@/test/media'

vi.mock('@/features/effects/picture')

interface Sent {
  kind: string
  isMuted: boolean
  mediaStreamTrack: MediaStreamTrack
  mute: () => Promise<unknown>
}
interface FakeRoom {
  state: string
  isClosed: boolean
  emit: (event: string) => void
  /** Loses the publications for a while, as LiveKit does. */
  republish: () => Promise<void>
  localParticipant: { sent: Sent[]; publishTrack: Mock }
}

const stage = vi.hoisted(() => ({ rooms: [] as unknown[] }))
const lastRoom = () => stage.rooms.at(-1) as FakeRoom

// The tracks are those of the library, so its rules about muting and replacing count
vi.mock('livekit-client', async (importOriginal) => {
  const actual = await importOriginal<typeof import('livekit-client')>()
  type Local = InstanceType<typeof actual.LocalVideoTrack>
  const person = (identity: string, name: string) => ({
    identity,
    name,
    isMicrophoneEnabled: true,
    isCameraEnabled: true,
    videoTrackPublications: new Map(),
    audioTrackPublications: new Map(),
  })
  const sender = () =>
    ({
      replaceTrack: async () => {},
      getParameters: () => ({ encodings: [] }),
      setParameters: async () => {},
    }) as unknown as RTCRtpSender
  class Room {
    state = 'connected'
    canPlaybackAudio = true
    isClosed = false
    handlers = new Map<string, () => void>()
    remoteParticipants = new Map([['host', person('host', '')]])
    republishing = Promise.resolve()
    sent: Local[] = []
    localParticipant = {
      ...person('g1', 'admin'),
      sent: this.sent,
      publishTrack: vi.fn(async (track: Local) => {
        await this.republishing
        if (this.sent.includes(track)) return
        track.sender = sender()
        this.sent.push(track)
      }),
    }
    constructor() {
      stage.rooms.push(this)
    }
    on(event: string, handler: () => void) {
      this.handlers.set(event, handler)
    }
    emit(event: string) {
      this.handlers.get(event)?.()
    }
    republish() {
      for (const track of this.sent) track.sender = undefined
      this.republishing = new Promise((resolve) => setTimeout(resolve, 20))
      return this.republishing.then(() => {
        for (const track of this.sent) track.sender = sender()
      })
    }
    async connect() {}
    async disconnect() {
      this.isClosed = true
      for (const track of this.sent) track.stop()
    }
  }
  // Listens with an own context of the library
  class LocalAudioTrack extends actual.LocalAudioTrack {
    override async checkForSilence() {
      return false
    }
  }
  return { ...actual, LocalAudioTrack, Room }
})

/** What the browser gave, in this order. */
let opened: FakeTrack[]
const getUserMedia =
  vi.fn<(constraints: MediaStreamConstraints) => Promise<FakeStream>>()
const openNow = async ({ video, audio }: MediaStreamConstraints) => {
  const tracks = [
    ...(video ? [new FakeTrack('video')] : []),
    ...(audio ? [new FakeTrack('audio')] : []),
  ]
  opened.push(...tracks)
  return new FakeStream(tracks)
}
const cameras = () => opened.filter((track) => track.kind === 'video')
const microphones = () => opened.filter((track) => track.kind === 'audio')
const sent = (kind: 'video' | 'audio') =>
  lastRoom().localParticipant.sent.find((track) => track.kind === kind)!
const asTrack = (track: FakeTrack) => track as unknown as MediaStreamTrack
const drawn = () => asTrack(new FakeTrack('video'))

function choose(
  picture: Partial<PictureSettings>,
  sound: Partial<SoundSettings> = {},
) {
  const { result } = renderHook(() => useSettings())
  act(() =>
    result.current[1]({
      picture: { ...DEFAULTS.picture, ...picture },
      sound: { ...DEFAULTS.sound, ...sound },
    }),
  )
}

const press = async (name: string) =>
  userEvent.click(await screen.findByRole('button', { name }))

const SHOW = { ...ROOM, mode: 'cohost', status: 'live' } as const
const TICKET = { url: 'ws://stage', token: 't' }

beforeEach(() => {
  stage.rooms = []
  opened = []
  getUserMedia.mockReset()
  getUserMedia.mockImplementation(openNow)
  FakePicture.last = undefined
  FakeAudioContext.last = undefined
  vi.mocked(startPicture).mockImplementation(FakePicture.start)
  vi.stubGlobal('MediaStream', FakeStream)
  vi.stubGlobal('AudioContext', FakeAudioContext)
  for (const name of [
    'BiquadFilterNode',
    'DynamicsCompressorNode',
    'GainNode',
    'MediaStreamAudioSourceNode',
  ])
    vi.stubGlobal(name, FakeAudioNode)
  vi.stubGlobal(
    'MediaStreamAudioDestinationNode',
    class extends FakeAudioNode {
      stream = new FakeStream([new FakeTrack('audio')])
    },
  )
  Object.defineProperty(HTMLMediaElement.prototype, 'srcObject', {
    value: null,
    writable: true,
    configurable: true,
  })
  Object.defineProperty(navigator, 'mediaDevices', {
    value: { getUserMedia },
    configurable: true,
  })
  choose({})
})
afterEach(cleanup)

/** A guest's page; `seat` is what the service knows. */
function visit(seat: { status: string | null }) {
  const requests = serve((request) => {
    if (request === 'POST /api/rooms/r1/stage/seat') {
      seat.status = 'requested'
      return [204]
    }
    if (request === 'DELETE /api/rooms/r1/stage/seat') {
      seat.status = 'left'
      return [204]
    }
    if (request === 'GET /api/rooms/r1/stage/seat')
      return [200, seat.status === 'accepted' ? { ...seat, ...TICKET } : seat]
    return read(request, SHOW)
  })
  open('/rooms/r1')
  return requests
}

const askButton = () => screen.findByRole('button', { name: '申请上台' })

test('an accepted guest joins, and stops the camera when leaving', async () => {
  const seat = { status: null as string | null }
  const requests = visit(seat)
  await userEvent.click(await askButton())
  await screen.findByText('已申请，等待主播同意')
  expect(stage.rooms).toHaveLength(0)
  seat.status = 'accepted'
  await screen.findByText('admin（我）', undefined, { timeout: 4000 })
  expect(screen.getByText('主播')).toBeTruthy()
  await userEvent.click(screen.getByRole('button', { name: '下台' }))
  await askButton()
  expect(requests).toContain('DELETE /api/rooms/r1/stage/seat')
  expect(opened.map((track) => track.isStopped)).toEqual([true, true])
  expect(lastRoom().isClosed).toBe(true)
})

test.each([
  ['rejected', '主播没有同意这次申请'],
  ['removed', '主播已请你下台'],
])('a guest whose request is %s can ask again', async (status, message) => {
  visit({ status })
  await screen.findByText(message)
  await userEvent.click(await askButton())
  await screen.findByText('已申请，等待主播同意')
})

test('a removed guest leaves the stage', async () => {
  const seat = { status: 'accepted' }
  visit(seat)
  await userEvent.click(await screen.findByRole('button', { name: '上台' }))
  await screen.findByText('admin（我）')
  seat.status = 'removed'
  await screen.findByText('主播已请你下台', undefined, { timeout: 4000 })
  expect(lastRoom().isClosed).toBe(true)
})

test('after a reload the guest returns only on request', async () => {
  visit({ status: 'accepted' })
  const enter = await screen.findByRole('button', { name: '上台' })
  expect(stage.rooms).toHaveLength(0)
  await userEvent.click(enter)
  await screen.findByText('admin（我）')
})

test('the streamer goes on stage and decides about guests', async () => {
  const requests = serve((request) => {
    if (request === 'GET /api/rooms/r1/stage')
      return [
        200,
        [
          { id: 'a', name: '小红', status: 'requested' },
          { id: 'b', name: '小刚', status: 'accepted' },
        ],
      ]
    if (request === 'POST /api/rooms/r1/stage') return [200, TICKET]
    if (request.endsWith('/a/accept')) return [409, { error: 'stage_full' }]
    if (request.includes('/members/')) return [204]
    return read(request, SHOW)
  })
  open('/studio/r1')
  await userEvent.click(
    await screen.findByRole('button', { name: '打开摄像头上台' }),
  )
  await screen.findByRole('button', { name: '下台' })
  await userEvent.click(screen.getByRole('button', { name: '同意 小红' }))
  await screen.findByText(/台上最多 4 人/)
  for (const name of ['拒绝 小红', '静音 小刚', '请下台 小刚']) {
    await waitFor(() =>
      expect(screen.getByRole('button', { name })).toHaveProperty(
        'disabled',
        false,
      ),
    )
    await userEvent.click(screen.getByRole('button', { name }))
  }
  await waitFor(() =>
    expect(requests).toEqual(
      expect.arrayContaining([
        'DELETE /api/rooms/r1/stage/members/a',
        'POST /api/rooms/r1/stage/members/b/mute',
        'DELETE /api/rooms/r1/stage/members/b',
      ]),
    ),
  )
})

test('a refused camera takes no place on stage', async () => {
  getUserMedia.mockRejectedValue(new DOMException('denied', 'NotAllowedError'))
  const requests = serve((request) =>
    request === 'GET /api/rooms/r1/stage' ? [200, []] : read(request, SHOW),
  )
  open('/studio/r1')
  const enter = await screen.findByRole('button', { name: '打开摄像头上台' })
  await userEvent.click(enter)
  await screen.findByText(/摄像头/, { selector: '[data-title]' })
  expect(requests).not.toContain('POST /api/rooms/r1/stage')
})

/** The streamer's page. */
function host() {
  const requests = serve((request) => {
    if (request === 'GET /api/rooms/r1/stage') return [200, []]
    if (request === 'POST /api/rooms/r1/stage') return [200, TICKET]
    return read(request, SHOW)
  })
  open('/studio/r1')
  return requests
}
const TICKET_REQUEST = 'POST /api/rooms/r1/stage'

/** Up to the first picture of the effects. */
async function prepare(picture: Partial<PictureSettings>) {
  choose(picture)
  const requests = host()
  await press('打开摄像头上台')
  await waitFor(() => expect(FakePicture.last).toBeDefined())
  return { requests, picture: FakePicture.last! }
}

/** On stage, everything sent. */
async function enter(
  picture: Partial<PictureSettings> = {},
  sound: Partial<SoundSettings> = {},
) {
  choose(picture, sound)
  host()
  await press('打开摄像头上台')
  await waitFor(() => expect(FakePicture.last).toBeDefined())
  const output = drawn()
  if (!FakePicture.last!.output)
    act(() => FakePicture.last!.show(output, 'full'))
  await screen.findByRole('button', { name: '下台' })
  await waitFor(() => expect(sent('audio')).toBeDefined())
  return { picture: FakePicture.last!, output }
}

const HIDDEN = { background: 'blur' } as const
const ROOM_HIDDEN =
  '背景特效已停止，画面已隐藏，声音仍在继续。请换一个背景，或选“不处理”显示房间'
const ROOM_SHOWN = '背景特效已停止，现在画面里能看到你的房间'
const PLAIN_SHOWN = '特效已停止，现在是摄像头的原始画面'

test('without effects the devices themselves are sent', async () => {
  await enter()
  expect(sent('video').mediaStreamTrack).toBe(cameras()[0])
  expect(sent('audio').mediaStreamTrack).toBe(microphones()[0])
  expect(FakeAudioContext.last).toBeUndefined()
  expect(getUserMedia).toHaveBeenCalledTimes(1)
  expect(getUserMedia.mock.lastCall![0].audio).toEqual({
    echoCancellation: true,
    noiseSuppression: true,
  })
})

test('only the picture with effects is sent, and changes apply at once', async () => {
  const { requests, picture } = await prepare({ filter: 'warm' })
  expect(requests).not.toContain(TICKET_REQUEST)
  const output = drawn()
  act(() => picture.show(output, 'full'))
  await screen.findByRole('button', { name: '下台' })
  await waitFor(() => expect(sent('video').mediaStreamTrack).toBe(output))
  await press('美颜与声音')
  await screen.findByLabelText('特效预览')
  expect(cameras()).toHaveLength(1)
  choose({ filter: 'mono' }, { volume: 2 })
  expect(picture.settings.at(-1)!.filter).toBe('mono')
  await waitFor(() =>
    expect(sent('audio').mediaStreamTrack).not.toBe(microphones()[0]),
  )
  const next = drawn()
  act(() => picture.show(next, 'reduced'))
  await waitFor(() => expect(sent('video').mediaStreamTrack).toBe(next))
  expect(
    (await screen.findAllByText('设备速度不够，特效已简化')).length,
  ).toBeGreaterThan(0)
})

test('a hidden room is shown only with consent, and takes no place before', async () => {
  const { requests, picture } = await prepare(HIDDEN)
  act(() => picture.show(picture.camera, 'failed'))
  await screen.findByRole('button', { name: '不用特效继续' })
  expect(requests).not.toContain(TICKET_REQUEST)
  await press('取消')
  expect(opened.map((track) => track.isStopped)).toEqual([true, true])
  expect(picture.isStopped).toBe(true)
  expect(screen.queryByRole('button', { name: '不用特效继续' })).toBeNull()
  expect(stage.rooms).toHaveLength(0)
  FakePicture.last = undefined
  await press('打开摄像头上台')
  await waitFor(() => expect(FakePicture.last).toBeDefined())
  act(() => FakePicture.last!.show(FakePicture.last!.camera, 'failed'))
  await press('不用特效继续')
  await screen.findByRole('button', { name: '下台' })
  await waitFor(() => expect(sent('video').mediaStreamTrack).toBe(cameras()[1]))
  expect(screen.getByText(ROOM_SHOWN)).toBeDefined()
})

test('an accepted guest is asked, too, and can give up', async () => {
  choose(HIDDEN)
  const seat = { status: null as string | null }
  const requests = visit(seat)
  await userEvent.click(await askButton())
  seat.status = 'accepted'
  await waitFor(() => expect(FakePicture.last).toBeDefined(), { timeout: 4000 })
  const picture = FakePicture.last!
  act(() => picture.show(picture.camera, 'failed'))
  await screen.findByRole('button', { name: '不用特效继续' })
  expect(stage.rooms).toHaveLength(0)
  await press('放弃')
  await askButton()
  expect(requests).toContain('DELETE /api/rooms/r1/stage/seat')
  expect(opened.map((track) => track.isStopped)).toEqual([true, true])
  expect(screen.queryByRole('button', { name: '不用特效继续' })).toBeNull()
})

test('a guest who tries effects still joins, without a second camera', async () => {
  const seat = { status: 'requested' }
  visit(seat)
  await screen.findByText('已申请，等待主播同意')
  await press('美颜与声音')
  await screen.findByLabelText('特效预览')
  await userEvent.click(screen.getByRole('button', { name: '关闭' }))
  await press('取消申请')
  await userEvent.click(await askButton())
  await press('美颜与声音')
  await screen.findByLabelText('特效预览')
  seat.status = 'accepted'
  await screen.findByText('admin（我）', undefined, { timeout: 4000 })
  expect(screen.queryByLabelText('特效预览')).toBeNull()
  expect(cameras().map((camera) => camera.isStopped)).toEqual([
    true,
    true,
    false,
  ])
}, 10_000)

test('another effect that fails does not stop the start', async () => {
  const { picture } = await prepare({ filter: 'warm' })
  act(() => picture.show(picture.camera, 'failed'))
  await screen.findByRole('button', { name: '下台' })
  await waitFor(() => expect(sent('video').mediaStreamTrack).toBe(cameras()[0]))
  expect(screen.getAllByText(PLAIN_SHOWN).length).toBeGreaterThan(0)
})

test('a background that fails on stage hides the room', async () => {
  const { picture } = await enter(HIDDEN)
  const black = drawn()
  vi.mocked(openBlackPicture).mockReturnValue({ track: black, stop: vi.fn() })
  act(() => picture.show(picture.camera, 'failed'))
  await waitFor(() => expect(sent('video').mediaStreamTrack).toBe(black))
  expect(sent('video').isMuted).toBe(false)
  expect((await screen.findAllByText(ROOM_HIDDEN)).length).toBeGreaterThan(0)
  expect(screen.queryByRole('button', { name: '不用特效继续' })).toBeNull()
})

test('the camera closes when it is turned off, and returns with effects', async () => {
  const { picture, output } = await enter(HIDDEN)
  await press('关闭摄像头')
  expect(sent('video').isMuted).toBe(true)
  // Its own copy of the camera, too
  expect(picture.isStopped).toBe(true)
  expect(cameras()[0]!.isStopped).toBe(true)
  expect(microphones()[0]!.isStopped).toBe(false)
  FakePicture.last = undefined
  await press('打开摄像头')
  await waitFor(() => expect(FakePicture.last).toBeDefined())
  expect(screen.getByText('正在打开摄像头…')).toBeDefined()
  expect(sent('video').isMuted).toBe(true)
  expect(sent('video').mediaStreamTrack).toBe(output)
  const next = drawn()
  act(() => FakePicture.last!.show(next, 'full'))
  await waitFor(() => expect(sent('video').isMuted).toBe(false))
  expect(sent('video').mediaStreamTrack).toBe(next)
  expect(next.enabled).toBe(true)
  expect(lastRoom().localParticipant.sent).toHaveLength(2)
})

test('the camera stays off until the person agrees to show the room', async () => {
  await enter(HIDDEN)
  await press('关闭摄像头')
  const again = async () => {
    FakePicture.last = undefined
    await press('打开摄像头')
    await waitFor(() => expect(FakePicture.last).toBeDefined())
    act(() => FakePicture.last!.show(FakePicture.last!.camera, 'failed'))
    await screen.findByRole('button', { name: '不用特效继续' })
    expect(sent('video').isMuted).toBe(true)
  }
  await again()
  await press('关闭摄像头')
  expect(cameras()[1]!.isStopped).toBe(true)
  expect(screen.queryByRole('button', { name: '不用特效继续' })).toBeNull()
  await again()
  await press('不用特效继续')
  await waitFor(() => expect(sent('video').isMuted).toBe(false))
  expect(sent('video').mediaStreamTrack).toBe(cameras()[2])
})

test('a mute by the streamer silences the processed sound', async () => {
  await enter({}, { volume: 2 })
  const processed = sent('audio').mediaStreamTrack
  expect(processed).not.toBe(microphones()[0])
  // LiveKit does this when the service asks for it
  await act(async () => void (await sent('audio').mute()))
  expect((processed as unknown as FakeTrack).isSilent()).toBe(true)
  expect(microphones()[0]!.isStopped).toBe(true)
  expect(FakeAudioContext.last!.state).toBe('closed')
  await press('打开麦克风')
  await waitFor(() => expect(sent('audio').isMuted).toBe(false))
  const again = sent('audio').mediaStreamTrack
  expect(again).not.toBe(processed)
  expect(again).not.toBe(microphones()[1])
  expect(again.enabled).toBe(true)
})

test('a new connection keeps the effects, also when they change meanwhile', async () => {
  const { picture } = await enter({ filter: 'warm' })
  const next = drawn()
  await act(async () => {
    const done = lastRoom().republish()
    picture.show(next, 'full')
    await done
  })
  await waitFor(() => expect(sent('video').mediaStreamTrack).toBe(next))
  expect(sent('video').isMuted).toBe(false)
  expect(cameras()).toHaveLength(1)
})

test('leaving the page closes what still opens', async () => {
  let answer = () => {}
  await enter()
  await press('关闭摄像头')
  getUserMedia.mockImplementation(
    (constraints) =>
      new Promise((resolve) => {
        answer = () => void openNow(constraints).then(resolve)
      }),
  )
  await press('打开摄像头')
  cleanup()
  await act(async () => answer())
  expect(opened.map((track) => track.isStopped)).toEqual([true, true, true])
  expect(lastRoom().isClosed).toBe(true)
})

test('leaving while the browser asks for permission closes the devices', async () => {
  let answer = () => {}
  getUserMedia.mockImplementation(
    (constraints) =>
      new Promise((resolve) => {
        answer = () => void openNow(constraints).then(resolve)
      }),
  )
  host()
  await press('打开摄像头上台')
  await waitFor(() => expect(getUserMedia).toHaveBeenCalled())
  await press('取消')
  await act(async () => answer())
  expect(opened.map((track) => track.isStopped)).toEqual([true, true])
  expect(startPicture).not.toHaveBeenCalled()
  expect(stage.rooms).toHaveLength(0)
})

test('a camera that is taken away is turned off, and another microphone replaces a lost one', async () => {
  await enter(HIDDEN)
  act(() => void cameras()[0]!.dispatchEvent(new Event('ended')))
  await screen.findByText('摄像头断开了，或者被其他程序占用')
  expect(sent('video').isMuted).toBe(true)
  act(() => void microphones()[0]!.dispatchEvent(new Event('ended')))
  await waitFor(() =>
    expect(sent('audio').mediaStreamTrack).toBe(microphones()[1]),
  )
  await waitFor(() => expect(sent('audio').isMuted).toBe(false))
  expect(cameras()).toHaveLength(1)
})

test('a camera that does not open again is told and stays off', async () => {
  await enter()
  await press('关闭摄像头')
  getUserMedia.mockRejectedValue(new DOMException('', 'NotReadableError'))
  await press('打开摄像头')
  await screen.findByText('摄像头或麦克风正被其他程序占用')
  await screen.findByRole('button', { name: '打开摄像头' })
  expect(sent('video').isMuted).toBe(true)
})

test('without a microphone the person is told, and can turn one on later', async () => {
  getUserMedia.mockRejectedValueOnce(new DOMException('', 'NotFoundError'))
  getUserMedia.mockImplementationOnce(openNow)
  host()
  await press('打开摄像头上台')
  await screen.findByText('没有找到麦克风，别人听不到你的声音')
  await screen.findByRole('button', { name: '下台' })
  expect(lastRoom().localParticipant.sent).toHaveLength(1)
  await press('打开麦克风')
  await waitFor(() =>
    expect(sent('audio')?.mediaStreamTrack).toBe(microphones()[0]),
  )
})
