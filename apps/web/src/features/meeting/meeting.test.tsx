import { act, cleanup, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { DisconnectReason, RoomEvent } from 'livekit-client'
import { beforeEach, expect, test, vi } from 'vitest'
import type { ChatEvent } from '@/features/chat/event'
import { startPicture } from '@/features/effects/picture'
import { ME, open, SESSION, serve } from '@/test/app'
import { FakePicture, FakeStream, FakeTrack } from '@/test/media'

vi.mock('@/features/effects/picture')

interface Sent {
  kind: string
  source: string
  isMuted: boolean
  mediaStreamTrack: MediaStreamTrack
  mute: () => Promise<unknown>
}
interface FakeRoom {
  state: string
  isClosed: boolean
  canPlaybackAudio: boolean
  options: Record<string, unknown>
  emit: (event: string, ...args: unknown[]) => void
  /** Ends the connection from outside. */
  end: (reason: DisconnectReason) => void
  remoteParticipants: Map<string, unknown>
  sent: Sent[]
}

const livekit = vi.hoisted(() => ({ rooms: [] as unknown[] }))
const rooms = () => livekit.rooms as FakeRoom[]
const lastRoom = () => rooms().at(-1)!

// The tracks are those of the library, so its rules about muting and replacing count
vi.mock('livekit-client', async (importOriginal) => {
  const actual = await importOriginal<typeof import('livekit-client')>()
  type Local = InstanceType<typeof actual.LocalVideoTrack>
  class Room {
    state = 'connected'
    canPlaybackAudio = true
    isClosed = false
    handlers = new Map<string, ((...args: unknown[]) => void)[]>()
    remoteParticipants = new Map<string, unknown>()
    sent: Local[] = []
    localParticipant = {
      identity: 'u1',
      isSpeaking: false,
      trackPublications: new Map(),
      publishTrack: async (track: Local, { source }: { source: never }) => {
        track.source = source
        track.sender = {
          replaceTrack: async () => {},
          getParameters: () => ({ encodings: [] }),
          setParameters: async () => {},
        } as unknown as RTCRtpSender
        this.sent.push(track)
        this.localParticipant.trackPublications.set(source, {
          source,
          track,
          isMuted: false,
        })
      },
      unpublishTrack: async (track: MediaStreamTrack) => {
        this.sent = this.sent.filter((own) => own.mediaStreamTrack !== track)
        for (const [source, own] of this.localParticipant.trackPublications)
          if (own.track.mediaStreamTrack === track)
            this.localParticipant.trackPublications.delete(source)
      },
    }
    constructor(readonly options: unknown) {
      livekit.rooms.push(this)
    }
    on(event: string, handler: () => void) {
      this.handlers.set(event, [...(this.handlers.get(event) ?? []), handler])
    }
    emit(event: string, ...args: unknown[]) {
      for (const handler of this.handlers.get(event) ?? []) handler(...args)
    }
    end(reason: number) {
      this.state = 'disconnected'
      this.emit(actual.RoomEvent.Disconnected, reason)
    }
    async connect() {}
    async disconnect() {
      this.isClosed = true
    }
  }
  class LocalAudioTrack extends actual.LocalAudioTrack {
    override async checkForSilence() {
      return false
    }
  }
  return { ...actual, LocalAudioTrack, Room }
})

let opened: FakeTrack[]
const getUserMedia =
  vi.fn<(constraints: MediaStreamConstraints) => Promise<FakeStream>>()
const getDisplayMedia = vi.fn<() => Promise<FakeStream>>()
const isOpen = (kind: string) =>
  opened.some((track) => track.kind === kind && !track.isStopped)
const sent = (source: string) =>
  lastRoom().sent.find((track) => track.source === source)
const press = async (name: string | RegExp) =>
  userEvent.click(await screen.findByRole('button', { name }))
const count = (requests: string[], request: string) =>
  requests.filter((other) => other === request).length

const BASE = '/api/meetings/m1'
const STAY = `POST ${BASE}/stay`
const LEAVE = `DELETE ${BASE}/stay`
const PERSON = { joined_ms: 0, is_removable: true, is_guest: false }

/** What the service answers; tests change it. */
let meeting: Record<string, unknown>
let session: Record<string, unknown>
let answers: Record<string, [number, unknown?]>
let bodies: Record<string, unknown>

function visit() {
  const requests = serve((request, body) => {
    if (body) bodies[request] = body
    if (answers[request]) return answers[request]
    if (request === `GET ${BASE}`) return [200, meeting]
    if (request === STAY) return [200, { url: 'ws://meet', token: 't' }]
    if (request === `GET ${BASE}/session`) return [200, session]
    if (request.startsWith('GET')) return [200, []]
    return [204]
  })
  const router = open('/meetings/m1')
  return { requests, router }
}

const remote = (id: string, name: string, change = {}) => ({
  identity: id,
  name,
  isSpeaking: false,
  trackPublications: new Map(),
  audioTrackPublications: new Map(),
  ...change,
})

/** In the meeting, everything sent. */
async function enter() {
  const found = visit()
  await waitFor(() => expect(isOpen('audio')).toBe(true))
  await press('加入会议')
  await screen.findByRole('button', { name: '离开' })
  await waitFor(() => expect(sent('microphone')).toBeDefined())
  await screen.findByRole('button', { name: /参会者 2/ })
  return found
}

const CHAT = `${BASE}/messages`
const HI = {
  id: 1,
  kind: 'message' as const,
  user_id: 'u2',
  username: '小红',
  text: 'hi',
  at_ms: 0,
}

/** In the meeting, with chat connections that the test controls. */
async function enterChat() {
  const chats: {
    send: (event: ChatEvent) => Promise<void>
    close: () => void
    signal: AbortSignal
  }[] = []
  /** While set, the service refuses connections. */
  const refusal: { status?: number } = {}
  const found = visit()
  const answer = fetch
  vi.stubGlobal('fetch', async (url: string, init: RequestInit = {}) => {
    if (url !== CHAT || init.method) return answer(url, init)
    if (refusal.status) return new Response(null, refusal)
    const { readable, writable } = new TransformStream<Uint8Array>()
    const writer = writable.getWriter()
    chats.push({
      send: (event) =>
        act(() =>
          writer.write(
            new TextEncoder().encode(`data: ${JSON.stringify(event)}\n\n`),
          ),
        ),
      close: () => void writer.close(),
      signal: init.signal!,
    })
    return new Response(readable)
  })
  await waitFor(() => expect(isOpen('audio')).toBe(true))
  await press('加入会议')
  await screen.findByRole('button', { name: /参会者 2/ })
  await waitFor(() => expect(chats).toHaveLength(1))
  return { ...found, chats, refusal }
}
const report = async (reason: string) => {
  await userEvent.type(await screen.findByLabelText('举报原因'), reason)
  await press('提交举报')
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
}

/** Out of the meeting, as its host with somebody else there. */
const leave = async () => {
  await press('离开')
  const dialog = within(await screen.findByRole('alertdialog'))
  await userEvent.click(dialog.getByRole('button', { name: '离开' }))
}
const lose = (reason: DisconnectReason) => act(() => lastRoom().end(reason))

beforeEach(() => {
  livekit.rooms = []
  opened = []
  bodies = {}
  answers = {}
  SESSION.isOpen = true
  meeting = { id: 'm1', name: '周会', needs_password: false, me: ME }
  session = {
    host_id: 'u1',
    is_locked: false,
    screen_id: null,
    people: [
      { ...PERSON, id: 'u1', name: 'admin', is_removable: false },
      { ...PERSON, id: 'u2', name: '小红' },
    ],
  }
  getUserMedia.mockReset()
  getUserMedia.mockImplementation(async ({ video, audio }) => {
    const tracks = [
      ...(video ? [new FakeTrack('video', { deviceId: 'c1' })] : []),
      ...(audio ? [new FakeTrack('audio', { deviceId: 'a1' })] : []),
    ]
    opened.push(...tracks)
    return new FakeStream(tracks)
  })
  getDisplayMedia.mockReset()
  getDisplayMedia.mockImplementation(async () => {
    const tracks = [new FakeTrack('video'), new FakeTrack('audio')]
    opened.push(...tracks)
    return new FakeStream(tracks)
  })
  vi.mocked(startPicture).mockImplementation(FakePicture.start)
  vi.stubGlobal('MediaStream', FakeStream)
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  )
  Object.defineProperty(HTMLMediaElement.prototype, 'srcObject', {
    value: null,
    writable: true,
    configurable: true,
  })
  Object.defineProperty(navigator, 'mediaDevices', {
    value: Object.assign(new EventTarget(), {
      getUserMedia,
      getDisplayMedia,
      enumerateDevices: async () => [
        { kind: 'videoinput', deviceId: 'c1', label: '前置' },
        { kind: 'videoinput', deviceId: 'c2', label: '外接' },
        { kind: 'audioinput', deviceId: 'a1', label: '内置麦克风' },
      ],
    }),
    configurable: true,
  })
})

