import { beforeEach, expect, it, vi } from 'vitest'

const NOON = Date.UTC(2026, 11, 30, 12)

beforeEach(() => {
  vi.resetModules()
  vi.useFakeTimers({ now: NOON })
})

it('uses the clock of the device before the first answer', async () => {
  const { noteServiceTime, serviceNow } = await import('./clock')
  noteServiceTime(null)
  expect(serviceNow()).toBe(NOON)
})

it('follows the service when the clock of the device is wrong', async () => {
  const { noteServiceTime, serviceNow } = await import('./clock')
  const hour = 3_600_000
  noteServiceTime(new Date(NOON + hour).toUTCString())
  expect(serviceNow()).toBe(NOON + hour)
  vi.advanceTimersByTime(3000)
  // A late answer tells less than the one before
  noteServiceTime(new Date(NOON + hour + 1000).toUTCString())
  expect(serviceNow()).toBe(NOON + hour + 3000)
  noteServiceTime(new Date(NOON + hour + 4000).toUTCString())
  expect(serviceNow()).toBe(NOON + hour + 4000)
})
