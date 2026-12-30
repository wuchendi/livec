import { beforeEach, expect, it, vi } from 'vitest'
import { follow } from './follow'

let requests: number

beforeEach(() => {
  vi.useFakeTimers()
  requests = 0
  vi.stubGlobal('fetch', async () => {
    requests += 1
    return new Response(null, { status: 403 })
  })
})

it('stops once it is refused', async () => {
  const stop = new AbortController()
  await follow('/events', () => {}, stop.signal)
  await vi.advanceTimersByTimeAsync(10_000)
  expect(requests).toBe(1)
})

it('asks again after a 403 when access may come back, until it is aborted', async () => {
  const stop = new AbortController()
  const following = follow('/events', () => {}, stop.signal, {
    canRegainAccess: true,
  })
  await vi.advanceTimersByTimeAsync(10_000)
  expect(requests).toBeGreaterThan(3)
  stop.abort()
  await vi.advanceTimersByTimeAsync(3000)
  await following
  const before = requests
  await vi.advanceTimersByTimeAsync(10_000)
  expect(requests).toBe(before)
})