test('the password comes first, then the preparation', async () => {
  meeting.needs_password = true
  const { requests } = visit()
  await userEvent.type(await screen.findByLabelText('会议密码'), 'abcd')
  expect(getUserMedia).not.toHaveBeenCalled()
  answers[`POST ${BASE}/enter`] = [422, { error: 'wrong_meeting_password' }]
  await press('下一步')
  await screen.findByText('会议密码不正确')
  delete answers[`POST ${BASE}/enter`]
  meeting.needs_password = false
  await press('下一步')
  await screen.findByRole('button', { name: '加入会议' })
  expect(bodies[`POST ${BASE}/enter`]).toEqual({ password: 'abcd' })
  expect(requests).not.toContain(STAY)
})

const LI = { id: 'g1', username: '访客 小李', role: 'guest' }

test('guests enter a name, then the password, and join', async () => {
  SESSION.isOpen = false
  Object.assign(meeting, { me: null, needs_password: true })
  const { requests } = visit()
  const name = await screen.findByLabelText('你的姓名')
  expect(screen.getByRole('heading', { name: '周会' })).toBeDefined()
  expect(screen.queryByRole('navigation')).toBeNull()
  expect(getUserMedia).not.toHaveBeenCalled()
  await userEvent.type(name, '小李')
  answers[`POST ${BASE}/guest`] = [422, { error: 'blocked_word' }]
  await press('下一步')
  await screen.findByText('内容包含屏蔽词，请修改后再试')
  delete answers[`POST ${BASE}/guest`]
  meeting.me = LI
  await press('下一步')
  await userEvent.type(await screen.findByLabelText('会议密码'), 'abcd')
  expect(bodies[`POST ${BASE}/guest`]).toEqual({ name: '小李' })
  meeting.needs_password = false
  await press('下一步')
  await waitFor(() => expect(isOpen('audio')).toBe(true))
  session.people = [
    { ...PERSON, id: 'u2', name: '小红' },
    { ...PERSON, id: 'g1', name: '访客 小李', is_guest: true },
  ]
  session.host_id = 'u2'
  await press('加入会议')
  await screen.findByText('访客 小李（我）')
  await press('聊天')
  expect(await screen.findByLabelText('消息')).toBeDefined()
  await press('离开')
  await screen.findByText('你已离开会议')
  expect(count(requests, LEAVE)).toBe(1)
  expect(screen.queryByRole('link', { name: '返回首页' })).toBeNull()
  expect(requests).not.toContain('GET /api/meetings')
})

