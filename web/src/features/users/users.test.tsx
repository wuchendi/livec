import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, test } from 'vitest'
import { ME, open, ROOM, read, serve } from '@/test/app'

const user = userEvent.setup()
const BOB = {
  id: 'u3',
  username: 'bob',
  role: 'viewer',
  created_ms: 0,
  is_banned: true,
}
const ANN = {
  id: 'u2',
  username: 'ann',
  role: 'streamer',
  created_ms: 0,
  is_banned: false,
}

function service() {
  const changes: [string, unknown][] = []
  serve((request, body) => {
    if (request === 'GET /api/users')
      return [200, [{ ...ME, created_ms: 0, is_banned: false }, ANN, BOB]]
    if (request.startsWith('GET')) return read(request, ROOM)
    changes.push([request, body])
    return [204]
  })
  return changes
}

test('admins create, edit and delete users', async () => {
  const changes = service()
  open('/users')
  await user.click(await screen.findByRole('button', { name: '新建用户' }))
  await user.type(await screen.findByLabelText('用户名'), 'bob')
  await user.type(screen.getByLabelText('密码'), 'password')
  await user.click(screen.getByRole('combobox'))
  await user.click(await screen.findByRole('option', { name: '主播' }))
  await user.click(screen.getByRole('button', { name: '创建' }))
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

  await user.click(screen.getByRole('button', { name: '编辑 ann' }))
  await user.type(await screen.findByLabelText('新密码'), 'password2')
  await user.click(screen.getByRole('button', { name: '保存' }))
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

  await user.click(screen.getByRole('button', { name: '删除 ann' }))
  const question = await screen.findByRole('alertdialog')
  await user.click(within(question).getByRole('button', { name: '删除' }))
  await waitFor(() =>
    expect(changes).toEqual([
      [
        'POST /api/users',
        { username: 'bob', password: 'password', role: 'streamer' },
      ],
      ['PATCH /api/users/u2', { password: 'password2' }],
      ['DELETE /api/users/u2', undefined],
    ]),
  )
  expect(screen.getByRole('button', { name: '删除 admin' })).toHaveProperty(
    'disabled',
    true,
  )
})

test('users change the own password', async () => {
  const changes = service()
  open('/')
  await user.click(await screen.findByRole('button', { name: '我的账号' }))
  await user.click(await screen.findByRole('menuitem', { name: '修改密码' }))
  await user.type(await screen.findByLabelText('当前密码'), 'admin')
  await user.type(screen.getByLabelText('新密码'), 'password')
  await user.click(screen.getByRole('button', { name: '保存' }))
  await screen.findByText('密码已修改，其他设备需要重新登录')
  expect(changes).toEqual([
    ['PUT /api/me/password', { current: 'admin', new: 'password' }],
  ])
})

it.each(['/studio', '/studio/r1', '/live', '/users', '/audit'])(
  'keeps viewers out of %s',
  async (path) => {
    ME.role = 'viewer'
    service()
    open(path)
    await screen.findByText('没有权限')
    expect(screen.queryByRole('link', { name: '主播台' })).toBeNull()
    expect(screen.queryByRole('link', { name: '用户' })).toBeNull()
  },
)

test('streamers see only their own rooms in the studio', async () => {
  ME.role = 'streamer'
  const rooms = [ROOM, { ...ROOM, id: 'r2', name: '别人的', can_manage: false }]
  serve((request) =>
    request === 'GET /api/rooms' ? [200, rooms] : read(request, rooms[1]!),
  )
  const router = open('/studio')
  await screen.findByRole('row', { name: /晚间节目/ })
  expect(screen.queryByText('别人的')).toBeNull()
  expect(screen.queryByRole('link', { name: '用户' })).toBeNull()
  await router.navigate({ to: '/' })
  await screen.findByRole('row', { name: /别人的/ })
  await router.navigate({ to: '/studio/$roomId', params: { roomId: 'r2' } })
  await screen.findByText('这是别人的房间')
})

test('admins ban and unban users', async () => {
  const changes = service()
  open('/users')
  await screen.findByText('已封禁')
  await user.click(screen.getByRole('button', { name: '封禁 ann' }))
  const question = await screen.findByRole('alertdialog')
  await user.click(within(question).getByRole('button', { name: '封禁' }))
  await user.click(await screen.findByRole('button', { name: '解封 bob' }))
  await waitFor(() =>
    expect(changes.map(([request]) => request)).toEqual([
      'PUT /api/users/u2/ban',
      'DELETE /api/users/u3/ban',
    ]),
  )
})

test('admins stop an active broadcast', async () => {
  const rooms = [
    { ...ROOM, status: 'live', live_ms: 0, owner: 'ann' },
    { ...ROOM, id: 'r2', name: '没有开播' },
  ]
  const requests = serve((request) =>
    request.startsWith('GET') ? [200, rooms] : [204],
  )
  open('/live')
  await screen.findByRole('row', { name: /晚间节目.*ann/ })
  expect(screen.queryByText('没有开播')).toBeNull()
  await user.click(screen.getByRole('button', { name: '停播 晚间节目' }))
  const question = await screen.findByRole('alertdialog')
  await user.click(within(question).getByRole('button', { name: '停播' }))
  await waitFor(() =>
    expect(requests).toContain('DELETE /api/rooms/r1/broadcast'),
  )
})
