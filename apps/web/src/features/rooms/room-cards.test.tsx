import { fireEvent, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it } from 'vitest'
import { open, ROOM, read, serve } from '@/test/app'
import type { Room } from './api'

const AT = new Date(2027, 0, 2, 20, 15).getTime()
const ROOMS: Room[] = [
  { ...ROOM, id: 'b', name: '乙', status: 'live', online: 7, cover: '/b?v=1' },
  {
    ...ROOM,
    id: 'a',
    name: '甲',
    access: 'password',
    announcement: { at_ms: AT, text: '新年特别节目' },
  },
]

const visit = (rooms: Room[]) => {
  serve((request) =>
    request.startsWith('GET /api/rooms?')
      ? [200, rooms]
      : read(request, rooms[0]!),
  )
  return open('/')
}
const cards = async () =>
  within(await screen.findByRole('list', { name: '房间' })).findAllByRole(
    'link',
  )

it('shows rooms as cards in the order of the service', async () => {
  visit(ROOMS)
  const [first, second] = await cards()
  expect(first!.textContent).toContain('乙')
  expect(first!.textContent).toContain('直播中')
  expect(first!.textContent).toContain('7 人在线')
  expect(first!.querySelector('img')!.getAttribute('src')).toBe('/b?v=1')
  expect(within(first!).queryByRole('img', { name: '预告' })).toBeNull()
  expect(second!.textContent).toContain('甲')
  expect(second!.textContent).toMatch(/1\/2.*20:15新年特别节目/)
  expect(within(second!).getByRole('img', { name: '需要密码' })).toBeDefined()
  expect(second!.querySelector('img')).toBeNull()
})

it('opens a card with the keyboard', async () => {
  const router = visit(ROOMS)
  const [first] = await cards()
  first!.focus()
  await userEvent.keyboard('{Enter}')
  await screen.findByRole('heading', { name: '乙', level: 1 })
  expect(router.state.location.pathname).toBe('/rooms/b')
})

it('hides a picture that cannot be loaded', async () => {
  visit(ROOMS)
  const [first] = await cards()
  fireEvent.error(first!.querySelector('img')!)
  expect(first!.querySelector('img')).toBeNull()
})

it('says that there is no room', async () => {
  visit([])
  expect(await screen.findByText('还没有房间')).toBeDefined()
})
