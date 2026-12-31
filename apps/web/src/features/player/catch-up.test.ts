import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { catchUp } from './catch-up'

const STEP_MS = 250

let video: HTMLVideoElement
let abort: AbortController
/** Seconds of the stream that arrived, and up to where the video plays. */
let end: number
let time: number

/** Plays while `arrive` tells what comes in each quarter of a second, and gives the lowest buffer. */
function play(ms: number, arrive: (at: number) => number = () => 0.25) {
  let least = Number.POSITIVE_INFINITY
  for (let at = 0; at < ms; at += STEP_MS) {
    vi.advanceTimersByTime(STEP_MS)
    end += arrive(at)
    time += (video.playbackRate * STEP_MS) / 1000
    least = Math.min(least, end - time)
    video.dispatchEvent(new Event('timeupdate'))
  }
  return least
}

beforeEach(() => {
  vi.useFakeTimers()
  video = document.createElement('video')
  abort = new AbortController()
  end = time = 0
  vi.spyOn(video, 'currentTime', 'get').mockImplementation(() => time)
  vi.spyOn(video, 'buffered', 'get').mockImplementation(
    () => ({ length: 1, start: () => 0, end: () => end }) as TimeRanges,
  )
  catchUp(video, abort.signal)
})
afterEach(() => {
  vi.restoreAllMocks()
  vi.useRealTimers()
})

it('plays faster until a late viewer is near the live edge, and then normally', () => {
  end = 1.4
  play(3000)
  expect(video.playbackRate).toBeGreaterThan(1)
  play(6000)
  expect(video.playbackRate).toBe(1)
  expect(end - time).toBeLessThan(0.6)
  expect(play(30_000)).toBeGreaterThan(0.4)
  expect(video.playbackRate).toBe(1)
})

it('keeps the speed when a picture per two seconds makes the buffer long for a moment', () => {
  const speeds = vi.spyOn(video, 'playbackRate', 'set')
  end = 1.4
  play(30_000, (at) => (at % 2000 === 1750 ? 2 : 0))
  expect(speeds.mock.calls.every(([speed]) => speed === 1)).toBe(true)
})

it('waits after a stall until the buffer proves long again', () => {
  end = 0.5
  play(3000)
  // Nothing arrived and no time passed in the video
  vi.advanceTimersByTime(3000)
  end = time + 1.2
  play(1000)
  expect(video.playbackRate).toBe(1)
  play(2000)
  expect(video.playbackRate).toBeGreaterThan(1)
})

it('leaves the video alone when the connection ended', () => {
  abort.abort()
  end = 1.4
  play(5000)
  expect(video.playbackRate).toBe(1)
})
