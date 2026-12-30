import { act, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { ME, open, ROOM, read, SESSION, serve } from '@/test/app'

vi.mock('@fingerprintjs/fingerprintjs', () => ({
  default: { load: async () => ({ get: async () => ({ visitorId: 'f1' }) }) },
}))

const user = userEvent.setup()
const GUEST_ROOM = {
  ...ROOM,
  mode: 'cohost' as const,
  status: 'live' as const,
  can_manage: false,
  owner: null,
}

beforeEach(() => {
  SESSION.isOpen = false
})
afterEach(() => {
  SESSION.isOpen = true
})

it('shows guests only the broadcast', async () => {
  const requests = serve((request) => read(request, GUEST_ROOM))
  open('/rooms/r1')
  expect(await screen.findByLabelText('直播画面')).toBeDefined()
  expect(screen.getByRole('heading', { name: '晚间节目' })).toBeDefined()
  await waitFor(() =>
    expect(requests).toContain('GET /api/rooms/r1/messages?visitor=f1'),
  )
  expect(screen.queryByRole('navigation')).toBeNull()
  expect(screen.queryByLabelText('消息')).toBeNull()
  expect(screen.queryByRole('button', { name: /举报|管理/ })).toBeNull()
  expect(requests.filter((r) => /rooms\?|recordings|stage/.test(r))).toEqual([])
})

it('leads guests back to the broadcast after signing in', async () => {
  serve((request) => {
    if (request !== 'POST /api/session') return read(request, GUEST_ROOM)
    SESSION.isOpen = true
    return [201, ME]
  })
  const router = open('/rooms/r1')
  const location = () => router.state.location
  await user.click(await screen.findByRole('link', { name: '登录后发言' }))
  await screen.findByLabelText('用户名')
  expect(location().pathname).toBe('/login')
  await user.click(screen.getByRole('link', { name: '返回直播' }))
  await user.click(await screen.findByRole('link', { name: '登录' }))
  await user.type(await screen.findByLabelText('用户名'), 'admin')
  await user.type(screen.getByLabelText('密码'), 'pass')
  await user.click(screen.getByRole('button', { name: '登录' }))
  expect(await screen.findByLabelText('消息')).toBeDefined()
  expect(location().href).toBe('/rooms/r1')
  expect(screen.getByRole('heading', { name: '晚间节目' })).toBeDefined()
})

it('lets guests change the theme, also while signing in', async () => {
  serve((request) => read(request, GUEST_ROOM))
  const router = open('/rooms/r1')
  await user.click(
    await screen.findByRole('button', { name: '外观：跟随系统' }),
  )
  await user.click(await screen.findByRole('button', { name: '外观：浅色' }))
  await waitFor(() =>
    expect(document.documentElement.classList.contains('dark')).toBe(true),
  )
  await act(() => router.navigate({ to: '/login' }))
  await user.click(await screen.findByRole('button', { name: '外观：深色' }))
})

it.each(['//evil.test/', '/\\evil.test/', 'https://evil.test/', '/login'])(
  'does not lead to %s after signing in',
  async (from) => {
    SESSION.isOpen = true
    serve((request) => read(request, ROOM))
    const router = open(`/login?from=${encodeURIComponent(from)}`)
    await screen.findByRole('table', { name: '房间' })
    expect(router.state.location.href).toBe('/')
  },
)

it.each(['/', '/rooms/r1/replays/b1', '/studio'])(
  'asks guests to sign in at %s',
  async (path) => {
    const requests = serve((request) => read(request, GUEST_ROOM))
    const router = open(path)
    expect(await screen.findByLabelText('用户名')).toBeDefined()
    expect(router.state.location.pathname).toBe('/login')
    expect(router.state.location.search).toEqual(
      path === '/' ? {} : { from: path },
    )
    expect(screen.queryByRole('link', { name: '返回直播' })).toBeNull()
    expect(requests).toEqual(['GET /api/me'])
  },
)