test('a guest who is not known any more enters a name again', async () => {
  SESSION.isOpen = false
  meeting.me = LI
  visit()
  answers[STAY] = [401, { error: 'signed_out' }]
  await waitFor(() => expect(isOpen('audio')).toBe(true))
  meeting.me = null
  await press('加入会议')
  await screen.findByLabelText('你的姓名')
  expect(isOpen('video') || isOpen('audio')).toBe(false)
})

test('people with an account can sign in and come back', async () => {
  SESSION.isOpen = false
  meeting.me = null
  const { router } = visit()
  await userEvent.click(await screen.findByRole('link', { name: '登录' }))
  await screen.findByLabelText('用户名')
  expect(router.state.location.search).toEqual({ from: '/meetings/m1' })
})

test('the preparation shows the own picture to nobody else', async () => {
  const { requests } = visit()
  await screen.findByLabelText('我的画面')
  await screen.findByRole('button', { name: '试音 5 秒' })
  expect(rooms()).toHaveLength(0)
  expect(requests).not.toContain(STAY)
})

test('joining sends both devices, and leaving closes them', async () => {
  const { requests } = await enter()
  expect(sent('camera')).toBeDefined()
  expect(lastRoom().options).toMatchObject({
    adaptiveStream: true,
    dynacast: true,
  })
  await leave()
  await screen.findByText('你已离开会议')
  expect(count(requests, LEAVE)).toBe(1)
  expect(lastRoom().isClosed).toBe(true)
  expect(isOpen('video') || isOpen('audio')).toBe(false)
  await press('重新加入')
  await screen.findByRole('button', { name: '加入会议' })
  await waitFor(() => expect(isOpen('video')).toBe(true))
})

test('leaving the page leaves the meeting', async () => {
  const { requests, router } = await enter()
  await act(() => router.navigate({ to: '/' }))
  await waitFor(() => expect(count(requests, LEAVE)).toBe(1))
  expect(isOpen('video') || isOpen('audio')).toBe(false)
})

test('closing the tab only disconnects', async () => {
  const { requests } = await enter()
  act(() => void window.dispatchEvent(new Event('pagehide')))
  expect(lastRoom().isClosed).toBe(true)
  expect(requests).not.toContain(LEAVE)
})

