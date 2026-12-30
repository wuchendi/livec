import { fireEvent, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, vi } from 'vitest'
import type { Connect } from '@/features/player/keep-playing'
import type { Room } from '@/features/rooms/api'
import { open, ROOM, read, serve } from '@/test/app'

// Every connection plays over WHEP
vi.mock('@/features/player/connections', () => {
  const whep: Connect = async () => ({
    show: () => {},
    position: () => performance.now(),
  })
  return {
    supportedKinds: () => ['whep'],
    connections: { whep },
  }
})

const LIVE: Room = { ...ROOM, status: 'live' }
const START_480 = 'POST /api/rooms/r1/playback/480'
const ADDRESSES = { whep: '/low', flv: '/low', hls: '/low' }

const menu = () =>
  screen.findByRole('button', { name: /^清晰度：/ }, { timeout: 8000 })
/** Opens the menu with the keyboard and gives its entries. */
async function openMenu() {
  ;(await menu()).focus()
  await userEvent.keyboard('{Enter}')
  const items = await screen.findAllByRole('menuitemradio')
  return items.map((item) => item.textContent)
}
const choose = async (name: string) => {
  await openMenu()
  await userEvent.click(screen.getByRole('menuitemradio', { name }))
}
const shows = (text: string) =>
  vi.waitFor(async () => expect((await menu()).textContent).toBe(text), 5000)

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

it('turns on the sound and keeps it after an interruption', async () => {
  let room: Room = { ...ROOM, status: 'live', online: 7 }
  serve((request) => read(request, room))
  open('/rooms/r1')
  const player = () =>
    screen.findByLabelText<HTMLVideoElement>('直播画面', {}, { timeout: 8000 })
  const video = await player()
  expect(screen.getByText('7 人在线')).toBeDefined()
  expect(video.muted).toBe(true)
  fireEvent.playing(video)
  fireEvent.click(await screen.findByRole('button', { name: '打开声音' }))
  fireEvent.volumeChange(video)
  expect(video.muted).toBe(false)
  expect(screen.queryByRole('button', { name: '打开声音' })).toBeNull()
  room = { ...room, status: 'interrupted' }
  await screen.findByText(/主播暂时离开，/, {}, { timeout: 8000 })
  room = { ...room, status: 'live' }
  expect((await player()).muted).toBe(false)
}, 20_000)

it('shows the description with its line breaks', async () => {
  serve((request) => read(request, { ...ROOM, description: '每周五\n八点' }))
  open('/rooms/r1')
  const section = await screen.findByRole('region', { name: '简介' })
  expect(section.textContent).toBe('每周五\n八点')
})

it('offers the qualities of the room only', async () => {
  serve((request) => read(request, LIVE, [480]))
  open('/rooms/r1')
  expect(await openMenu()).toEqual(['自动', '原画', '480p'])
  await shows('自动（原画）')
})

it('hides the menu without lower qualities', async () => {
  serve((request) => read(request, LIVE))
  open('/rooms/r1')
  await screen.findByLabelText('直播画面')
  expect(screen.queryByRole('button', { name: /^清晰度：/ })).toBeNull()
})

it('keeps the chosen quality after an interruption', async () => {
  let room = LIVE
  const requests = serve((request) =>
    request === START_480 ? [200, ADDRESSES] : read(request, room, [480]),
  )
  open('/rooms/r1')
  await choose('480p')
  await shows('480p')
  room = { ...room, status: 'interrupted' }
  await screen.findByText(/主播暂时离开，/, {}, { timeout: 8000 })
  room = LIVE
  await shows('480p')
  expect(requests.filter((request) => request === START_480)).toHaveLength(2)
}, 20_000)

it('returns to the original when a quality is refused', async () => {
  const requests = serve((request) =>
    request === START_480
      ? [503, { error: 'quality_busy' }]
      : read(request, LIVE, [480]),
  )
  open('/rooms/r1')
  await choose('480p')
  expect(
    await screen.findByText(
      '看其他清晰度的直播间太多了，现在只能看原画',
      {},
      { timeout: 5000 },
    ),
  ).toBeDefined()
  await shows('原画')
  await new Promise((resolve) => setTimeout(resolve, 1000))
  expect(requests.filter((request) => request === START_480)).toHaveLength(1)
}, 20_000)
