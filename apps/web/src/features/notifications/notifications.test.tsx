import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, expect, test, vi } from 'vitest'
import { ME, open, ROOM, read, serve } from '@/test/app'
import type { Channel, Delivery } from './api'
import type { Notice } from './events'

const user = userEvent.setup()
const HOOK: Channel = {
  id: 'c1',
  kind: 'webhook',
  target: 'https://example.com/hook',
  has_secret: true,
  events: ['broadcast.live', 'alert.firing'],
  is_active: true,
}
const CHAT: Channel = {
  ...HOOK,
  id: 'c2',
  kind: 'telegram',
  target: '-42',
  is_active: false,
}
const REFUSED: Delivery = {
  kind: 'telegram',
  target: '-7',
  text: '晚间节目',
  event: 'test',
  at_ms: 0,
  duration_ms: 12,
  status_code: 500,
  error: 'refused',
}

let channels: Channel[]
let changes: [string, unknown][]
let delivery: Delivery
let sendNotice: ((notice: Notice) => Promise<void>) | undefined

function visit(path = '/notifications') {
  serve((request, body) => {
    if (request === 'GET /api/notifications/channels') return [200, channels]
    if (request.startsWith('GET /api/notifications/deliveries?page=')) {
      const id = Number(request.split('=')[1])
      return [200, { items: [{ ...REFUSED, id }], total: 21, page_size: 20 }]
    }
    if (request.startsWith('GET')) return read(request, ROOM)
    changes.push([request, body])
    return request.endsWith('/test') ? [200, delivery] : [204]
  })
  const answer = fetch
  vi.stubGlobal('fetch', async (url: string, init: RequestInit = {}) => {
    if (url !== '/api/notifications/events') return answer(url, init)
    const { readable, writable } = new TransformStream<Uint8Array>()
    const writer = writable.getWriter()
    sendNotice = (notice) =>
      act(() =>
        writer.write(
          new TextEncoder().encode(`data: ${JSON.stringify(notice)}\n\n`),
        ),
      )
    return new Response(readable)
  })
  return open(path)
}

/** Stands in for the notifications of the browser. */
function allowNotifications(permission: NotificationPermission) {
  const shown: { title: string; body?: string; onclick?: () => void }[] = []
  class FakeNotification {
    static permission = permission
    static requestPermission = async () => {
      FakeNotification.permission = 'granted'
      return 'granted'
    }
    onclick?: () => void
    body?: string
    close = () => {}
    constructor(
      readonly title: string,
      options: NotificationOptions,
    ) {
      this.body = options.body
      shown.push(this)
    }
  }
  vi.stubGlobal('Notification', FakeNotification)
  return shown
}

beforeEach(() => {
  channels = []
  changes = []
  delivery = { ...REFUSED, status_code: 200, error: null }
  sendNotice = undefined
})

test('admins add a webhook', async () => {
  visit()
  expect(await screen.findByText('还没有通知')).toBeTruthy()
  await user.click(screen.getByRole('button', { name: '新建通知' }))
  await user.type(await screen.findByLabelText('URL'), HOOK.target)
  await user.type(screen.getByLabelText('API Key（选填）'), 'key')
  for (const event of ['直播中断', '直播恢复', '直播结束', '告警恢复'])
    await user.click(screen.getByRole('checkbox', { name: event }))
  await user.click(screen.getByRole('button', { name: '创建' }))
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  expect(changes).toEqual([
    [
      'POST /api/notifications/channels',
      {
        kind: 'webhook',
        target: HOOK.target,
        secret: 'key',
        events: [
          'broadcast.remind',
          'broadcast.live',
          'replay.ready',
          'replay.fail',
          'alert.firing',
          'report.create',
        ],
        is_active: true,
      },
    ],
  ])
})

/** Chooses another kind in the form for a new channel. */
async function choose(kind: string) {
  await user.click(await screen.findByRole('button', { name: '新建通知' }))
  await user.click(await screen.findByRole('combobox'))
  await user.click(await screen.findByRole('option', { name: kind }))
}

test('a Telegram channel needs a token and a chat', async () => {
  visit()
  await choose('Telegram')
  expect(screen.getByLabelText('Bot Token')).toHaveProperty('required', true)
  await user.type(screen.getByLabelText('Bot Token'), '1:token')
  await user.type(screen.getByLabelText('Chat ID'), '-42')
  await user.click(screen.getByRole('button', { name: '创建' }))
  await waitFor(() => expect(changes).toHaveLength(1))
  expect(changes[0]![1]).toMatchObject({
    kind: 'telegram',
    target: '-42',
    secret: '1:token',
  })
})