test('people join without any device', async () => {
  getUserMedia.mockRejectedValue(new DOMException('', 'NotFoundError'))
  visit()
  await screen.findByText('没有找到摄像头或麦克风')
  await press('加入会议')
  await screen.findByRole('button', { name: '离开' })
  expect(lastRoom().sent).toEqual([])
  expect(screen.getByLabelText('已静音')).toBeDefined()
})

test('without a camera the microphone still opens', async () => {
  const openNow = getUserMedia.getMockImplementation()!
  getUserMedia.mockImplementation(async (constraints) => {
    if (constraints.video) throw new DOMException('', 'NotFoundError')
    return openNow(constraints)
  })
  visit()
  await screen.findByText('没有找到摄像头，别人看不到你')
  await press('加入会议')
  await waitFor(() => expect(sent('microphone')).toBeDefined())
  expect(sent('camera')).toBeUndefined()
})

test('both devices can be off before joining', async () => {
  visit()
  await screen.findByLabelText('我的画面')
  await press('关闭摄像头')
  await press('关闭麦克风')
  expect(isOpen('video') || isOpen('audio')).toBe(false)
  await press('加入会议')
  await screen.findByRole('button', { name: '离开' })
  expect(lastRoom().sent).toEqual([])
  await press('打开麦克风')
  await waitFor(() => expect(sent('microphone')).toBeDefined())
})

test('another camera replaces the open one', async () => {
  visit()
  await screen.findByLabelText('我的画面')
  await userEvent.click(await screen.findByRole('combobox', { name: '摄像头' }))
  await userEvent.click(await screen.findByRole('option', { name: '外接' }))
  await waitFor(() =>
    expect(getUserMedia.mock.lastCall![0].video).toMatchObject({
      deviceId: 'c2',
    }),
  )
  expect(opened[0]!.isStopped).toBe(true)
  // Browsers without a choice of loudspeakers
  expect(screen.queryByRole('combobox', { name: '扬声器' })).toBeNull()
})

test.each([
  ['meeting_locked', '主持人锁定了会议，现在不能加入'],
  ['meeting_full', '会议最多 10 人，现在已经满了'],
])('a refused join (%s) stays in the preparation', async (error, text) => {
  answers[STAY] = [409, { error }]
  visit()
  await press('加入会议')
  await screen.findByText(text)
  await screen.findByRole('button', { name: '加入会议' })
  expect(rooms()).toHaveLength(0)
})

test('tiles mark the speaker, the host and who is muted', async () => {
  await enter()
  const camera = {
    source: 'camera',
    isMuted: false,
    track: { kind: 'video', attach: vi.fn(), detach: vi.fn() },
  }
  const person = remote('u2', '小红', {
    isSpeaking: true,
    trackPublications: new Map([['v', camera]]),
  })
  lastRoom().remoteParticipants.set('u2', person)
  act(() => lastRoom().emit(RoomEvent.ActiveSpeakersChanged))
  const [mine, other] = within(
    screen.getByRole('list', { name: '会议中的人' }),
  ).getAllByRole('listitem')
  expect(within(mine!).getByLabelText('主持人')).toBeDefined()
  expect(within(mine!).queryByLabelText('已静音')).toBeNull()
  expect(within(other!).getByLabelText('正在说话')).toBeDefined()
  expect(within(other!).getByLabelText('已静音')).toBeDefined()
  expect(camera.track.attach).toHaveBeenCalled()
})

test('a blocked sound gets a button', async () => {
  await enter()
  expect(screen.queryByRole('button', { name: '打开声音' })).toBeNull()
  lastRoom().canPlaybackAudio = false
  act(() => lastRoom().emit(RoomEvent.AudioPlaybackStatusChanged))
  await screen.findByRole('button', { name: '打开声音' })
})

test('a screen is claimed after the choice and before it is sent', async () => {
  const { requests } = await enter()
  const claim = `PUT ${BASE}/screen`
  getDisplayMedia.mockImplementationOnce(async () => {
    expect(requests).not.toContain(claim)
    const tracks = [new FakeTrack('video'), new FakeTrack('audio')]
    opened.push(...tracks)
    return new FakeStream(tracks)
  })
  session.screen_id = 'u1'
  await press('共享屏幕')
  await waitFor(() => expect(sent('screen_share_audio')).toBeDefined())
  expect(requests).toContain(claim)
  const picture = sent('screen_share')!.mediaStreamTrack
  expect(picture.contentHint).toBe('text')
  // Stopped in the browser itself
  act(() => void picture.dispatchEvent(new Event('ended')))
  await screen.findByRole('button', { name: '共享屏幕' })
  expect(requests).toContain(`DELETE ${BASE}/screen`)
  expect(sent('screen_share')).toBeUndefined()
  expect(opened.slice(-2).every((track) => track.isStopped)).toBe(true)
})

