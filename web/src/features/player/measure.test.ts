import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { Report } from './measure'
import { measurePlayback } from './measure'

let video: { currentTime: number; paused: boolean }
let reports: Report[]
let stop: () => void

beforeEach(() => {
  vi.useFakeTimers()
  video = { currentTime: 0, paused: false }
  reports = []
  stop = measurePlayback(video as HTMLVideoElement, (r) => reports.push(r))
})
afterEach(() => vi.useRealTimers())

function pass(ms: number, isMoving: boolean) {
  for (let i = 0; i < ms; i += 250) {
    if (isMoving) video.currentTime += 0.25
    vi.advanceTimersByTime(250)
  }
}

it('tells the time to the first picture, and playing and stalled time', () => {
  pass(1000, false)
  pass(5000, true)
  pass(2000, false)
  pass(1000, true)
  // The broadcast ended, and the page noticed it a little later
  pass(2000, false)
  stop()
  expect(reports).toEqual([
    { first_picture_ms: 1250, playing_ms: 6000, stalled_ms: 2000 },
  ])
})

it('reports every 30 s and starts over', () => {
  pass(40_000, true)
  stop()
  expect(reports).toEqual([
    { first_picture_ms: 250, playing_ms: 30_000, stalled_ms: 0 },
    { playing_ms: 10_000, stalled_ms: 0 },
  ])
})

it('does not count pauses by the viewer or a sleeping computer', () => {
  pass(1000, true)
  video.paused = true
  pass(5000, false)
  video.paused = false
  vi.setSystemTime(Date.now() + 3_600_000)
  const now = performance.now()
  vi.spyOn(performance, 'now').mockImplementation(() => now + 3_600_000)
  vi.advanceTimersByTime(250)
  stop()
  expect(reports).toEqual([
    { first_picture_ms: 250, playing_ms: 1000, stalled_ms: 0 },
  ])
})

it('reports a stall that lasts', () => {
  pass(1000, true)
  pass(60_000, false)
  stop()
  expect(reports.map((r) => r.stalled_ms)).toEqual([29_000, 30_000])
})

it('sends nothing when no picture came', () => {
  pass(60_000, false)
  stop()
  expect(reports).toEqual([])
})
