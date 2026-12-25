import { screen } from '@testing-library/react'
import { expect, it } from 'vitest'
import { open, ROOM, read, serve } from '@/test/app'

it.each([
  [{ status: null, end_reason: null }, '还没有开播'],
  [{ status: 'ready', end_reason: null }, '主播正在准备，马上开始'],
  [
    { status: 'interrupted', end_reason: null },
    '主播暂时离开，恢复后会自动继续播放',
  ],
  [{ status: 'ended', end_reason: 'stopped' }, '直播已结束'],
  [{ status: 'ended', end_reason: 'never_started' }, '还没有开播'],
] as const)('explains the state %o', async (state, text) => {
  serve((request) => read(request, { ...ROOM, ...state }))
  open('/rooms/r1')
  expect(await screen.findByText(text)).toBeDefined()
  expect(screen.queryByLabelText('直播画面')).toBeNull()
})

it('shows the player during a live broadcast', async () => {
  serve((request) => read(request, { ...ROOM, status: 'live' }))
  open('/rooms/r1')
  expect(await screen.findByLabelText('直播画面')).toBeDefined()
  expect(screen.getByRole('heading', { name: '晚间节目' })).toBeDefined()
})

it('says that a deleted room is gone', async () => {
  serve(() => [404, { error: 'room_not_found' }])
  open('/rooms/r1')
  expect(
    await screen.findByText('房间不存在或已删除', {}, { timeout: 3000 }),
  ).toBeDefined()
})