test('a refused claim stops the capture and tells who shares', async () => {
  await enter()
  answers[`PUT ${BASE}/screen`] = [409, { error: 'screen_taken' }]
  session.screen_id = 'u2'
  await press('共享屏幕')
  await screen.findByText('小红 正在共享屏幕，对方停止后你才能共享')
  expect(sent('screen_share')).toBeUndefined()
  expect(opened.slice(-2).every((track) => track.isStopped)).toBe(true)
  await screen.findByRole('button', { name: '共享屏幕' })
})

test('phones that cannot share a screen have no button for it', async () => {
  Object.defineProperty(navigator, 'mediaDevices', {
    value: Object.assign(new EventTarget(), {
      getUserMedia,
      enumerateDevices: async () => [],
    }),
    configurable: true,
  })
  await enter()
  expect(screen.queryByRole('button', { name: '共享屏幕' })).toBeNull()
})

test('the host controls the meeting', async () => {
  const { requests } = await enter()
  const people = session.people as unknown[]
  people.push({ ...PERSON, id: 'u3', name: '创建者', is_removable: false })
  await press(/参会者/)
  await press('静音 小红')
  await waitFor(() => expect(requests).toContain(`POST ${BASE}/people/u2/mute`))
  await screen.findByRole('button', { name: '静音 创建者' })
  expect(screen.queryByRole('button', { name: '移出 创建者' })).toBeNull()
  await press('移出 小红')
  answers[`DELETE ${BASE}/people/u2`] = [409, { error: 'cannot_remove' }]
  await press('移出')
  await screen.findByText('不能移出会议的创建者、管理员和主持人')
  session.is_locked = true
  await press('锁定会议')
  await screen.findByText('已锁定')
  expect(bodies[`PATCH ${BASE}/session`]).toEqual({ is_locked: true })
  await press('结束会议')
  expect(requests).not.toContain(`DELETE ${BASE}/session`)
  const question = await screen.findByRole('alertdialog')
  await userEvent.click(within(question).getByText('结束会议'))
  await waitFor(() => expect(requests).toContain(`DELETE ${BASE}/session`))
})

const GUEST = { ...PERSON, id: 'g1', name: '访客 小李', is_guest: true }
const MEMBER = { ...PERSON, id: 'u2', name: '小红' }
const LEAVING = { [LEAVE]: 1, [`DELETE ${BASE}/session`]: 0 }
const ENDING = { [LEAVE]: 0, [`DELETE ${BASE}/session`]: 1 }

test.each([
  [[], '会议里没有其他人了，要结束会议吗？', '结束会议', '仅离开'],
  [[GUEST, MEMBER], '离开后，小红 会成为主持人', '离开', '结束所有人的会议'],
  [
    [GUEST],
    '离开后，访客 小李 会成为主持人',
    '结束所有人的会议',
    '离开，让他们继续',
  ],
])('a host who leaves %j is asked', async (others, title, first, second) => {
  for (const choice of [first, second]) {
    const { requests } = await enter()
    ;(session.people as unknown[]).splice(1, 9, ...others)
    act(() => lastRoom().emit(RoomEvent.ParticipantConnected))
    await screen.findByRole('button', {
      name: new RegExp(`参会者 ${others.length + 1}`),
    })
    await press('离开')
    const dialog = within(await screen.findByRole('alertdialog'))
    expect(dialog.getByText(title)).toBeDefined()
    expect(dialog.getByText(/链接仍然有效/)).toBeDefined()
    await waitFor(() => expect(document.activeElement?.textContent).toBe(first))
    expect(requests).not.toContain(LEAVE)
    if (choice.includes('结束'))
      answers[`GET ${BASE}/session`] = [409, { error: 'meeting_ended' }]
    await userEvent.click(dialog.getByRole('button', { name: choice }))
    await screen.findByText(
      choice.includes('结束') ? '会议已结束' : '你已离开会议',
    )
    const wanted = choice.includes('结束') ? ENDING : LEAVING
    for (const [request, times] of Object.entries(wanted))
      expect(count(requests, request)).toBe(times)
    cleanup()
    answers = {}
    session.people = [{ ...PERSON, id: 'u1', name: 'admin' }, MEMBER]
  }
})

test('a host can stay after all', async () => {
  const { requests } = await enter()
  await press('离开')
  await press('取消')
  await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
  expect(requests).not.toContain(LEAVE)
})

