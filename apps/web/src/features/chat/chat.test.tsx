import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import type { Room } from '@/features/rooms/api'
import { ME, open, ROOM, read, serve } from '@/test/app'
import type { ChatEvent } from './event'

const user = userEvent.setup()
const HI = {
  id: 1,
  kind: 'message' as const,
  user_id: 'u2',
  username: 'ann',
  text: 'hi',
  at_ms: 0,
}
let connections: {
  send: (event: ChatEvent) => Promise<void>
  close: () => void
}[]
let changes: [string, unknown][]
let muted: { id: string; username: string }[]
let refusal: string | undefined
/** Answers for the next connections, instead of streams. */
let refusedConnections: number[]

/** Serves the page of a room without a broadcast, with streams that the test controls. */
function visit(path = '/rooms/r1', change: Partial<Room> = {}) {
  const requests = serve((request, body) => {
    const [method] = request.split(' ')
    if (request.endsWith('/mutes')) return [200, muted]
    if (method === 'GET') return read(request, { ...ROOM, ...change })
    changes.push([request, body])
    return refusal ? [409, { error: refusal }] : [204]
  })
  const answer = fetch
  vi.stubGlobal('fetch', async (url: string, init: RequestInit = {}) => {
    if (init.method || !url.endsWith('/messages')) return answer(url, init)
    const status = refusedConnections.shift()
    if (status) return new Response(null, { status })
    const { readable, writable } = new TransformStream<Uint8Array>()
    const writer = writable.getWriter()
    connections.push({
      send: (event) =>
        act(async () => {
          const bytes = new TextEncoder().encode(
            `:\n\ndata: ${JSON.stringify(event)}\n\n`,
          )
          // Events can arrive in pieces
          await writer.write(bytes.slice(0, 20))
          await writer.write(bytes.slice(20))
        }),
      close: () => void writer.close(),
    })
    return new Response(readable)
  })
  open(path)
  return requests
}

const connected = (count = 1) =>
  waitFor(() => expect(connections).toHaveLength(count), { timeout: 4000 })

beforeEach(() => {
  connections = []
  changes = []
  muted = []
  refusal = undefined
  refusedConnections = []
})
afterEach(() => vi.restoreAllMocks())

test('shows messages as they come and go', async () => {
  ME.role = 'viewer'
  visit()
  await connected()
  await connections[0]!.send({ type: 'history', messages: [HI] })
  await screen.findByText('hi')
  const next = { ...HI, id: 2, text: 'again' }
  await connections[0]!.send({ type: 'message', message: next })
  await connections[0]!.send({ type: 'message', message: next })
  expect(await screen.findAllByText('again')).toHaveLength(1)
  await connections[0]!.send({ type: 'delete', id: 1 })
  await waitFor(() => expect(screen.queryByText('hi')).toBeNull())
})

test('marks broadcasts and days', async () => {
  visit()
  await connected()
  const day = new Date(2026, 2, 5, 20, 5).getTime()
  const mark = (id: number, kind: 'live' | 'ended', at_ms: number) => ({
    ...HI,
    id,
    kind,
    user_id: null,
    username: '',
    text: '',
    at_ms,
  })
  await connections[0]!.send({
    type: 'history',
    messages: [
      { ...HI, at_ms: day },
      mark(2, 'live', day + 60_000),
      mark(3, 'ended', day + 86_400_000),
    ],
  })
  await screen.findByText('直播开始 20:06')
  const chat = within(screen.getByRole('region', { name: '聊天' }))
  expect(chat.getAllByRole('listitem').map((li) => li.textContent)).toEqual([
    '3月5日',
    'ann：hi',
    '直播开始 20:06',
    '3月6日',
    '直播结束 20:05',
  ])
  expect(chat.queryAllByLabelText(/管理/)).toHaveLength(1)
})

test('a lost connection is replaced and catches up', async () => {
  vi.spyOn(Math, 'random').mockReturnValue(0)
  visit()
  await connected()
  await connections[0]!.send({ type: 'history', messages: [HI] })
  connections[0]!.close()
  await connected(2)
  expect(screen.getByText('hi')).toBeTruthy()
  const missed = { ...HI, id: 5, text: 'missed' }
  await connections[1]!.send({ type: 'history', messages: [missed] })
  await screen.findByText('missed')
  expect(screen.queryByText('hi')).toBeNull()
})

test('connects again after access was lost for a moment', async () => {
  vi.spyOn(Math, 'random').mockReturnValue(0)
  visit('/rooms/r1', { can_manage: false })
  await connected()
  await connections[0]!.send({ type: 'history', messages: [HI] })
  refusedConnections = [403, 403]
  connections[0]!.close()
  await connected(2)
  const missed = { ...HI, id: 5, text: 'missed' }
  await connections[1]!.send({ type: 'history', messages: [missed] })
  await screen.findByText('missed')
  expect(screen.queryByText('正在重新连接…')).toBeNull()
})

