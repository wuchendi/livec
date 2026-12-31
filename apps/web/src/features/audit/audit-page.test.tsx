import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, test } from 'vitest'
import { open, ROOM, read, serve } from '@/test/app'
import type { Entry } from './entry'

const entry = (id: number, action: string, more: Partial<Entry> = {}) => ({
  id,
  at_ms: 1766650000000,
  actor: 'admin',
  actor_role: 'admin',
  action,
  room_id: null,
  meeting_id: null,
  room: null,
  room_owner: null,
  ip: '203.0.113.7',
  user_agent: null,
  request_id: null,
  detail: null,
  ...more,
})

const page = (items: object[], total = items.length): [number, object] => [
  200,
  { items, total, page_size: 20 },
]

test('lists what happened, page by page', async () => {
  const requests = serve((request) => {
    if (request === 'GET /api/audit?page=1')
      return page(
        [
          entry(28, 'stage.dismiss', {
            detail: { guest: '小红', status: 'rejected' },
          }),
          entry(27, 'stage.dismiss', {
            detail: { guest: '小刚', status: 'removed' },
          }),
          entry(26, 'room.update', {
            detail: {
              changes: {
                name: ['viewer', '晚间节目'],
                mode: ['standard', 'cohost'],
              },
            },
          }),
          entry(25, 'broadcast.end', {
            actor: null,
            ip: null,
            detail: { reason: 'publisher_lost', duration_ms: 3_661_000 },
          }),
          entry(24, 'session.refuse', {
            actor: null,
            detail: { reason: 'wrong_password', user: 'admin' },
          }),
          entry(23, 'new.action'),
          entry(20, 'clip.create', {
            detail: { name: '开场', start_ms: 0, end_ms: 65_000 },
          }),
          entry(19, 'clip.rename', {
            detail: { changes: { name: ['开场', '片头'] } },
          }),
          entry(18, 'clip.delete', { detail: { name: '片头' } }),
          entry(21, 'notification.update', {
            detail: { channel: 'telegram', is_active: false },
          }),
          entry(22, 'replay.ready', {
            actor: null,
            detail: { duration_ms: 60_000, missing_parts: 2 },
          }),
        ],
        26,
      )
    if (request === 'GET /api/audit?page=2')
      return page([entry(1, 'session.create')], 26)
    return read(request, ROOM)
  })
  open('/audit')
  await screen.findByText('拒绝上台')
  expect(screen.getByText('请嘉宾下台')).toBeTruthy()
  expect(screen.getByText('嘉宾：小红')).toBeTruthy()
  expect(screen.getByText('剪辑片段')).toBeTruthy()
  expect(screen.getByText('名称：开场，范围：0:00 到 1:05')).toBeTruthy()
  expect(screen.getByText('重命名片段')).toBeTruthy()
  expect(screen.getByText('名称：开场 → 片头')).toBeTruthy()
  expect(screen.getByText('删除片段')).toBeTruthy()
  expect(
    screen.getByText('名称：viewer → 晚间节目，模式：单人直播 → 连麦直播'),
  ).toBeTruthy()
  expect(screen.getAllByText('系统')).toHaveLength(2)
  expect(screen.getByText('原因：中断后没有恢复，时长：1:01:01')).toBeTruthy()
  expect(screen.getByText('未登录')).toBeTruthy()
  expect(screen.getByText('原因：密码错误，用户：admin')).toBeTruthy()
  expect(screen.getByText('new.action')).toBeTruthy()
  expect(screen.getByText('通道：Telegram，已停用')).toBeTruthy()
  expect(screen.getByText('时长：1:00，缺少片段：2 个')).toBeTruthy()
  await userEvent.click(screen.getByRole('button', { name: '下一页' }))
  await screen.findByRole('cell', { name: '登录' })
  expect(requests).toContain('GET /api/audit?page=2')
})

test('explains who may enter a room and who was refused', async () => {
  serve((request) =>
    request.startsWith('GET /api/audit')
      ? page([
          entry(5, 'room.refuse_password', {
            actor: null,
            detail: { reason: 'wrong_password' },
          }),
          entry(4, 'room.uninvite', { detail: { user: 'bob' } }),
          entry(3, 'room.invite', { detail: { user: 'ann' } }),
          entry(2, 'room.update', {
            detail: {
              changes: { access: ['open', 'password'] },
              is_password_reset: true,
            },
          }),
          entry(1, 'room.create', {
            detail: { name: '晚间节目', access: 'private' },
          }),
        ])
      : read(request, ROOM),
  )
  open('/audit')
  await screen.findByText('房间密码被拒')
  for (const text of [
    '未登录',
    '原因：密码错误',
    '取消邀请',
    '用户：bob',
    '邀请用户',
    '用户：ann',
    '重置了密码，访问权限：公开 → 密码',
    '名称：晚间节目，访问权限：私密',
  ])
    expect(screen.getByText(text)).toBeTruthy()
})

test('explains reports and changes of the blocked words', async () => {
  serve((request) =>
    request.startsWith('GET /api/audit')
      ? page([
          entry(4, 'report.settle', {
            detail: { kind: 'message', user: 'ann', outcome: 'dismissed' },
          }),
          entry(3, 'report.create', { detail: { kind: 'room', user: null } }),
          entry(2, 'word.update', {
            detail: { added: ['bad', 'worse'], removed: ['old'] },
          }),
          entry(1, 'word.update', { detail: { added: ['old'], removed: [] } }),
        ])
      : read(request, ROOM),
  )
  open('/audit')
  await screen.findByText('处理举报')
  for (const text of [
    '用户：ann，对象：消息，结果：已驳回',
    '提交举报',
    '对象：房间',
    '新增：bad、worse，删除：old',
    '新增：old',
  ])
    expect(screen.getByText(text)).toBeTruthy()
  expect(screen.getAllByText('修改屏蔽词')).toHaveLength(2)
})

