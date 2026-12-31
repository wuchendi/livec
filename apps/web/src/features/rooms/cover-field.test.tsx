import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, expect, it, vi } from 'vitest'
import { toJpeg } from '@/shared/lib/picture'
import { open, ROOM, read, serve } from '@/test/app'
import type { Room } from './api'

vi.mock('@/shared/lib/picture', () => ({ toJpeg: vi.fn() }))

const user = userEvent.setup()
const FILE = new File(['x'], 'a.png', { type: 'image/png' })
const JPEG = new Blob(['j'], { type: 'image/jpeg' })
let room: Room
let changes: [string, unknown][]
let refusal: [number, unknown?] | undefined

beforeEach(async () => {
  room = ROOM
  changes = []
  refusal = undefined
  vi.mocked(toJpeg).mockReset().mockResolvedValue(JPEG)
  serve((request, body) => {
    if (request.startsWith('GET')) return read(request, room)
    changes.push([request, body])
    if (refusal) return refusal
    const isSet = request.startsWith('PUT')
    room = { ...ROOM, has_cover: isSet, cover: isSet ? '/cover?v=1' : null }
    return [204]
  })
  open('/studio')
  await user.click(await screen.findByRole('button', { name: '编辑 晚间节目' }))
})
const choose = async () =>
  user.upload(await screen.findByLabelText('封面图片'), FILE)

it('sets, shows and removes a cover', async () => {
  await choose()
  const cover = await screen.findByRole('img', { name: '现在的封面' })
  expect(cover.getAttribute('src')).toBe('/cover?v=1')
  expect(toJpeg).toHaveBeenCalledWith(FILE, 1280, 720)
  expect(changes).toEqual([['PUT /api/rooms/r1/cover', JPEG]])
  await user.click(screen.getByRole('button', { name: '移除封面' }))
  await waitFor(() =>
    expect(screen.queryByRole('img', { name: '现在的封面' })).toBeNull(),
  )
  expect(changes.at(-1)![0]).toBe('DELETE /api/rooms/r1/cover')
  expect(screen.queryByRole('button', { name: '移除封面' })).toBeNull()
})

it('says that a file is no picture', async () => {
  vi.mocked(toJpeg).mockRejectedValue(new Error('打不开这个文件'))
  await choose()
  expect((await screen.findByRole('alert')).textContent).toBe('打不开这个文件')
  expect(changes).toEqual([])
})

it.each([
  [413, undefined, '文件太大了，请换一个小一点的'],
  [422, { error: 'invalid_picture' }, '这个文件不能用作封面，请换一张图片'],
] as const)(
  'explains why the service answers %i',
  async (status, body, text) => {
    refusal = [status, body]
    await choose()
    expect(await screen.findByText(text)).toBeDefined()
    expect(screen.getByRole('button', { name: '选择封面' })).toBeDefined()
  },
)
