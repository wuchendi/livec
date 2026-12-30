import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, expect, it } from 'vitest'
import type { Room } from '@/features/rooms/api'
import { ME, open, ROOM, read, SESSION, serve } from '@/test/app'

let rooms: Room[]
let changes: [string, unknown][]
const user = userEvent.setup()

/** Behaves like the service for one room list. */
function service() {
  return serve((request, body) => {
    if (request.startsWith('GET /api/rooms?')) return [200, rooms]
    if (request.startsWith('GET')) return read(request, rooms[0]!)
    changes.push([request, body])
    if (request === 'POST /api/rooms') {
      rooms = [{ ...ROOM, id: 'r2', ...(body as object) }]
      return [201, { id: 'r2' }]
    }
    if (request.endsWith('/stream-key'))
      return [200, { url: '/rtc/v1/whip/?app=live&stream=r1&key=k' }]
    if (request === 'POST /api/rooms/r1/broadcast')
      rooms = [{ ...ROOM, status: 'ready' }]
    if (request === 'DELETE /api/rooms/r1/broadcast')
      rooms = [{ ...ROOM, status: 'ended', end_reason: 'stopped' }]
    if (request === 'DELETE /api/rooms/r1') rooms = []
    return [204]
  })
}

beforeEach(() => {
  rooms = [ROOM]
  changes = []
  ME.cohost = true
})

it('signs in and out', async () => {
  SESSION.isOpen = false
  const requests = serve((request, body) => {
    if (request === 'POST /api/session') {
      SESSION.isOpen = (body as { password: string }).password === 'pass'
      return SESSION.isOpen ? [201, ME] : [401, { error: 'wrong_login' }]
    }
    if (request !== 'DELETE /api/session') return read(request, ROOM)
    SESSION.isOpen = false
    return [204]
  })
  open('/')
  await user.type(await screen.findByLabelText('用户名'), 'admin')
  const password = screen.getByLabelText('密码')
  await user.type(password, 'no')
  expect(password).toHaveProperty('type', 'password')
  await user.click(screen.getByRole('button', { name: '显示密码' }))
  expect(password).toHaveProperty('type', 'text')
  expect(password).toHaveProperty('value', 'no')
  await user.click(screen.getByRole('button', { name: '隐藏密码' }))
  expect(password).toHaveProperty('type', 'password')
  await user.click(screen.getByRole('button', { name: '登录' }))
  await screen.findByText('用户名或密码不正确')
  expect(screen.queryByRole('navigation')).toBeNull()
  expect(requests).not.toContain('GET /api/rooms?scope=watch')
  await user.clear(screen.getByLabelText('密码'))
  await user.type(screen.getByLabelText('密码'), 'pass')
  await user.click(screen.getByRole('button', { name: '登录' }))
  expect(await screen.findByRole('table', { name: '房间' })).toBeDefined()
  await user.click(screen.getByRole('button', { name: '我的账号' }))
  await user.click(await screen.findByRole('menuitem', { name: '退出登录' }))
  await screen.findByLabelText('用户名')
})

it('asks again when the service refuses the session', async () => {
  serve((request) =>
    request.startsWith('GET')
      ? read(request, ROOM)
      : [401, { error: 'signed_out' }],
  )
  open('/studio/r1')
  await user.click(await screen.findByRole('button', { name: '开始直播' }))
  expect(await screen.findByLabelText('用户名')).toBeDefined()
  expect(await screen.findByText('登录已过期，请重新登录')).toBeDefined()
})

it('creates a room and opens it', async () => {
  rooms = []
  service()
  const router = open('/studio')
  await user.click(await screen.findByRole('button', { name: '新建房间' }))
  await user.type(await screen.findByLabelText('房间名称'), '新节目')
  await user.type(screen.getByLabelText('简介（选填）'), ' 每周五 ')
  await user.click(screen.getByRole('button', { name: '创建' }))
  await waitFor(() => expect(router.state.location.pathname).toBe('/studio/r2'))
  expect(changes).toEqual([
    [
      'POST /api/rooms',
      {
        name: '新节目',
        mode: 'standard',
        description: '每周五',
        access: 'open',
      },
    ],
  ])
})

it('renames a room', async () => {
  service()
  open('/studio')
  await user.click(await screen.findByRole('button', { name: '编辑 晚间节目' }))
  const name = await screen.findByLabelText('房间名称')
  await user.clear(name)
  await user.type(name, '早间节目')
  await user.click(screen.getByRole('button', { name: '保存' }))
  await waitFor(() =>
    expect(changes).toEqual([
      [
        'PATCH /api/rooms/r1',
        {
          name: '早间节目',
          mode: 'standard',
          description: '',
          access: 'open',
        },
      ],
    ]),
  )
  await waitFor(() => expect(screen.queryByLabelText('房间名称')).toBeNull())
})

