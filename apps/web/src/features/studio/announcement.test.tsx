import { fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, expect, it, vi } from 'vitest'
import type { Room } from '@/features/rooms/api'
import { open, ROOM, read, serve } from '@/test/app'

const user = userEvent.setup()
const PATH = '/api/rooms/r1/announcement'
const AT = new Date(2027, 0, 2, 20, 15).getTime()
let room: Room
let changes: [string, unknown][]
let isRefused: boolean

beforeEach(() => {
  room = ROOM
  changes = []
  isRefused = false
  serve((request, body) => {
    if (request.startsWith('GET')) return read(request, room)
    changes.push([request, body])
    if (isRefused) return [422, { error: 'invalid_time' }]
    room = {
      ...ROOM,
      announcement: request.startsWith('PUT')
        ? (body as Room['announcement'])
        : null,
    }
    return [204]
  })
})

it('announces in local time, changes and removes', async () => {
  open('/studio/r1')
  await user.click(await screen.findByRole('button', { name: '预告直播' }))
  fireEvent.change(await screen.findByLabelText('开播时间'), {
    target: { value: '2027-01-02T20:15' },
  })
  await user.type(screen.getByLabelText('内容（选填）'), ' 新年 ')
  await user.click(screen.getByRole('button', { name: '保存' }))
  expect(await screen.findByText('新年')).toBeDefined()
  expect(changes).toEqual([[`PUT ${PATH}`, { at_ms: AT, text: '新年' }]])
  expect(screen.getByText(/1\/2.*20:15/)).toBeDefined()

  await user.click(screen.getByRole('button', { name: '修改预告' }))
  const at = await screen.findByLabelText<HTMLInputElement>('开播时间')
  expect(at.value).toBe('2027-01-02T20:15')
  await user.click(screen.getByRole('button', { name: '保存' }))
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  expect(changes[1]).toEqual(changes[0])

  await user.click(screen.getByRole('button', { name: '取消预告' }))
  expect(await screen.findByRole('button', { name: '预告直播' })).toBeDefined()
  expect(changes[2]![0]).toBe(`DELETE ${PATH}`)
})

it('explains a time that the service refuses', async () => {
  isRefused = true
  open('/studio/r1')
  await user.click(await screen.findByRole('button', { name: '预告直播' }))
  fireEvent.change(await screen.findByLabelText('开播时间'), {
    target: { value: '2020-01-02T20:15' },
  })
  await user.click(screen.getByRole('button', { name: '保存' }))
  expect(await screen.findByText(/现在之后、一年之内/)).toBeDefined()
  expect(screen.getByRole('dialog')).toBeDefined()
})

it('tells what happens then and asks for notifications', async () => {
  class FakeNotification {
    static permission = 'default'
    static requestPermission = vi.fn(async () => {
      FakeNotification.permission = 'granted'
    })
  }
  vi.stubGlobal('Notification', FakeNotification)
  open('/studio/r1')
  expect(await screen.findByText(/不会自动开播/)).toBeDefined()
  expect(screen.getByText(/10 分钟.*任意一个页面/)).toBeDefined()
  await user.click(screen.getByRole('button', { name: '允许通知' }))
  expect(await screen.findByText(/已允许通知/)).toBeDefined()
  expect(FakeNotification.requestPermission).toHaveBeenCalledOnce()
})
