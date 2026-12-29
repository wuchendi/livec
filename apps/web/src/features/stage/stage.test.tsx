import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, expect, test, vi } from 'vitest'
import { open, ROOM, read, serve } from '@/test/app'

const stage = vi.hoisted(() => ({
  rooms: [] as { emit: (event: string) => void; isClosed: boolean }[],
  tracks: [] as { isStopped: boolean }[],
  refusal: undefined as Error | undefined,
}))

vi.mock('livekit-client', () => {
  class Room {
    state = 'connected'
    canPlaybackAudio = true
    isClosed = false
    handlers = new Map<string, () => void>()
    remoteParticipants = new Map([['host', person('host', '')]])
    localParticipant = {
      ...person('g1', 'admin'),
      publishTrack: vi.fn(),
      setMicrophoneEnabled: vi.fn(),
      setCameraEnabled: vi.fn(),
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
    async connect() {}
    async disconnect() {
      this.isClosed = true
    }
  }
  const person = (identity: string, name: string) => ({
    identity,
    name,
    isMicrophoneEnabled: true,
    isCameraEnabled: true,
    videoTrackPublications: new Map(),
    audioTrackPublications: new Map(),
  })
  return {
    Room,
    RoomEvent: new Proxy({}, { get: (_, name) => name }),
    createLocalTracks: async () => {
      if (stage.refusal) throw stage.refusal
      const track = {
        isStopped: false,
        stop() {
          this.isStopped = true
        },
      }
      stage.tracks.push(track)
      return [track]
    },
  }
})

const SHOW = { ...ROOM, mode: 'cohost', status: 'live' } as const
const TICKET = { url: 'ws://stage', token: 't' }

beforeEach(() => {
  stage.rooms = []
  stage.tracks = []
  stage.refusal = undefined
})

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
  expect(stage.tracks[0]?.isStopped).toBe(true)
  expect(stage.rooms[0]?.isClosed).toBe(true)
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
  expect(stage.rooms[0]?.isClosed).toBe(true)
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
  stage.refusal = new DOMException('denied', 'NotAllowedError')
  const requests = serve((request) =>
    request === 'GET /api/rooms/r1/stage' ? [200, []] : read(request, SHOW),
  )
  open('/studio/r1')
  const enter = await screen.findByRole('button', { name: '打开摄像头上台' })
  await userEvent.click(enter)
  await screen.findByText(/摄像头/, { selector: '[data-title]' })
  expect(requests).not.toContain('POST /api/rooms/r1/stage')
})
