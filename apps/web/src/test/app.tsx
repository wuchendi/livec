import {
  createMemoryHistory,
  createRouter,
  RouterProvider,
} from '@tanstack/react-router'
import { render } from '@testing-library/react'
import { vi } from 'vitest'
import { Providers } from '@/app/providers'
import { routeTree } from '@/app/routeTree.gen'
import type { Me } from '@/features/auth/me'
import type { Room } from '@/features/rooms/api'

export const ROOM: Room = {
  id: 'r1',
  name: '晚间节目',
  mode: 'standard',
  access: 'open',
  description: '',
  chat_pause_seconds: 0,
  online: 0,
  status: null,
  end_reason: null,
  live_ms: null,
  announcement: null,
  cover: null,
  has_cover: false,
  can_manage: true,
  owner: 'admin',
}

type Answer = [status: number, body?: unknown]

/** The user behind the session cookie; tests may change the role and the offer. */
export const ME: Me = {
  id: 'u1',
  username: 'admin',
  role: 'admin',
  cohost: true,
}
export const SESSION = { isOpen: true }

/** Answers requests by `METHOD /path`; returns the list of requests that arrived. */
export function serve(answer: (request: string, body: unknown) => Answer) {
  const requests: string[] = []
  vi.stubGlobal('fetch', async (url: string, init: RequestInit = {}) => {
    const request = `${init.method ?? 'GET'} ${url}`
    requests.push(request)
    const isJson = typeof init.body === 'string' && init.body.startsWith('{')
    const [status, body] =
      request === 'GET /api/me'
        ? SESSION.isOpen
          ? [200, ME]
          : [401, { error: 'signed_out' }]
        : answer(request, isJson ? JSON.parse(init.body as string) : init.body)
    return new Response(
      body === undefined
        ? null
        : typeof body === 'string'
          ? body
          : JSON.stringify(body),
      { status },
    )
  })
  return requests
}

export const detail = (room: Room, qualities: number[] = []) => ({
  room,
  qualities,
  playback: {
    whep: '/rtc/v1/whep/?app=live&stream=r1&sig=1',
    flv: '/live/r1.flv?sig=1',
    hls: '/live/r1/1/s/index.m3u8',
  },
})

/** Answers the lists and the detail of one room. */
export const read = (
  request: string,
  room: Room,
  qualities?: number[],
): Answer => [
  200,
  request.startsWith('GET /api/rooms?')
    ? [room]
    : /\/(recordings|mutes|figures)$/.test(request)
      ? []
      : detail(room, qualities),
]

export function open(path: string) {
  const router = createRouter({
    routeTree,
    history: createMemoryHistory({ initialEntries: [path] }),
  })
  render(
    <Providers>
      <RouterProvider router={router} />
    </Providers>,
  )
  return router
}
