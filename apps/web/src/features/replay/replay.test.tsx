import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { StrictMode } from 'react'
import { expect, it, vi } from 'vitest'
import { connections } from '@/features/player/connections'
import { formatDuration } from '@/shared/lib/format'
import { open, ROOM, read, serve } from '@/test/app'
import type { Recording } from './api'
import { ReplayPlayer } from './watch-replay'

const READY: Recording = {
  id: 'a',
  started_ms: 0,
  duration_ms: 3_725_000,
  url: '/replay/a/1/s/index.m3u8',
  clips: [],
}
const PREPARING: Recording = {
  id: 'b',
  started_ms: 0,
  duration_ms: null,
  url: null,
  clips: [],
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

it('uses one player at a time and starts it', async () => {
  offer(READY)
  const show = vi.fn()
  const connect = vi.spyOn(connections, 'hls').mockResolvedValue({ show })
  // The attribute alone does not start a replay whose picture comes later than its sound
  const play = vi.spyOn(HTMLMediaElement.prototype, 'play')
  play.mockResolvedValue()
  const view = render(
    <StrictMode>
      <ReplayPlayer
        url="/replay/a"
        video={{ current: null }}
        onFail={() => {}}
      />
    </StrictMode>,
  )
  await waitFor(() => expect(play).toHaveBeenCalledOnce())
  expect(connect).toHaveBeenCalledOnce()
  expect(show).toHaveBeenCalledOnce()
  const signal = connect.mock.calls[0]![1]
  expect(signal.aborted).toBe(false)
  view.unmount()
  expect(signal.aborted).toBe(true)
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
