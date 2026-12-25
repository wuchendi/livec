import { screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, test } from 'vitest'
import { useSession } from '@/shared/lib/session'
import { open, ROOM, read, serve } from '@/test/app'

const entry = (id: number, action: string, detail: object | null = null) => ({
  id,
  at_ms: 1766650000000,
  actor: 'admin',
  action,
  room: action === 'session.create' ? null : '晚间节目',
  detail,
})

test('lists what operators did, page by page', async () => {
  const requests = serve((request) => {
    if (request === 'GET /api/audit?page=1')
      return [
        200,
        {
          items: [
            entry(24, 'guest.dismiss', { guest: '小红', status: 'rejected' }),
            entry(23, 'guest.dismiss', { guest: '小刚', status: 'removed' }),
            entry(22, 'room.update', { name: null, mode: 'cohost' }),
          ],
          total: 21,
        },
      ]
    if (request === 'GET /api/audit?page=2')
      return [200, { items: [entry(1, 'session.create')], total: 21 }]
    return read(request, ROOM)
  })
  open('/audit')
  await screen.findByText('拒绝上台')
  expect(screen.getByText('请嘉宾下台')).toBeTruthy()
  expect(screen.getByText('嘉宾：小红')).toBeTruthy()
  expect(screen.getByText('模式：连麦直播')).toBeTruthy()
  await userEvent.click(screen.getByRole('button', { name: '下一页' }))
  await screen.findByRole('cell', { name: '登录' })
  expect(requests).toContain('GET /api/audit?page=2')
})

test('an expired session leads back to the sign-in', async () => {
  useSession.setState({ token: 'old' })
  serve((request) =>
    request.startsWith('GET /api/audit')
      ? [401, { error: 'sign in first' }]
      : read(request, ROOM),
  )
  open('/audit')
  await screen.findByLabelText('用户名')
  expect(useSession.getState().token).toBe('')
})
