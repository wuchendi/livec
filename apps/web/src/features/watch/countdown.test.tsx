import { act, render, screen } from '@testing-library/react'
import { beforeEach, expect, it, vi } from 'vitest'
import type { Room } from '@/features/rooms/api'
import { open, ROOM, read, serve } from '@/test/app'
import { Countdown } from './countdown'

const NOW = new Date(2026, 11, 30, 20).getTime()
const announcement = { at_ms: NOW + 3000, text: '新年特别节目' }

beforeEach(() => {
  vi.useFakeTimers({ now: NOW })
})
/** In steps, because each tick sets the timer of the next only after it is drawn. */
async function pass(ms: number) {
  for (let i = 0; i < ms; i += 50)
    await act(() => vi.advanceTimersByTimeAsync(50))
}

it('counts each second and then says that it starts soon', async () => {
  render(<Countdown announcement={announcement} isPreparing={false} />)
  const timer = screen.getByRole('timer')
  const seen = [timer.textContent]
  // Screen readers follow only the status
  const status = screen.getByRole('status')
  expect(status.contains(timer)).toBe(false)
  expect(timer.getAttribute('aria-live')).toBe('off')
  expect(status.textContent).toBe('距离开播还有')
  for (let i = 0; i < 2; i++) {
    await pass(1050)
    seen.push(timer.textContent)
  }
  expect(seen).toEqual(['00:00:03', '00:00:02', '00:00:01'])
  await pass(1000)
  expect(screen.queryByRole('timer')).toBeNull()
  expect(status.textContent).toBe('开播时间到了，直播即将开始')
  expect(screen.getByText('新年特别节目')).toBeDefined()
})

it.each([
  ['ended', '距离开播还有'],
  ['ready', '主播正在准备，马上开始'],
  ['interrupted', '主播暂时离开，恢复后会自动继续播放'],
] as const)('is on the room page while it is %s', async (status, text) => {
  vi.useRealTimers()
  const room: Room = {
    ...ROOM,
    status,
    announcement: { at_ms: Date.now() + 90_000_000, text: '' },
  }
  serve((request) => read(request, room))
  open('/rooms/r1')
  expect(await screen.findByText(text)).toBeDefined()
  const timer = screen.queryByRole('timer')?.textContent
  if (status === 'interrupted') expect(timer).toBeUndefined()
  else expect(timer).toMatch(/^1 天 0[01]:\d\d:\d\d$/)
})
