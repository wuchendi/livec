import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { Report } from './measure'
import { measurePlayback } from './measure'
import { watchPictures } from './pictures'

let player: { position: () => number; isPaused: () => boolean }
let position: number
let isPaused: boolean
let reports: Report[]
let stop: () => void

beforeEach(() => {
  vi.useFakeTimers()
  position = 0
  isPaused = false
  player = { position: () => position, isPaused: () => isPaused }
  reports = []
  stop = measurePlayback(player, (r) => reports.push(r))
})
afterEach(() => vi.useRealTimers())

function pass(ms: number, isMoving: boolean) {
  for (let i = 0; i < ms; i += 250) {
    if (isMoving) position += 0.25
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
  isPaused = true
  pass(2000, false)
  // Over WebRTC pictures go on arriving
  pass(3000, true)
  isPaused = false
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

it('counts a picture that stands still as stalled although the time goes on', () => {
  stop()
  let totalVideoFrames = 0
  const video = {
    currentTime: 0,
    paused: false,
    videoWidth: 640,
    getVideoPlaybackQuality: () => ({ totalVideoFrames }),
  }
  player.position = watchPictures(video as unknown as HTMLVideoElement)
  stop = measurePlayback(player, (r) => reports.push(r))
  const watch = (ms: number, pictures: number) => {
    for (let i = 0; i < ms; i += 250) {
      video.currentTime += 0.25
      totalVideoFrames += pictures
      vi.advanceTimersByTime(250)
    }
  }
  watch(5000, 8)
  watch(4000, 0)
  watch(1000, 8)
  stop()
  expect(reports).toEqual([
    { first_picture_ms: 250, playing_ms: 6000, stalled_ms: 4000 },
  ])
})
