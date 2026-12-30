import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { toast } from 'sonner'
import { beforeEach, expect, it, vi } from 'vitest'
import { connections } from '@/features/player/connections'
import { ME, open, ROOM, read, SESSION, serve } from '@/test/app'
import type { Room } from './api'

vi.mock('@fingerprintjs/fingerprintjs', () => ({
  default: { load: async () => ({ get: async () => ({ visitorId: 'f1' }) }) },
}))

const user = userEvent.setup()
const POLLED = { timeout: 8000 }
const BOB = { id: 'u3', username: 'bob' }

let room: Room
let refusal: 'room_password' | 'room_private' | null
let invited: { id: string; username: string }[]
let changes: [string, unknown][]
let replayUrl: string

/** Behaves like the service for one room whose password is `rain`. */
const service = () =>
  serve((request, body) => {
    if (request.startsWith('GET')) {
      if (request.startsWith('GET /api/rooms?')) return [200, [room]]
      if (request.endsWith('/invitations')) return [200, invited]
      if (refusal) return [403, { error: refusal }]
      if (request.endsWith('/seat')) return [200, { status: null }]
      if (request.endsWith('/recordings'))
        return [
          200,
          [
            {
              id: 'a',
              started_ms: 0,
              duration_ms: 1000,
              url: replayUrl,
              clips: [],
            },
          ],
        ]
      return read(request, room)
    }
    changes.push([request, body])
    if (request.endsWith('/entry')) {
      if ((body as { password: string }).password !== 'rain')
        return [422, { error: 'wrong_room_password' }]
      refusal = null
    }
    if (request === 'POST /api/rooms') return [201, { id: 'r1' }]
    if (request === 'POST /api/rooms/r1/invitations') {
      if ((body as { username: string }).username !== 'bob')
        return [404, { error: 'user_not_found' }]
      invited = [BOB]
    }
    if (request === 'DELETE /api/rooms/r1/invitations/u3') invited = []
    return [204]
  })

const enter = async (password: string) => {
  const field = await screen.findByLabelText('房间密码', {}, POLLED)
  await user.clear(field)
  await user.type(field, password)
  await user.click(screen.getByRole('button', { name: '进入' }))
}

async function choose(field: string, option: string) {
  await user.click(await screen.findByRole('combobox', { name: field }))
  await user.click(await screen.findByRole('option', { name: option }))
}

beforeEach(() => {
  // The next page would show those of the last test again
  toast.dismiss()
  room = { ...ROOM, status: 'live', can_manage: false, owner: null }
  refusal = null
  invited = []
  changes = []
  replayUrl = '/replay/a/old/index.m3u8'
})

it.each([true, false])(
  'opens a room after the right password (signed in: %s)',
  async (isSignedIn) => {
    SESSION.isOpen = isSignedIn
    refusal = 'room_password'
    service()
    const router = open('/rooms/r1')
    await enter('snow')
    expect(await screen.findByText('房间密码不正确')).toBeDefined()
    expect(screen.queryByLabelText('直播画面')).toBeNull()
    expect(screen.getByLabelText('房间密码')).toHaveProperty('value', 'snow')
    await enter('rain')
    expect(await screen.findByLabelText('直播画面')).toBeDefined()
    expect(screen.queryByLabelText('房间密码')).toBeNull()
    expect(router.state.location.href).toBe('/rooms/r1')
    expect(changes.slice(0, 2)).toEqual([
      ['POST /api/rooms/r1/entry', { password: 'snow' }],
      ['POST /api/rooms/r1/entry', { password: 'rain' }],
    ])
  },
  20_000,
)

it('keeps what is typed while the room is polled', async () => {
  refusal = 'room_password'
  const requests = service()
  open('/rooms/r1')
  const field = await screen.findByLabelText('房间密码')
  await user.type(field, 'ra')
  const polls = () => requests.filter((r) => r === 'GET /api/rooms/r1').length
  const before = polls()
  await waitFor(() => expect(polls()).toBeGreaterThan(before), POLLED)
  expect(screen.getByLabelText('房间密码')).toBe(field)
  expect(field).toHaveProperty('value', 'ra')
}, 20_000)

