import { screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it } from 'vitest'
import { formatDuration } from '@/shared/lib/format'
import { open, ROOM, read, serve } from '@/test/app'
import type { Recording } from './api'

const READY: Recording = {
  id: 'a',
  started_ms: 0,
  duration_ms: 3_725_000,
  url: '/replay/a/1/s/index.m3u8',
}
const PREPARING: Recording = {
  id: 'b',
  started_ms: 0,
  duration_ms: null,
  url: null,
}

const offer = (...recordings: Recording[]) =>
  serve((request) =>
    request.endsWith('/recordings')
      ? [200, recordings]
      : read(request, { ...ROOM, status: 'ended', end_reason: 'stopped' }),
  )

it('lists replays and opens one', async () => {
  offer(PREPARING, READY)
  open('/rooms/r1')
  expect(await screen.findByText('正在生成…')).toBeDefined()
  await userEvent.click(screen.getByRole('link', { name: /1:02:05/ }))
  expect(await screen.findByLabelText('回放画面')).toBeDefined()
  expect(screen.getByRole('heading', { name: '晚间节目 · 回放' })).toBeDefined()
})

it('shows no list without replays', async () => {
  offer()
  open('/rooms/r1')
  await screen.findByText('直播已结束')
  expect(screen.queryByRole('heading', { name: '回放' })).toBeNull()
})

it('says when a replay is gone', async () => {
  offer(READY)
  open('/rooms/r1/replays/x')
  expect(await screen.findByText('回放不存在或已过期')).toBeDefined()
})

it.each([
  [0, '0:00'],
  [59_600, '1:00'],
  [3_600_000, '1:00:00'],
])('formats %i ms as %s', (ms, text) => expect(formatDuration(ms)).toBe(text))