test('handing over takes the controls away and is announced', async () => {
  await enter()
  await press(/参会者/)
  await press('让 小红 主持')
  session.host_id = 'u2'
  await press('移交')
  await screen.findByText('小红 现在是主持人')
  expect(bodies[`PATCH ${BASE}/session`]).toEqual({ host_id: 'u2' })
  expect(screen.queryByRole('button', { name: '静音 小红' })).toBeNull()
  expect(screen.queryByRole('button', { name: '锁定会议' })).toBeNull()
  session.host_id = 'u1'
  act(() => lastRoom().emit(RoomEvent.ParticipantConnected))
  await screen.findByText('你现在是主持人')
})

test('a mute by the host turns the microphone off', async () => {
  await enter()
  await act(async () => void (await sent('microphone')!.mute()))
  await screen.findByRole('button', { name: '打开麦克风' })
  expect(isOpen('audio')).toBe(false)
})

const REMOVED = DisconnectReason.PARTICIPANT_REMOVED

test.each([
  [REMOVED, 409, 'meeting_removed', '你被移出了会议'],
  [DisconnectReason.ROOM_DELETED, 409, 'meeting_ended', '会议已结束'],
  [REMOVED, 401, 'signed_out', '这个账号已被封禁，请联系管理员'],
  [DisconnectReason.ROOM_DELETED, 404, 'meeting_not_found', '会议已删除'],
])('end %s with %s %s is explained', async (reason, status, error, text) => {
  const { requests } = await enter()
  answers[`GET ${BASE}/session`] = [status, { error }]
  lose(reason)
  await screen.findByText(text)
  expect(isOpen('video') || isOpen('audio')).toBe(false)
  expect(count(requests, STAY)).toBe(1)
  expect(requests).not.toContain(LEAVE)
})

test('an end that the service tells first counts, too', async () => {
  await enter()
  answers[`GET ${BASE}/session`] = [409, { error: 'meeting_ended' }]
  act(() => lastRoom().emit(RoomEvent.ParticipantDisconnected))
  await screen.findByText('会议已结束')
  expect(lastRoom().isClosed).toBe(true)
})

test('another tab ends this one, which can continue', async () => {
  const { requests, router } = await enter()
  await press('关闭摄像头')
  lose(DisconnectReason.DUPLICATE_IDENTITY)
  await screen.findByText('会议已在另一个页面打开')
  expect(isOpen('audio')).toBe(false)
  expect(count(requests, STAY)).toBe(1)
  await press('在这里继续')
  await screen.findByRole('button', { name: '离开' })
  await waitFor(() => expect(sent('microphone')).toBeDefined())
  expect(count(requests, STAY)).toBe(2)
  expect(sent('camera')).toBeUndefined()
  lose(DisconnectReason.DUPLICATE_IDENTITY)
  await screen.findByText('会议已在另一个页面打开')
  await act(() => router.navigate({ to: '/' }))
  expect(requests).not.toContain(LEAVE)
})

test('a lost connection is told, and made again with the same devices', async () => {
  const { requests } = await enter()
  await press('关闭摄像头')
  const microphone = sent('microphone')!.mediaStreamTrack
  lastRoom().state = 'reconnecting'
  act(() => lastRoom().emit(RoomEvent.Reconnecting))
  await screen.findByText('正在重新连接…')
  // The stay has ended meanwhile, and the service cannot be reached at first
  answers[`GET ${BASE}/session`] = [409, { error: 'not_in_meeting' }]
  answers[STAY] = [502]
  lose(DisconnectReason.STATE_MISMATCH)
  await waitFor(() => expect(count(requests, STAY)).toBe(2))
  expect(screen.getByText('正在重新连接…')).toBeDefined()
  answers = {}
  await waitFor(() => expect(rooms()).toHaveLength(2))
  await waitFor(() =>
    expect(sent('microphone')?.mediaStreamTrack).toBe(microphone),
  )
  expect(screen.queryByText('正在重新连接…')).toBeNull()
  expect(sent('camera')).toBeUndefined()
  expect(isOpen('audio')).toBe(true)
  expect(requests).not.toContain(LEAVE)
})

test('a removal with a valid stay joins again', async () => {
  await enter()
  lose(REMOVED)
  await waitFor(() => expect(rooms()).toHaveLength(2))
  await waitFor(() => expect(sent('camera')).toBeDefined())
})

test('a shared screen goes on in the next connection', async () => {
  const { requests } = await enter()
  session.screen_id = 'u1'
  await press('共享屏幕')
  await waitFor(() => expect(sent('screen_share_audio')).toBeDefined())
  lose(DisconnectReason.STATE_MISMATCH)
  await waitFor(() => expect(rooms()).toHaveLength(2))
  await waitFor(() => expect(sent('screen_share_audio')).toBeDefined())
  expect(count(requests, `PUT ${BASE}/screen`)).toBe(2)
})

