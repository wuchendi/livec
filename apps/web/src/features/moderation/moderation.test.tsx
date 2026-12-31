import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { toast } from 'sonner'
import { beforeEach, expect, it, test } from 'vitest'
import { ME, open, ROOM, read, SESSION, serve } from '@/test/app'
import type { Report } from './api'

const user = userEvent.setup()
const MESSAGE: Report = {
  id: 3,
  at_ms: 1766650000000,
  kind: 'message',
  room_id: 'r1',
  meeting_id: null,
  room: '晚间节目',
  user_id: 'u2',
  username: 'ann',
  message_id: 7,
  message: 'buy this',
  reporter_id: 'u3',
  reporter: 'bob',
  reason: '广告',
  settled_ms: null,
  settled_by: null,
  outcome: null,
}
const PERSON: Report = {
  ...MESSAGE,
  id: 2,
  kind: 'user',
  message_id: null,
  message: null,
  reason: '骂人',
}
const PLACE: Report = {
  ...PERSON,
  id: 1,
  kind: 'room',
  user_id: null,
  username: null,
  reason: '侵权',
}

let reports: Report[]
let words: string[]
let changes: [string, unknown][]
let refusals: Record<string, [number, string]>

/** Behaves like the service for reports and blocked words. */
const service = () =>
  serve((request, body) => {
    const refusal = refusals[request]
    if (refusal) return [refusal[0], { error: refusal[1] }]
    if (request.startsWith('GET /api/reports?')) {
      const isSettled = request.includes('is_settled=true')
      const all = reports.filter((r) => (r.settled_ms !== null) === isSettled)
      const page = Number(/page=(\d+)/.exec(request)![1])
      const items = all.slice((page - 1) * 20, page * 20)
      return [200, { items, total: all.length, page_size: 20 }]
    }
    if (request === 'GET /api/blocked-words') return [200, { words }]
    if (request.startsWith('GET')) return read(request, ROOM)
    changes.push([request, body])
    const settled = /reports\/(\d+)\/settle/.exec(request)
    if (settled)
      reports = reports.map((report) =>
        report.id === Number(settled[1])
          ? { ...report, settled_ms: 1, settled_by: 'admin', ...(body as {}) }
          : report,
      )
    if (request === 'PUT /api/blocked-words')
      words = (body as { words: string[] }).words
    return [204]
  })

const card = async (reason: string) => {
  const list = await screen.findByRole('list', { name: '举报' })
  const text = await within(list).findByText(reason)
  return within(text.closest('li')!)
}
const buttons = (of: Awaited<ReturnType<typeof card>>) =>
  of.queryAllByRole('button').map((button) => button.textContent)

async function act(reason: string, action: string) {
  await user.click((await card(reason)).getByRole('button', { name: action }))
  const question = await screen.findByRole('alertdialog')
  await user.click(within(question).getByRole('button', { name: action }))
  await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
}

beforeEach(() => {
  toast.dismiss()
  reports = [MESSAGE, PERSON, PLACE]
  words = ['bad', 'worse']
  changes = []
  refusals = {}
})

test('open reports show what they are about and the measures that fit', async () => {
  const requests = service()
  open('/moderation')
  const message = await card('广告')
  for (const text of ['消息', 'ann', 'buy this', 'bob'])
    expect(message.getByText(text)).toBeDefined()
  expect(message.getByText(/^2025/)).toBeDefined()
  expect(
    message.getByRole('link', { name: '晚间节目' }).getAttribute('href'),
  ).toBe('/rooms/r1')
  const settle = ['驳回', '已处理']
  expect(buttons(message)).toEqual(['删除消息', '禁言', '封禁', ...settle])
  expect(buttons(await card('骂人'))).toEqual(['禁言', '封禁', ...settle])
  expect(buttons(await card('侵权'))).toEqual(['结束直播', ...settle])
  expect(requests).toContain('GET /api/reports?page=1&is_settled=false')
})