it('offers the sign-in to guests of a private room', async () => {
  SESSION.isOpen = false
  refusal = 'room_private'
  service()
  const router = open('/rooms/r1')
  expect(await screen.findByText('只有受邀的用户可以进入')).toBeDefined()
  await user.click(screen.getByRole('link', { name: '登录后进入' }))
  await screen.findByLabelText('用户名')
  expect(router.state.location.search).toEqual({ from: '/rooms/r1' })
})

it('tells users that a private room needs an invitation', async () => {
  refusal = 'room_private'
  service()
  open('/rooms/r1')
  expect(await screen.findByText('只有受邀的用户可以进入')).toBeDefined()
  expect(screen.queryByRole('link', { name: '登录后进入' })).toBeNull()
  expect(screen.queryByLabelText('房间密码')).toBeNull()
})

it('removes picture, chat and stage once access is lost', async () => {
  room = { ...room, mode: 'cohost' }
  service()
  open('/rooms/r1')
  const video = await screen.findByLabelText<HTMLVideoElement>('直播画面')
  expect(screen.getByRole('region', { name: '聊天' })).toBeDefined()
  expect(await screen.findByRole('button', { name: '申请上台' })).toBeDefined()
  fireEvent.playing(video)
  fireEvent.click(await screen.findByRole('button', { name: '打开声音' }))
  fireEvent.volumeChange(video)

  refusal = 'room_password'
  await screen.findByLabelText('房间密码', {}, POLLED)
  expect(screen.queryByLabelText('直播画面')).toBeNull()
  expect(screen.queryByRole('region', { name: '聊天' })).toBeNull()
  expect(screen.queryByRole('button', { name: '申请上台' })).toBeNull()

  await enter('rain')
  const next = await screen.findByLabelText<HTMLVideoElement>('直播画面')
  expect(next).not.toBe(video)
  expect(next.muted).toBe(true)
  expect(screen.getByRole('region', { name: '聊天' })).toBeDefined()

  refusal = 'room_private'
  await screen.findByText('只有受邀的用户可以进入', {}, POLLED)
  expect(screen.queryByLabelText('直播画面')).toBeNull()
}, 30_000)

it('stops a replay once access is lost and starts it anew', async () => {
  const connect = vi
    .spyOn(connections, 'hls')
    .mockResolvedValue({ show: vi.fn() })
  service()
  open('/rooms/r1/replays/a')
  await screen.findByLabelText('回放画面')
  await waitFor(() => expect(connect).toHaveBeenCalledOnce())
  refusal = 'room_password'
  await screen.findByLabelText('房间密码', {}, POLLED)
  expect(screen.queryByLabelText('回放画面')).toBeNull()
  expect(connect.mock.calls[0]![1].aborted).toBe(true)
  replayUrl = '/replay/a/new/index.m3u8'
  await enter('rain')
  await screen.findByLabelText('回放画面')
  await waitFor(() => expect(connect).toHaveBeenCalledTimes(2))
  expect(connect.mock.lastCall![0]).toBe(replayUrl)
}, 20_000)

it('creates a room with a password', async () => {
  service()
  open('/studio')
  await user.click(await screen.findByRole('button', { name: '新建房间' }))
  await user.type(await screen.findByLabelText('房间名称'), '新节目')
  expect(screen.getByText('有链接的人都可以进入')).toBeDefined()
  expect(screen.queryByLabelText('房间密码')).toBeNull()
  await choose('访问权限', '私密')
  expect(await screen.findByText(/只有受邀的用户可以进入/)).toBeDefined()
  await choose('访问权限', '密码')
  expect(await screen.findByText('输入密码后才能进入')).toBeDefined()
  const field = screen.getByLabelText<HTMLInputElement>('房间密码')
  expect(field.required).toBe(true)
  expect([field.minLength, field.maxLength]).toEqual([4, 64])
  expect(field.getAttribute('autocomplete')).toBe('off')
  await user.type(field, 'rain')
  await user.click(screen.getByRole('button', { name: '创建' }))
  await waitFor(() =>
    expect(changes).toEqual([
      [
        'POST /api/rooms',
        {
          name: '新节目',
          mode: 'standard',
          description: '',
          access: 'password',
          password: 'rain',
        },
      ],
    ]),
  )
}, 20_000)