test('who missed the end of the stay joins again, unless that is refused', async () => {
  await enter()
  answers[`GET ${BASE}/session`] = [409, { error: 'not_in_meeting' }]
  answers[STAY] = [409, { error: 'meeting_locked' }]
  act(() => lastRoom().emit(RoomEvent.Reconnected))
  await screen.findByText('主持人锁定了会议，现在不能加入')
  await screen.findByRole('button', { name: '重新加入' })
})

test('a closed chat marks what others wrote since', async () => {
  const { chats } = await enterChat()
  await chats[0]!.send({ type: 'history', messages: [HI] })
  await press('聊天 1 条未读')
  await screen.findByText('hi')
  await screen.findByRole('button', { name: '聊天' })
  await userEvent.type(screen.getByLabelText('消息'), 'draft')
  await press('关闭聊天')
  const own = { ...HI, id: 2, user_id: 'u1', text: 'mine' }
  await chats[0]!.send({ type: 'message', message: own })
  expect(screen.getByRole('button', { name: '聊天' })).toBeDefined()
  await chats[0]!.send({ type: 'message', message: { ...HI, id: 3 } })
  await screen.findByRole('button', { name: '聊天 1 条未读' })
  await chats[0]!.send({ type: 'delete', id: 3 })
  await screen.findByRole('button', { name: '聊天' })
  // The list of people takes the place of the chat, which keeps the message
  await press('聊天')
  await press(/参会者 2/)
  await chats[0]!.send({ type: 'message', message: { ...HI, id: 4 } })
  await press('聊天 1 条未读')
  expect(screen.queryByRole('list', { name: '参会者' })).toBeNull()
  expect(screen.getByLabelText('消息')).toHaveProperty('value', 'draft')
  expect(chats).toHaveLength(1)
}, 20_000)

test('writing in a meeting, without a pause', async () => {
  await enterChat()
  await press('聊天')
  const field = screen.getByLabelText('消息')
  await userEvent.type(field, 'hello{Enter}')
  await waitFor(() => expect(bodies[`POST ${CHAT}`]).toEqual({ text: 'hello' }))
  expect(screen.queryByText(/慢速模式/)).toBeNull()
  answers[`POST ${CHAT}`] = [409, { error: 'muted' }]
  await userEvent.type(field, 'more{Enter}')
  await screen.findByText('你在这次会议中被禁言了')
  expect(field).toHaveProperty('value', 'more')
})

test('the role of host counts in the open chat', async () => {
  answers[`GET ${BASE}/mutes`] = [200, [{ id: 'u3', username: 'bob' }]]
  const { chats, requests } = await enterChat()
  await chats[0]!.send({ type: 'history', messages: [HI] })
  await press(/^聊天/)
  const items = async () => {
    await press('管理 小红 的消息')
    const menu = await screen.findAllByRole('menuitem')
    return menu.map((item) => item.textContent)
  }
  expect(await items()).toEqual([
    '删除消息',
    '禁言 小红',
    '举报消息',
    '举报 小红',
  ])
  await userEvent.click(screen.getByRole('menuitem', { name: '禁言 小红' }))
  await press('解除禁言 bob')
  await waitFor(() => expect(requests).toContain(`PUT ${BASE}/mutes/u2`))
  await waitFor(() => expect(requests).toContain(`DELETE ${BASE}/mutes/u3`))
  session.host_id = 'u2'
  act(() => lastRoom().emit(RoomEvent.ParticipantConnected))
  await waitFor(() => expect(screen.queryByText('已禁言')).toBeNull())
  expect(await items()).toEqual(['举报消息', '举报 小红'])
  await userEvent.keyboard('{Escape}')
  await waitFor(() => expect(screen.queryByRole('menuitem')).toBeNull())
  session.host_id = 'u1'
  act(() => lastRoom().emit(RoomEvent.ParticipantConnected))
  await screen.findByText('已禁言')
  await press('管理 小红 的消息')
  await userEvent.click(
    await screen.findByRole('menuitem', { name: '删除消息' }),
  )
  await waitFor(() => expect(requests).toContain(`DELETE ${CHAT}/1`))
}, 20_000)

test('the chat ends with the stay', async () => {
  const { chats, requests } = await enterChat()
  await press('聊天')
  answers[`GET ${BASE}/session`] = [409, { error: 'meeting_ended' }]
  lose(DisconnectReason.ROOM_DELETED)
  await screen.findByText('会议已结束')
  expect(chats[0]!.signal.aborted).toBe(true)
  expect(screen.queryByRole('region', { name: '聊天' })).toBeNull()
  expect(count(requests, STAY)).toBe(1)
})