test('reports from meetings are told apart, lead nowhere and are settled the same way', async () => {
  const meeting = { room_id: null, meeting_id: 'm1', room: '周会' }
  reports = [
    { ...MESSAGE, ...meeting },
    { ...PERSON, ...meeting },
    { ...PLACE, ...meeting, kind: 'meeting' },
    { ...PERSON, id: 4, reason: '刷屏' },
  ]
  service()
  open('/moderation')
  const message = await card('广告')
  for (const text of ['消息', '会议', '周会', 'buy this'])
    expect(message.getByText(text)).toBeDefined()
  expect((await card('刷屏')).getByText('房间')).toBeDefined()
  expect((await card('侵权')).getAllByText('会议')).toHaveLength(1)
  for (const reason of ['广告', '骂人', '侵权'])
    expect((await card(reason)).queryByRole('link')).toBeNull()
  // The service lets only people in the meeting change its chat
  const settle = ['驳回', '已处理']
  expect(buttons(message)).toEqual(['封禁', ...settle])
  expect(buttons(await card('骂人'))).toEqual(['封禁', ...settle])
  expect(buttons(await card('侵权'))).toEqual(settle)
  await user.click(message.getByRole('button', { name: '已处理' }))
  await waitFor(() => expect(screen.queryByText('广告')).toBeNull())
  await user.click((await card('侵权')).getByRole('button', { name: '驳回' }))
  await waitFor(() => expect(screen.queryByText('侵权')).toBeNull())
  expect(changes).toEqual([
    ['POST /api/reports/3/settle', { outcome: 'acted' }],
    ['POST /api/reports/1/settle', { outcome: 'dismissed' }],
  ])
}, 20_000)

test('no measures against deleted users or oneself', async () => {
  reports = [
    { ...PERSON, user_id: null },
    { ...MESSAGE, user_id: ME.id },
  ]
  service()
  open('/moderation')
  expect(buttons(await card('骂人'))).toEqual(['驳回', '已处理'])
  expect(buttons(await card('广告'))).toEqual(['删除消息', '驳回', '已处理'])
})

test('measures call the service after a question and leave the report open', async () => {
  service()
  open('/moderation')
  await act('广告', '删除消息')
  expect(await screen.findByText('消息已删除')).toBeDefined()
  await act('广告', '禁言')
  await act('骂人', '封禁')
  await act('侵权', '结束直播')
  await waitFor(() =>
    expect(changes.map(([request]) => request)).toEqual([
      'DELETE /api/rooms/r1/messages/7',
      'PUT /api/rooms/r1/mutes/u2',
      'PUT /api/users/u2/ban',
      'DELETE /api/rooms/r1/broadcast',
    ]),
  )
  expect(screen.getByText('广告')).toBeDefined()
}, 20_000)

test('a report can be settled although its object is gone', async () => {
  refusals = {
    'DELETE /api/rooms/r1/messages/7': [409, 'message_gone'],
    'DELETE /api/rooms/r1/broadcast': [404, 'room_not_found'],
  }
  service()
  open('/moderation')
  await act('广告', '删除消息')
  expect(await screen.findByText('这条消息已经删除了')).toBeDefined()
  await act('侵权', '结束直播')
  expect(await screen.findByText('房间不存在或已删除')).toBeDefined()
  await user.click((await card('广告')).getByRole('button', { name: '已处理' }))
  await waitFor(() => expect(screen.queryByText('广告')).toBeNull())
  await user.click((await card('侵权')).getByRole('button', { name: '驳回' }))
  await waitFor(() => expect(screen.queryByText('侵权')).toBeNull())
  expect(changes).toEqual([
    ['POST /api/reports/3/settle', { outcome: 'acted' }],
    ['POST /api/reports/1/settle', { outcome: 'dismissed' }],
  ])
}, 20_000)

test('settled reports show their outcome on request', async () => {
  const settled = { settled_ms: 1766660000000, settled_by: 'eve' }
  reports = [
    { ...MESSAGE, ...settled, outcome: 'dismissed' },
    { ...PERSON, ...settled, outcome: 'acted' },
  ]
  service()
  open('/moderation')
  expect(await screen.findByText('没有待处理的举报')).toBeDefined()
  await user.click(screen.getByRole('combobox', { name: '举报状态' }))
  await user.click(await screen.findByRole('option', { name: '处理记录' }))
  const dismissed = await card('广告')
  expect(dismissed.getByText(/^已驳回（eve，2025/)).toBeDefined()
  expect(buttons(dismissed)).toEqual([])
  expect((await card('骂人')).getByText(/^已处理（eve/)).toBeDefined()
})