/** Opens the menu of modes and gives its texts. */
async function modes() {
  await user.click(await screen.findByRole('combobox', { name: '直播模式' }))
  return (await screen.findAllByRole('option')).map((o) => o.textContent)
}

it('offers co-hosting where it runs', async () => {
  service()
  open('/studio')
  await user.click(await screen.findByRole('button', { name: '新建房间' }))
  await user.type(await screen.findByLabelText('房间名称'), '新节目')
  expect(await modes()).toEqual(['单人直播', '连麦直播'])
  await user.click(screen.getByRole('option', { name: '连麦直播' }))
  await user.click(screen.getByRole('button', { name: '创建' }))
  await waitFor(() =>
    expect(changes).toEqual([
      [
        'POST /api/rooms',
        { name: '新节目', mode: 'cohost', description: '', access: 'open' },
      ],
    ]),
  )
})

it('does not offer co-hosting elsewhere', async () => {
  ME.cohost = false
  service()
  open('/studio')
  await user.click(await screen.findByRole('button', { name: '新建房间' }))
  expect(await modes()).toEqual(['单人直播'])
  expect(screen.queryByText(/没有启用连麦/)).toBeNull()
})

it('switches a co-host room to standard where co-hosting does not run', async () => {
  ME.cohost = false
  rooms = [{ ...ROOM, mode: 'cohost' }]
  service()
  open('/studio')
  await user.click(await screen.findByRole('button', { name: '编辑 晚间节目' }))
  expect(
    (await screen.findByRole('combobox', { name: '直播模式' })).textContent,
  ).toContain('连麦直播')
  expect(screen.getByText(/没有启用连麦/)).toBeDefined()
  await modes()
  await user.click(screen.getByRole('option', { name: '单人直播' }))
  await user.click(screen.getByRole('button', { name: '保存' }))
  await waitFor(() =>
    expect(changes).toEqual([
      [
        'PATCH /api/rooms/r1',
        {
          name: '晚间节目',
          mode: 'standard',
          description: '',
          access: 'open',
        },
      ],
    ]),
  )
})

it('locks the mode and deletion during a broadcast', async () => {
  rooms = [{ ...ROOM, status: 'live' }]
  service()
  open('/studio')
  expect(
    (
      await screen.findByRole<HTMLButtonElement>('button', {
        name: '删除 晚间节目',
      })
    ).disabled,
  ).toBe(true)
  await user.click(screen.getByRole('button', { name: '编辑 晚间节目' }))
  expect(await screen.findByText('直播期间不能切换模式')).toBeDefined()
})

it('deletes a room only after confirmation', async () => {
  service()
  open('/studio')
  await user.click(await screen.findByRole('button', { name: '删除 晚间节目' }))
  expect(await screen.findByText('删除“晚间节目”？')).toBeDefined()
  expect(changes).toEqual([])
  await user.click(screen.getByRole('button', { name: '删除' }))
  expect(await screen.findByText('还没有房间')).toBeDefined()
})

it('starts and ends a broadcast', async () => {
  service()
  open('/studio/r1')
  await user.click(await screen.findByRole('button', { name: '开始直播' }))
  expect(await screen.findByRole('button', { name: '摄像头' })).toBeDefined()
  await user.click(screen.getByRole('button', { name: '结束直播' }))
  await user.click(
    (await screen.findAllByRole('button', { name: '结束直播' })).at(-1)!,
  )
  expect(await screen.findByRole('button', { name: '开始直播' })).toBeDefined()
  expect(screen.queryByRole('button', { name: '摄像头' })).toBeNull()
})

it('says to start the broadcast before OBS', async () => {
  service()
  open('/studio/r1')
  const hint = /先点右上角的“开始直播”/
  expect(await screen.findByText(hint)).toBeDefined()
  await user.click(screen.getByRole('button', { name: '开始直播' }))
  await waitFor(() => expect(screen.queryByText(hint)).toBeNull())
})

it('shows the OBS address after confirmation', async () => {
  service()
  open('/studio/r1')
  await user.click(await screen.findByRole('button', { name: '生成 OBS 地址' }))
  await user.click(await screen.findByRole('button', { name: '生成' }))
  const address = await screen.findByLabelText<HTMLInputElement>('OBS 推流地址')
  expect(address.value).toBe(
    `${location.origin}/rtc/v1/whip/?app=live&stream=r1&key=k`,
  )
})

it('says when an admin stopped the broadcast', async () => {
  rooms = [{ ...ROOM, status: 'ended', end_reason: 'forced' }]
  service()
  open('/studio/r1')
  expect(await screen.findByText('上一场直播被管理员停止了。')).toBeDefined()
})
