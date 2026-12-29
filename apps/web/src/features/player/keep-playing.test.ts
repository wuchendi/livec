import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { keepPlaying } from './keep-playing'

/** Each connection is recorded with its address, failure callback and whether it is open. */
let opened: { url: string; fail: () => void; isOpen: boolean }[]
let video: {
  currentTime: number
  paused: boolean
  muted: boolean
  play: () => Promise<void>
}
let onPlaying: ReturnType<typeof vi.fn<(isPlaying: boolean) => void>>
let stop: () => void
let signature: number

const current = () => opened.at(-1)!
const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms)
async function playFor(ms: number) {
  for (let i = 0; i < ms; i += 500) {
    video.currentTime += 0.5
    await pass(500)
  }
}

async function start(kinds: ('flv' | 'hls')[]) {
  const connect = async (
    _: HTMLVideoElement,
    url: string,
    fail: () => void,
  ) => {
    const connection = { url, fail, isOpen: true }
    opened.push(connection)
    return () => {
      connection.isOpen = false
    }
  }
  stop = keepPlaying(video as unknown as HTMLVideoElement, {
    kinds,
    connect: { flv: connect, hls: connect },
    getUrls: async () => {
      signature++
      return { flv: `flv${signature}`, hls: `hls${signature}` }
    },
    onPlaying,
  })
  await pass(0)
}

beforeEach(() => {
  vi.useFakeTimers()
  opened = []
  signature = 0
  video = {
    currentTime: 0,
    paused: false,
    muted: true,
    play: () => Promise.reject(new Error('autoplay blocked')),
  }
  onPlaying = vi.fn()
})
afterEach(() => stop())

it('reports playback once the picture moves', async () => {
  await start(['flv', 'hls'])
  expect(current().url).toBe('flv1')
  expect(onPlaying).not.toHaveBeenCalled()
  await playFor(1000)
  expect(onPlaying.mock.calls).toEqual([[true]])
})

it('reconnects in the same format with a new address after a broken connection', async () => {
  await start(['flv', 'hls'])
  for (let round = 1; round <= 3; round++) {
    await playFor(1000)
    current().fail()
    expect(current().isOpen).toBe(false)
    await pass(1000)
    expect(current().url).toBe(`flv${round + 1}`)
  }
  expect(opened.filter((c) => c.isOpen)).toHaveLength(1)
})

it('changes the format when one never shows a picture', async () => {
  await start(['flv', 'hls'])
  current().fail()
  await pass(2000)
  expect(current().url).toBe('flv2')
  current().fail()
  await pass(4000)
  expect(current().url).toBe('hls3')
})

it('retries the only format', async () => {
  await start(['hls'])
  for (let i = 0; i < 4; i++) {
    current().fail()
    await pass(8000)
  }
  expect(current().url).toBe('hls5')
})

it('reconnects after a stall but not while the viewer pauses', async () => {
  await start(['flv', 'hls'])
  await playFor(1000)
  video.paused = true
  await pass(60_000)
  expect(opened).toHaveLength(1)
  video.paused = false
  await pass(12_000)
  expect(opened).toHaveLength(2)
})

it('ignores late failures of an earlier connection', async () => {
  await start(['flv', 'hls'])
  const first = current()
  first.fail()
  await pass(2000)
  first.fail()
  await pass(20)
  expect(opened).toHaveLength(2)
  expect(current().isOpen).toBe(true)
})

it('closes everything when stopped', async () => {
  await start(['flv', 'hls'])
  stop()
  current().fail()
  await pass(30_000)
  expect(opened.map((c) => c.isOpen)).toEqual([false])
})

it('plays without sound when the browser refuses sound', async () => {
  video.muted = false
  video.play = vi.fn(async () => {
    if (!video.muted) throw new DOMException('', 'NotAllowedError')
  })
  await start(['flv'])
  expect(video.muted).toBe(true)
  expect(video.play).toHaveBeenCalledTimes(2)
})

it('keeps the sound when a new connection interrupts playing', async () => {
  video.muted = false
  video.play = () => Promise.reject(new DOMException('', 'AbortError'))
  await start(['flv'])
  expect(video.muted).toBe(false)
})