test('sends a message and keeps a refused one', async () => {
  visit()
  const field = await screen.findByLabelText('消息')
  await user.type(field, ' hello {Enter}')
  await waitFor(() => expect(field).toHaveProperty('value', ''))
  expect(changes).toEqual([['POST /api/rooms/r1/messages', { text: 'hello' }]])
  refusal = 'muted'
  await user.type(field, 'more{Enter}')
  await screen.findByText('你在这个房间被禁言了')
  expect(field).toHaveProperty('value', 'more')
  refusal = 'blocked_word'
  await user.type(field, '{Enter}')
  await screen.findByText('内容包含屏蔽词，请修改后再试')
  expect(field).toHaveProperty('value', 'more')
})

test('streamers delete messages and mute people', async () => {
  muted = [{ id: 'u3', username: 'bob' }]
  visit('/studio/r1')
  await connected()
  await connections[0]!.send({ type: 'history', messages: [HI] })
  const choose = async (item: string) => {
    await user.click(await screen.findByLabelText('管理 ann 的消息'))
    await user.click(await screen.findByRole('menuitem', { name: item }))
  }
  await choose('删除消息')
  await choose('禁言 ann')
  await user.click(await screen.findByLabelText('解除禁言 bob'))
  await waitFor(() =>
    expect(changes.map(([request]) => request)).toEqual([
      'DELETE /api/rooms/r1/messages/1',
      'PUT /api/rooms/r1/mutes/u2',
      'DELETE /api/rooms/r1/mutes/u3',
    ]),
  )
})

test('viewers take back only their own messages', async () => {
  visit('/rooms/r1', { can_manage: false })
  await connected()
  const own = { ...HI, id: 2, user_id: ME.id, username: 'me', text: 'oops' }
  await connections[0]!.send({ type: 'history', messages: [HI, own] })
  await user.click(await screen.findByLabelText('管理 me 的消息'))
  await user.click(await screen.findByRole('menuitem', { name: '撤回消息' }))
  await waitFor(() =>
    expect(changes).toEqual([['DELETE /api/rooms/r1/messages/2', undefined]]),
  )
  await user.click(screen.getByLabelText('管理 ann 的消息'))
  await screen.findByRole('menuitem', { name: '举报消息' })
  expect(screen.queryByRole('menuitem', { name: /删除|撤回|禁言/ })).toBeNull()
})

test('viewers report messages of others and their authors', async () => {
  const requests = visit('/rooms/r1', { can_manage: false })
  await connected()
  const own = { ...HI, id: 2, user_id: ME.id, username: 'me', text: 'own' }
  const orphan = { ...HI, id: 3, user_id: null, username: 'eve', text: 'old' }
  await connections[0]!.send({ type: 'history', messages: [HI, own, orphan] })
  const items = async (author: string) => {
    await user.click(await screen.findByLabelText(`管理 ${author} 的消息`))
    const menu = await screen.findAllByRole('menuitem')
    return menu.map((item) => item.textContent)
  }
  const close = async () => {
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menuitem')).toBeNull())
  }
  expect(await items('me')).toEqual(['撤回消息'])
  await close()
  expect(await items('eve')).toEqual(['举报消息'])
  await close()
  const report = async (item: string, reason: string) => {
    expect(await items('ann')).toEqual(['举报消息', '举报 ann'])
    await user.click(screen.getByRole('menuitem', { name: item }))
    await user.type(await screen.findByLabelText('举报原因'), reason)
  }
  const submit = async () => {
    await user.click(screen.getByRole('button', { name: '提交举报' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  }
  await report('举报 ann', '骂人')
  await submit()
  await report('举报消息', '广告')
  // The form outlives the message
  await connections[0]!.send({ type: 'delete', id: 1 })
  await submit()
  expect(changes).toEqual([
    ['POST /api/rooms/r1/reports', { user: 'u2', reason: '骂人' }],
    ['POST /api/rooms/r1/reports', { message: 1, reason: '广告' }],
  ])
  expect(await screen.findAllByText('举报已提交，管理员会处理')).toBeTruthy()
  expect(requests).not.toContain('GET /api/rooms/r1/mutes')
}, 20_000)

test('the host chooses a pause between messages', async () => {
  visit('/studio/r1', { chat_pause_seconds: 30 })
  await user.click(
    await screen.findByRole('button', { name: '慢速模式：30 秒' }),
  )
  await user.click(await screen.findByRole('menuitemradio', { name: '1 分钟' }))
  await waitFor(() =>
    expect(changes).toEqual([
      ['PATCH /api/rooms/r1', { chat_pause_seconds: 60 }],
    ]),
  )
  // Left open, it would cover the buttons of the messages
  await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
})

test('viewers learn about the pause', async () => {
  visit('/rooms/r1', { can_manage: false, chat_pause_seconds: 30 })
  await screen.findByText('慢速模式：每 30 秒可发一条')
  refusal = 'chat_pause'
  await user.type(await screen.findByLabelText('消息'), 'hi{Enter}')
  await screen.findByText('房间开了慢速模式，请过一会儿再发')
})
