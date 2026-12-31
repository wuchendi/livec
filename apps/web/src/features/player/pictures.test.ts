import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { watchPictures } from './pictures'

let totalVideoFrames: number
let video: {
  currentTime: number
  paused: boolean
  videoWidth: number
  getVideoPlaybackQuality?: () => { totalVideoFrames: number }
}
let isHidden: boolean
let position: () => number

/** Lets the time of the video go on, and counts the quarter seconds in which the position moved. */
function moves(ms: number, picturesPerSecond: number, isTimeMoving = true) {
  let moved = 0
  for (let at = 0; at < ms; at += 250) {
    const last = position()
    vi.advanceTimersByTime(250)
    if (isTimeMoving) video.currentTime += 0.25
    const count = (time: number) =>
      Math.floor((time * picturesPerSecond) / 1000)
    totalVideoFrames += count(at + 250) - count(at)
    if (position() !== last) moved++
  }
  return moved
}

beforeEach(() => {
  vi.useFakeTimers()
  totalVideoFrames = 0
  isHidden = false
  vi.spyOn(document, 'hidden', 'get').mockImplementation(() => isHidden)
  video = {
    currentTime: 0,
    paused: false,
    videoWidth: 640,
    getVideoPlaybackQuality: () => ({ totalVideoFrames }),
  }
  position = watchPictures(video as unknown as HTMLVideoElement)
})
afterEach(() => {
  vi.restoreAllMocks()
  vi.useRealTimers()
})

it('stops with the pictures although the time goes on', () => {
  expect(moves(5000, 30)).toBe(20)
  expect(moves(5000, 0)).toBeLessThanOrEqual(1)
  expect(moves(5000, 30)).toBe(20)
})

it('stops with the time', () => {
  moves(5000, 30)
  expect(moves(5000, 0, false)).toBe(0)
})

it('goes on with one picture per second', () => {
  moves(2000, 1)
  expect(moves(20_000, 1)).toBe(80)
  expect(moves(20_000, 0)).toBeLessThanOrEqual(12)
})

it('goes on in a hidden tab and for a moment after it', () => {
  moves(5000, 30)
  isHidden = true
  expect(moves(60_000, 0)).toBe(240)
  isHidden = false
  expect(moves(2500, 0)).toBe(10)
  expect(moves(5000, 0)).toBeLessThanOrEqual(3)
})

it('goes on after the browser slept', () => {
  moves(5000, 30)
  vi.advanceTimersByTime(60_000)
  expect(moves(2500, 0)).toBe(10)
})

it('goes on for a moment after a pause', () => {
  moves(5000, 30)
  video.paused = true
  moves(60_000, 0, false)
  video.paused = false
  expect(moves(2500, 0)).toBe(10)
})

it('follows the time of a broadcast without video', () => {
  video.videoWidth = 0
  expect(moves(20_000, 0)).toBe(80)
})

it('follows the time where the browser counts no pictures', () => {
  expect(moves(20_000, 0)).toBe(80)
  video.getVideoPlaybackQuality = undefined
  expect(moves(20_000, 0)).toBe(80)
})

it('goes on when the browser starts to count again', () => {
  moves(5000, 30)
  totalVideoFrames = 0
  expect(moves(5000, 30)).toBe(20)
})