test('explains meetings, with their name and creator', async () => {
  const meeting = { meeting_id: 'm1', room: '周会', room_owner: 'ann' }
  const about = (id: number, action: string, detail: Entry['detail'] = null) =>
    entry(id, action, { ...meeting, detail })
  const requests = serve((request) =>
    request.startsWith('GET /api/audit')
      ? page([
          about(14, 'meeting.create', { name: '周会', has_password: true }),
          about(13, 'meeting.update', {
            changes: { has_password: [true, false] },
          }),
          about(12, 'meeting.refuse_password', { reason: 'wrong_password' }),
          about(11, 'meeting.join'),
          about(10, 'meeting.leave', { user: 'bob' }),
          about(9, 'meeting.remove', { user: 'eve' }),
          about(8, 'meeting.mute', { user: 'eve' }),
          about(7, 'meeting.lock'),
          about(6, 'meeting.unlock'),
          about(5, 'meeting.hand_over', { user: 'bob' }),
          about(4, 'meeting.end'),
          about(3, 'meeting.delete'),
          about(2, 'chat.mute', { user: 'eve' }),
          about(1, 'report.create', { kind: 'meeting', user: null }),
        ])
      : read(request, ROOM),
  )
  open('/audit')
  for (const text of [
    '新建会议',
    '名称：周会，需要密码',
    '修改会议',
    '密码：有 → 无',
    '会议密码被拒',
    '加入会议',
    '离开会议',
    '移出会议',
    '静音参会者',
    '锁定会议',
    '解除锁定',
    '移交主持人',
    '结束会议',
    '删除会议',
    '禁言',
    '对象：会议',
  ])
    expect(await screen.findByText(text)).toBeTruthy()
  expect(screen.getAllByText('周会')).toHaveLength(14)
  await userEvent.click(screen.getByText('加入会议'))
  const sheet = within(await screen.findByRole('dialog'))
  for (const text of ['会议', '周会', '会议创建者', 'ann', '会议编号', 'm1'])
    expect(sheet.getByText(text)).toBeTruthy()
  expect(sheet.queryByText(/房间/)).toBeNull()
  await userEvent.keyboard('{Escape}')
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  await userEvent.click(screen.getByLabelText('操作类型'))
  await userEvent.click(await screen.findByRole('option', { name: '会议' }))
  await waitFor(() =>
    expect(requests).toContain('GET /api/audit?page=1&kind=meeting'),
  )
})

test('filters start on the first page', async () => {
  const requests = serve((request) =>
    request.startsWith('GET /api/audit')
      ? request.includes('kind=')
        ? page([])
        : page([entry(21, 'room.create')], 21)
      : read(request, ROOM),
  )
  open('/audit')
  await screen.findByText('新建房间')
  await userEvent.click(screen.getByRole('button', { name: '下一页' }))
  await userEvent.type(screen.getByLabelText('搜索'), ' 203.0 ')
  await waitFor(() =>
    expect(requests).toContain('GET /api/audit?page=1&search=203.0'),
  )
  await userEvent.click(screen.getByLabelText('操作类型'))
  await userEvent.click(await screen.findByRole('option', { name: '登录' }))
  await screen.findByText('没有操作记录')
  expect(requests.at(-1)).toBe(
    'GET /api/audit?page=1&kind=session&search=203.0',
  )
})

test('a row opens every field of the entry', async () => {
  serve((request) =>
    request.startsWith('GET /api/audit')
      ? page([
          entry(7, 'room.reset_key', {
            room_id: 'r1',
            room: '晚间节目',
            room_owner: 'ann',
            user_agent: 'curl/8.17.0',
            request_id: 'q1',
          }),
        ])
      : read(request, ROOM),
  )
  open('/audit')
  await userEvent.click(await screen.findByText('重置推流码'))
  const sheet = within(await screen.findByRole('dialog'))
  for (const text of ['admin（管理员）', 'ann', 'r1', '203.0.113.7', 'q1'])
    expect(sheet.getByText(text)).toBeTruthy()
  expect(sheet.getAllByText('curl/8.17.0')).toHaveLength(2)
  expect(sheet.queryByText('详情')).toBeNull()
  await userEvent.keyboard('{Escape}')
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
})

test('an expired session leads back to the sign-in', async () => {
  serve((request) =>
    request.startsWith('GET /api/audit')
      ? [401, { error: 'signed_out' }]
      : read(request, ROOM),
  )
  open('/audit')
  await screen.findByLabelText('用户名')
  expect(screen.queryByRole('navigation')).toBeNull()
})

test('explains covers and announcements', async () => {
  const at_ms = new Date(2027, 0, 2, 20, 15).getTime()
  serve((request) =>
    request.startsWith('GET /api/audit')
      ? page([
          entry(5, 'room.uncover'),
          entry(4, 'room.cover'),
          entry(3, 'room.unannounce'),
          entry(2, 'room.announce', { detail: { at_ms, text: '新年' } }),
        ])
      : read(request, ROOM),
  )
  open('/audit')
  for (const text of [
    '移除封面',
    '设置封面',
    '取消预告',
    '预告直播',
    '开播时间：2027/1/2 20:15:00，内容：新年',
  ])
    expect(await screen.findByText(text)).toBeTruthy()
})