it('keeps what was typed when the name has a blocked word', async () => {
  serve((request) =>
    request.startsWith('GET')
      ? read(request, ROOM)
      : [422, { error: 'blocked_word' }],
  )
  open('/studio')
  await user.click(await screen.findByRole('button', { name: '新建房间' }))
  const name = await screen.findByLabelText('房间名称')
  await user.type(name, 'bad')
  await user.type(screen.getByLabelText('简介（选填）'), 'more')
  await user.click(screen.getByRole('button', { name: '创建' }))
  expect(await screen.findByText('内容包含屏蔽词，请修改后再试')).toBeDefined()
  expect(name).toHaveProperty('value', 'bad')
  expect(screen.getByLabelText('简介（选填）')).toHaveProperty('value', 'more')
})

it('keeps the password of a room when the field stays empty', async () => {
  room = { ...ROOM, access: 'password' }
  service()
  open('/studio')
  await user.click(await screen.findByRole('button', { name: '编辑 晚间节目' }))
  const field = await screen.findByLabelText<HTMLInputElement>('房间密码')
  expect(field.required).toBe(false)
  await user.click(screen.getByRole('button', { name: '保存' }))
  const values = { name: '晚间节目', mode: 'standard', description: '' }
  await waitFor(() =>
    expect(changes).toEqual([
      ['PATCH /api/rooms/r1', { ...values, access: 'password' }],
    ]),
  )
})

it('invites users to a private room and removes them', async () => {
  room = { ...ROOM, access: 'private' }
  service()
  open('/studio')
  await user.click(await screen.findByRole('button', { name: '邀请 晚间节目' }))
  const dialog = within(await screen.findByRole('dialog'))
  expect(await dialog.findByText('还没有邀请任何人')).toBeDefined()
  const field = dialog.getByLabelText<HTMLInputElement>('用户名')
  await user.type(field, 'bo')
  await user.click(dialog.getByRole('button', { name: '邀请' }))
  expect(await screen.findByText('用户不存在或已删除')).toBeDefined()
  expect(field.value).toBe('bo')
  await user.type(field, 'b')
  await user.click(dialog.getByRole('button', { name: '邀请' }))
  await user.click(await dialog.findByRole('button', { name: '取消邀请 bob' }))
  expect(await dialog.findByText('还没有邀请任何人')).toBeDefined()
  expect(field.value).toBe('')
  expect(changes.at(-1)![0]).toBe('DELETE /api/rooms/r1/invitations/u3')
}, 20_000)

it.each([
  ['password', '需要密码'],
  ['private', '私密房间'],
] as const)('marks rooms with access %s in lists', async (access, label) => {
  ME.role = 'viewer'
  room = { ...room, access }
  service()
  open('/')
  const table = await screen.findByRole('table', { name: '房间' })
  expect(await within(table).findByRole('img', { name: label })).toBeDefined()
  expect(screen.getAllByRole('img', { name: label })).toHaveLength(2)
})

it('marks no open room and offers no invitations for it', async () => {
  room = ROOM
  service()
  open('/studio')
  await screen.findByRole('button', { name: '编辑 晚间节目' })
  expect(screen.queryByRole('img', { name: /密码|私密/ })).toBeNull()
  expect(screen.queryByRole('button', { name: '邀请 晚间节目' })).toBeNull()
})