test('settling the last report of a page leads to the page before', async () => {
  reports = Array.from({ length: 21 }, (_, i) => ({
    ...PLACE,
    id: 21 - i,
    reason: `原因 ${i + 1}`,
  }))
  service()
  open('/moderation')
  await card('原因 1')
  await user.click(screen.getByRole('button', { name: '下一页' }))
  await user.click(
    (await card('原因 21')).getByRole('button', { name: '驳回' }),
  )
  expect(await screen.findByText('原因 20')).toBeDefined()
}, 20_000)

test('blocked words are saved as a whole', async () => {
  service()
  open('/moderation')
  const field = await screen.findByLabelText<HTMLTextAreaElement>('屏蔽词')
  await waitFor(() => expect(field.value).toBe('bad\nworse'))
  expect(screen.getByText('共 2 个词')).toBeDefined()
  expect(screen.getByText(/不区分大小写、全角半角和空格/)).toBeDefined()
  expect(screen.getByText(/较长的词/)).toBeDefined()
  await user.type(field, '\n\n worst ')
  expect(screen.getByText('共 3 个词')).toBeDefined()
  await user.click(screen.getByRole('button', { name: '保存' }))
  expect(await screen.findByText('屏蔽词已保存')).toBeDefined()
  expect(changes).toEqual([
    ['PUT /api/blocked-words', { words: ['bad', 'worse', 'worst'] }],
  ])
  await waitFor(() => expect(field.value).toBe('bad\nworse\nworst'))
})

test('refused words stay in the field', async () => {
  refusals = { 'PUT /api/blocked-words': [422, 'invalid_words'] }
  service()
  open('/moderation')
  const field = await screen.findByLabelText<HTMLTextAreaElement>('屏蔽词')
  await waitFor(() => expect(field.value).toBe('bad\nworse'))
  await user.type(field, '\nBAD')
  await user.click(screen.getByRole('button', { name: '保存' }))
  expect(await screen.findByText(/屏蔽词不能重复/)).toBeDefined()
  expect(field.value).toBe('bad\nworse\nBAD')
})

test('words that did not load cannot be overwritten', async () => {
  refusals = { 'GET /api/blocked-words': [403, 'forbidden'] }
  service()
  open('/moderation')
  expect(await screen.findByText('屏蔽词加载失败')).toBeDefined()
  expect(screen.queryByLabelText('屏蔽词')).toBeNull()
})

const viewed = { ...ROOM, can_manage: false, owner: null }

async function reportRoom(reason: string) {
  await user.click(await screen.findByRole('button', { name: '举报房间' }))
  await user.type(await screen.findByLabelText('举报原因'), reason)
  await user.click(screen.getByRole('button', { name: '提交举报' }))
}

test('viewers report a room', async () => {
  ME.role = 'viewer'
  serve((request, body) => {
    if (request.startsWith('GET')) return read(request, viewed)
    changes.push([request, body])
    return [204]
  })
  open('/rooms/r1')
  await reportRoom(' 侵权 ')
  expect(await screen.findByText('举报已提交，管理员会处理')).toBeDefined()
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  expect(changes).toEqual([['POST /api/rooms/r1/reports', { reason: '侵权' }]])
})

test('a refused report keeps the reason', async () => {
  serve((request) =>
    request.startsWith('GET')
      ? read(request, viewed)
      : [429, { error: 'too_many_reports' }],
  )
  open('/rooms/r1')
  await reportRoom('侵权')
  expect(await screen.findByText('举报太频繁了，请稍后再试')).toBeDefined()
  expect(screen.getByLabelText('举报原因')).toHaveProperty('value', '侵权')
})

it.each([
  ['guests', false, viewed],
  ['the owner', true, { ...ROOM, owner: ME.username }],
])('offers no report of the room to %s', async (_, isSignedIn, room) => {
  SESSION.isOpen = isSignedIn
  serve((request) => read(request, room))
  open('/rooms/r1')
  await screen.findByRole('heading', { name: '晚间节目' })
  expect(screen.queryByRole('button', { name: '举报房间' })).toBeNull()
})