test('editing keeps the key unless it is deleted or the address changes', async () => {
  channels = [HOOK]
  visit()
  const edit = async (change?: () => Promise<void>) => {
    const name = `编辑 ${HOOK.target}`
    await user.click(await screen.findByRole('button', { name }))
    await screen.findByRole('dialog')
    await change?.()
    await user.click(screen.getByRole('button', { name: '保存' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  }
  await edit()
  await edit(() =>
    user.click(screen.getByRole('checkbox', { name: '删除已保存的 API Key' })),
  )
  await edit(async () => {
    await user.type(screen.getByLabelText('URL'), '2')
    expect(screen.getByText(/URL 改了，请重新填写/)).toBeTruthy()
    await user.type(screen.getByLabelText('API Key（选填）'), 'new')
  })
  const path = 'PATCH /api/notifications/channels/c1'
  const values = { target: HOOK.target, events: HOOK.events }
  expect(changes).toEqual([
    [path, values],
    [path, { ...values, secret: '' }],
    [path, { ...values, target: `${HOOK.target}2`, secret: 'new' }],
  ])
})

test('admins switch, test and delete channels', async () => {
  channels = [HOOK, CHAT]
  visit()
  expect(await screen.findByText('已停用')).toBeTruthy()
  await user.click(screen.getByRole('button', { name: '启用 -42' }))
  const test = screen.getByRole('button', { name: '测试 -42' })
  await user.click(test)
  expect(await screen.findByText('测试通知已送达')).toBeTruthy()
  delivery = { ...REFUSED, status_code: 401, error: 'telegram_token' }
  await user.click(test)
  expect(
    await screen.findByText('测试通知没有送达：Telegram 不认识这个 Bot Token'),
  ).toBeTruthy()

  await user.click(screen.getByRole('button', { name: '删除 -42' }))
  const question = await screen.findByRole('alertdialog')
  await user.click(within(question).getByRole('button', { name: '删除' }))
  const path = '/api/notifications/channels/c2'
  await waitFor(() =>
    expect(changes).toEqual([
      [`PATCH ${path}`, { is_active: true }],
      [`POST ${path}/test`, undefined],
      [`POST ${path}/test`, undefined],
      [`DELETE ${path}`, undefined],
    ]),
  )
})

test('admins see all messages', async () => {
  visit()
  const table = within(await screen.findByRole('table', { name: '消息记录' }))
  for (const text of ['测试', '晚间节目', '-7', '对方没有接受（500）'])
    expect(await table.findByText(text)).toBeTruthy()
  expect(screen.getByText('共 21 条')).toBeTruthy()
  await user.click(table.getByText('晚间节目'))
  const sheet = within(await screen.findByRole('dialog'))
  expect(sheet.getByText('12 毫秒')).toBeTruthy()
  await user.keyboard('{Escape}')
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  await user.click(screen.getByRole('button', { name: '下一页' }))
  expect(await screen.findByText('第 2 / 2 页')).toBeTruthy()
})

test('browsers show events once the user allows it', async () => {
  const shown = allowNotifications('default')
  const router = visit()
  await choose('浏览器')
  expect(sendNotice).toBeUndefined()
  await user.click(screen.getByRole('button', { name: '允许通知' }))
  expect(await screen.findByText(/此浏览器已允许通知/)).toBeTruthy()
  await waitFor(() => expect(sendNotice).toBeTruthy())
  await sendNotice!({
    event: 'broadcast.live',
    at_ms: 1,
    title: '开始直播',
    text: 'room',
    room: { id: 'r1', name: 'room' },
  })
  await waitFor(() => expect(shown).toHaveLength(1))
  expect(shown[0]).toMatchObject({ title: '开始直播', body: 'room' })
  act(() => shown[0]!.onclick!())
  await waitFor(() => expect(router.state.location.pathname).toBe('/rooms/r1'))
  await sendNotice!({
    event: 'report.create',
    at_ms: 2,
    title: '收到举报',
    text: 'room，举报房间：侵权',
    room: { id: 'r1', name: 'room' },
  })
  await waitFor(() => expect(shown).toHaveLength(2))
  act(() => shown[1]!.onclick!())
  await waitFor(() =>
    expect(router.state.location.pathname).toBe('/moderation'),
  )
})

test('a reminder leads streamers to the studio of the room', async () => {
  ME.role = 'streamer'
  const shown = allowNotifications('granted')
  const router = visit('/')
  await waitFor(() => expect(sendNotice).toBeTruthy())
  await sendNotice!({
    event: 'broadcast.remind',
    at_ms: 1,
    title: '直播即将开始',
    text: 'room，还有 10 分钟',
    room: { id: 'r1', name: 'room' },
  })
  await waitFor(() => expect(shown).toHaveLength(1))
  act(() => shown[0]!.onclick!())
  await waitFor(() => expect(router.state.location.pathname).toBe('/studio/r1'))
})

test('viewers follow no events', async () => {
  ME.role = 'viewer'
  allowNotifications('granted')
  visit('/')
  await screen.findByRole('list', { name: '房间' })
  expect(sendNotice).toBeUndefined()
})
