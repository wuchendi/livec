import { fireEvent, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it } from 'vitest'
import { open, ROOM, read, serve } from '@/test/app'
import type { BroadcastFigures } from './api'
import { axisTop, outlines } from './course-chart'

const user = userEvent.setup()
const START = new Date(2026, 11, 30, 20, 15).getTime()
const SHOW: BroadcastFigures = {
  id: 'b1',
  started_ms: START,
  duration_ms: 185_000,
  peak: 12,
  watched_ms: 4_800_000,
}

function visit(broadcasts: BroadcastFigures[]) {
  serve((request) => {
    if (request.endsWith('/figures')) return [200, broadcasts]
    if (request.endsWith('/figures/b1'))
      return [200, { ...SHOW, points: [3, 12, null, 5] }]
    return read(request, ROOM)
  })
  open('/studio/r1')
}

it('lists past broadcasts and shows the course of one', async () => {
  visit([SHOW])
  const table = await screen.findByRole('table', { name: '以往的直播' })
  const cells = within(table).getAllByRole('cell')
  expect(cells.map((cell) => cell.textContent)).toEqual([
    expect.stringMatching(/12\/30.*20:15/),
    '3:05',
    '12 人',
    '1 小时 20 分',
  ])
  expect(screen.getByText(/开着直播页面的时间之和/)).toBeDefined()

  await user.click(within(table).getByRole('button', { name: /20:15/ }))
  const chart = await screen.findByRole('img', { name: /最高 12 人，20:16/ })
  expect(screen.getByText(/没有数据，那时服务没有运行/)).toBeDefined()
  chart.getBoundingClientRect = () => ({ left: 0, width: 400 }) as DOMRect
  fireEvent.pointerMove(chart, { clientX: 350 })
  expect(screen.getByText('20:18，5 人')).toBeDefined()
  fireEvent.pointerMove(chart, { clientX: 250 })
  expect(screen.getByText('20:17，没有数据')).toBeDefined()
  fireEvent.pointerLeave(chart)
  expect(screen.getByText('最高 12 人，20:16')).toBeDefined()

  const details = screen.getByText('每分钟的数字').closest('details')!
  details.open = true
  fireEvent(details, new Event('toggle'))
  const rows = within(
    await screen.findByRole('table', { name: '每分钟的最高在线人数' }),
  ).getAllByRole('row')
  expect(rows.slice(1).map((row) => row.textContent)).toEqual([
    '20:153 人',
    '20:1612 人',
    '20:17没有数据',
    '20:185 人',
  ])
})

it('shows older broadcasts on request', async () => {
  visit(Array.from({ length: 12 }, (_, i) => ({ ...SHOW, id: `b${i}` })))
  const starts = () => screen.getAllByRole('button', { name: /20:15/ })
  const more = await screen.findByRole('button', { name: '显示全部 12 场' })
  expect(starts()).toHaveLength(10)
  await user.click(more)
  expect(starts()).toHaveLength(12)
})

it('says when there are no figures yet', async () => {
  visit([])
  expect(await screen.findByText(/每场直播结束后/)).toBeDefined()
})

it.each([
  [0, 2],
  [3, 4],
  [10, 20],
  [11, 20],
  [45, 100],
])('ends the axis for %i people at %i', (peak, top) =>
  expect(axisTop(peak)).toBe(top),
)

it('leaves a gap where nothing was counted', () => {
  expect(outlines([3, 12, null, 5]).map(({ line }) => line)).toEqual([
    'M0 -3V-3H1V-12H2',
    'M3 -5V-5H4',
  ])
  expect(outlines([null])).toEqual([])
})