test('the chat comes back with the next stay', async () => {
  vi.spyOn(Math, 'random').mockReturnValue(0)
  const { chats, refusal } = await enterChat()
  await press('聊天')
  await chats[0]!.send({ type: 'history', messages: [HI] })
  await screen.findByText('hi')
  answers[`GET ${BASE}/session`] = [409, { error: 'not_in_meeting' }]
  answers[STAY] = [502]
  refusal.status = 409
  chats[0]!.close()
  lose(DisconnectReason.STATE_MISMATCH)
  const chat = within(screen.getByRole('region', { name: '聊天' }))
  await chat.findByText('正在重新连接…')
  // Whose role it is now is open
  expect(screen.queryByText('已禁言')).toBeNull()
  answers = {}
  refusal.status = undefined
  await waitFor(() => expect(chats).toHaveLength(2), { timeout: 4000 })
  await chats[1]!.send({
    type: 'history',
    messages: [{ ...HI, id: 9, text: 'new' }],
  })
  await chat.findByText('new')
  expect(chat.queryByText('hi')).toBeNull()
  vi.mocked(Math.random).mockRestore()
}, 20_000)

test('the meeting, a message and people can be reported', async () => {
  session.host_id = 'u2'
  const { chats } = await enterChat()
  const path = `POST ${BASE}/reports`
  await press('举报会议')
  await screen.findByRole('dialog', { name: '举报会议' })
  await report('骚扰')
  expect(bodies[path]).toEqual({ reason: '骚扰' })
  await press(/参会者 2/)
  expect(screen.queryByRole('button', { name: '举报 admin' })).toBeNull()
  await press('举报 小红')
  await screen.findByRole('dialog', { name: '举报用户' })
  // The form outlives the person in the list
  ;(session.people as unknown[]).pop()
  act(() => lastRoom().emit(RoomEvent.ParticipantDisconnected))
  await waitFor(() => expect(screen.queryByText('小红')).toBeNull())
  await report('骂人')
  expect(bodies[path]).toEqual({ user: 'u2', reason: '骂人' })
  await chats[0]!.send({ type: 'history', messages: [HI] })
  await press(/^聊天/)
  await press('管理 小红 的消息')
  await userEvent.click(
    await screen.findByRole('menuitem', { name: '举报消息' }),
  )
  await screen.findByRole('dialog', { name: '举报消息' })
  await report('广告')
  expect(bodies[path]).toEqual({ message: 1, reason: '广告' })
}, 20_000)

test('streamers manage their meetings', async () => {
  ME.role = 'streamer'
  const writeText = vi.fn(async (_: string) => {})
  Object.defineProperty(navigator, 'clipboard', {
    value: { writeText },
    configurable: true,
  })
  const requests = serve((request, body) => {
    if (body) bodies[request] = body
    if (request === 'GET /api/meetings')
      return [
        200,
        [
          {
            id: 'm1',
            name: '周会',
            creator: 'admin',
            has_password: true,
            people: 3,
          },
        ],
      ]
    if (request === 'POST /api/meetings') return [201, { id: 'm2' }]
    return request.startsWith('GET') ? [200, []] : [204]
  })
  open('/meetings')
  await screen.findByText('3 人')
  await press('复制 周会 的链接')
  expect(writeText.mock.lastCall![0]).toMatch(/\/meetings\/m1$/)
  await press('编辑 周会')
  await userEvent.click(
    await screen.findByRole('checkbox', { name: '加入时需要密码' }),
  )
  await press('保存')
  await waitFor(() =>
    expect(bodies['PATCH /api/meetings/m1']).toEqual({
      name: '周会',
      password: null,
    }),
  )
  await waitFor(() => expect(screen.queryByLabelText('会议名称')).toBeNull())
  await press('新建会议')
  await userEvent.type(await screen.findByLabelText('会议名称'), '评审')
  await press('创建')
  await waitFor(() =>
    expect(bodies['POST /api/meetings']).toEqual({ name: '评审' }),
  )
  await waitFor(() => expect(screen.queryByLabelText('会议名称')).toBeNull())
  await press('删除 周会')
  await press('删除')
  await waitFor(() => expect(requests).toContain('DELETE /api/meetings/m1'))
})

test.each([
  ['viewer', true, false],
  ['streamer', false, false],
  ['streamer', true, true],
] as const)(
  'a %s with co-hosting %s sees the entry: %s',
  async (role, cohost, isShown) => {
    ME.role = role
    ME.cohost = cohost
    serve(() => [200, []])
    open('/')
    await screen.findAllByRole('link', { name: '直播' })
    ME.cohost = true
    expect(screen.queryAllByRole('link', { name: '会议' }).length > 0).toBe(
      isShown,
    )
  },
)
