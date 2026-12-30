import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { Kind, Player, Quality } from './keep-playing'
import { keepPlaying } from './keep-playing'

/** One connection with its address, failure callback and whether it is open. */
interface Opened {
  kind: Kind
  url: string
  fail: () => void
  isOpen: boolean
  isShown: boolean
}

const MINUTE = 60_000

let opened: Opened[]
let video: {
  currentTime: number
  paused: boolean
  muted: boolean
  videoWidth: number
  buffered: { length: number; start: () => number; end: () => number }
  getVideoPlaybackQuality: () => { totalVideoFrames: number }
  play: () => Promise<void>
}
/** What the network does to new connections of a format. */
let network: Partial<Record<Kind, 'refused' | 'silent'>>
let hasWhep: boolean
let isOffline: boolean
/** Pictures, about which `currentTime` tells nothing. */
let frames: number
/** Whether the service gives addresses of lower qualities. */
let isRefused: boolean
/** Lower qualities that were asked for. */
let asked: Quality[]
let onQuality: ReturnType<typeof vi.fn<(quality: Quality) => void>>
let onFailed: ReturnType<typeof vi.fn<(error?: unknown) => void>>
let onPlaying: ReturnType<typeof vi.fn<(isPlaying: boolean) => void>>
let player: Player
let signature: number

const current = () => opened.at(-1)!
const shown = () => opened.filter((c) => c.isOpen && c.isShown)
const count = (kind: Kind) => opened.filter((c) => c.kind === kind).length
const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms)
/** The time goes on, for example with the sound, but the picture stands still. */
async function freezeFor(ms: number) {
  for (let i = 0; i < ms; i += 250) {
    video.currentTime += 0.25
    await pass(250)
  }
}
async function playFor(ms: number) {
  for (let i = 0; i < ms; i += 500) {
    video.currentTime += 0.5
    frames += 15
    await pass(500)
  }
}

const connect =
  (kind: Kind) => (url: string, signal: AbortSignal, fail: () => void) =>
    new Promise<{ show: () => void; position?: () => number }>(
      (resolve, reject) => {
        const connection = { kind, url, fail, isOpen: true, isShown: false }
        opened.push(connection)
        signal.addEventListener('abort', () => {
          connection.isOpen = false
          reject(signal.reason)
        })
        if (network[kind] === 'refused') return reject(new Error('refused'))
        if (network[kind] === 'silent') return
        resolve({
          show: () => {
            expect(shown()).toEqual([])
            connection.isShown = true
          },
          position: kind === 'whep' ? () => frames : undefined,
        })
      },
    )

async function start(kinds: Kind[]) {
  player = keepPlaying(video as unknown as HTMLVideoElement, {
    kinds,
    connect: {
      whep: connect('whep'),
      flv: connect('flv'),
      hls: connect('hls'),
    },
    getUrls: async (quality) => {
      if (isOffline) throw new TypeError('offline')
      if (quality !== 'original') {
        asked.push(quality)
        // Until it has a picture
        await new Promise((resolve) => setTimeout(resolve, 2000))
        if (isRefused) throw new Error('quality_busy')
        return {
          whep: `whep-${quality}`,
          flv: `flv-${quality}`,
          hls: `hls-${quality}`,
        }
      }
      signature++
      return {
        whep: hasWhep ? `whep${signature}` : null,
        flv: `flv${signature}`,
        hls: `hls${signature}`,
      }
    },
    onPlaying,
    onQuality,
    onFailed,
  })
  await pass(0)
}

beforeEach(() => {
  vi.useFakeTimers()
  opened = []
  signature = 0
  frames = 0
  network = {}
  hasWhep = true
  isOffline = false
  isRefused = false
  asked = []
  onQuality = vi.fn()
  onFailed = vi.fn()
  video = {
    currentTime: 0,
    paused: false,
    muted: true,
    videoWidth: 640,
    buffered: { length: 0, start: () => 0, end: () => 0 },
    getVideoPlaybackQuality: () => ({ totalVideoFrames: frames }),
    play: () => Promise.reject(new Error('autoplay blocked')),
  }
  onPlaying = vi.fn()
})
afterEach(() => {
  player.stop()
  expect(opened.filter((c) => c.isOpen)).toEqual([])
  vi.useRealTimers()
})

it('reports playback once the picture moves', async () => {
  await start(['flv', 'hls'])
  expect(current().url).toBe('flv1')
  await pass(1000)
  expect(onPlaying).not.toHaveBeenCalled()
  await playFor(1000)
  expect(onPlaying.mock.calls).toEqual([[true]])
})

it('reconnects in the same format with a new address after a broken connection', async () => {
  await start(['whep', 'flv', 'hls'])
  for (let round = 1; round <= 3; round++) {
    await playFor(MINUTE)
    current().fail()
    expect(current().isOpen).toBe(false)
    await pass(1000)
    expect(current().url).toBe(`whep${round + 1}`)
  }
  expect(shown()).toHaveLength(1)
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

it('changes the format when one keeps breaking', async () => {
  await start(['whep', 'flv', 'hls'])
  await playFor(5000)
  current().fail()
  await pass(0)
  expect(current().kind).toBe('flv')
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
  player.stop()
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

it('plays over WHEP first', async () => {
  await start(['whep', 'flv', 'hls'])
  await playFor(MINUTE)
  expect(opened.map((c) => c.url)).toEqual(['whep1'])
})

it('changes at once when WHEP is refused', async () => {
  network.whep = 'refused'
  await start(['whep', 'flv', 'hls'])
  await pass(0)
  expect(shown().map((c) => c.url)).toEqual(['flv2'])
})

it('changes after 5 s when no media arrives over WHEP', async () => {
  network.whep = 'silent'
  await start(['whep', 'hls'])
  await pass(4500)
  expect(opened).toHaveLength(1)
  await pass(1000)
  expect(opened.map((c) => c.isOpen)).toEqual([false, true])
  expect(current().kind).toBe('hls')
})

it('notices a frozen picture over WHEP although the time goes on', async () => {
  await start(['whep', 'flv', 'hls'])
  await playFor(MINUTE)
  await freezeFor(7000)
  expect(opened.map((c) => c.url)).toEqual(['whep1', 'whep2'])
})

it.each<Kind>(['flv', 'hls'])(
  'connects again within 7 s when the picture freezes over %s although the time goes on',
  async (kind) => {
    await start([kind])
    await playFor(10_000)
    const position = player.position()
    await freezeFor(4000)
    expect(opened).toHaveLength(1)
    expect(player.position() - position).toBeLessThanOrEqual(0.5)
    await freezeFor(3000)
    expect(opened).toHaveLength(2)
    expect(shown()).toHaveLength(1)
  },
)

it('connects again as soon when the picture freezes repeatedly', async () => {
  await start(['hls'])
  for (let round = 1; round <= 4; round++) {
    await playFor(5000)
    expect(opened).toHaveLength(round)
    await freezeFor(6000)
    expect(opened).toHaveLength(round + 1)
  }
})

it('seeks where the video hangs, before it connects again', async () => {
  await start(['flv'])
  await playFor(10_000)
  const seek = vi.fn()
  let time = video.currentTime
  Object.defineProperty(video, 'currentTime', {
    get: () => time,
    set: (next) => {
      if (next - time < 0.1) seek()
      time = next
    },
  })
  // The pictures end here, so a seek would only stop the sound
  video.buffered = { length: 1, start: () => 0, end: () => 10 }
  await freezeFor(1750)
  expect(seek).not.toHaveBeenCalled()
  video.buffered = { length: 1, start: () => 0, end: () => 100 }
  await freezeFor(500)
  expect(seek).toHaveBeenCalledTimes(1)
  await freezeFor(1000)
  expect(seek).toHaveBeenCalledTimes(2)
  await playFor(10_000)
  expect(seek).toHaveBeenCalledTimes(2)
  expect(opened).toHaveLength(1)
})

it('waits longer when the time stands still too, because data is missing', async () => {
  await start(['flv'])
  await playFor(MINUTE)
  await pass(9500)
  expect(shown()).toHaveLength(1)
  await pass(2500)
  expect(opened).toHaveLength(2)
})

it.each([
  [
    'the tab is hidden',
    () => vi.spyOn(document, 'hidden', 'get').mockReturnValue(true),
  ],
  ['there is no video', () => (video.videoWidth = 0)],
  [
    'the browser counts no pictures',
    () => (video.getVideoPlaybackQuality = () => ({ totalVideoFrames: 0 })),
  ],
])(
  'leaves a connection alone without new pictures when %s',
  async (_, change) => {
    await start(['flv', 'hls'])
    await playFor(5000)
    change()
    await freezeFor(MINUTE)
    vi.restoreAllMocks()
    // Browsers go on with the next picture that stands alone
    await freezeFor(2500)
    await playFor(5000)
    expect(opened).toHaveLength(1)
  },
)

it('leaves a shared screen with one picture per second alone', async () => {
  await start(['flv', 'hls'])
  for (let second = 0; second < 60; second++) {
    frames++
    await freezeFor(1000)
  }
  expect(opened).toHaveLength(1)
})

it('skips WHEP in co-host rooms and never tries it', async () => {
  hasWhep = false
  await start(['whep', 'flv', 'hls'])
  await playFor(5 * MINUTE)
  window.dispatchEvent(new Event('online'))
  await playFor(1000)
  expect(opened.map((c) => c.url)).toEqual(['flv1'])
})

it('returns to WHEP without an interruption', async () => {
  network.whep = 'silent'
  await start(['whep', 'flv', 'hls'])
  await playFor(10_000)
  onPlaying.mockClear()
  network = {}
  await playFor(MINUTE)
  expect(shown().map((c) => c.kind)).toEqual(['whep'])
  expect(count('flv')).toBe(1)
  await playFor(20 * MINUTE)
  expect(count('whep')).toBe(2)
  expect(onPlaying).not.toHaveBeenCalled()
})

it('tries WHEP with growing pauses while the picture goes on', async () => {
  network.whep = 'silent'
  await start(['whep', 'flv', 'hls'])
  await playFor(6000)
  onPlaying.mockClear()
  const pauses = []
  for (let tries = 1, waited = 0; pauses.length < 6; waited++) {
    await playFor(MINUTE / 2)
    if (count('whep') === tries) continue
    pauses.push(Math.floor((waited + 1) / 2))
    tries = count('whep')
    waited = -1
  }
  expect(pauses).toEqual([1, 2, 4, 8, 10, 10])
  expect(shown().map((c) => c.url)).toEqual(['flv2'])
  expect(onPlaying).not.toHaveBeenCalled()
})

it('tries WHEP at once when the browser is online again', async () => {
  network.whep = 'silent'
  await start(['whep', 'flv', 'hls'])
  await playFor(20_000)
  network = {}
  window.dispatchEvent(new Event('online'))
  await pass(0)
  expect(shown().map((c) => c.kind)).toEqual(['whep'])
})

it('returns from HLS to FLV when WHEP stays away', async () => {
  network = { whep: 'silent', flv: 'refused' }
  await start(['whep', 'flv', 'hls'])
  await playFor(20_000)
  expect(shown().map((c) => c.kind)).toEqual(['hls'])
  await playFor(MINUTE)
  expect(shown().map((c) => c.kind)).toEqual(['hls'])
  expect(count('hls')).toBe(1)
  network = { whep: 'silent' }
  await playFor(3 * MINUTE)
  expect(shown().map((c) => c.kind)).toEqual(['flv'])
})

it('leaves a picture alone that the viewer paused', async () => {
  network.whep = 'silent'
  await start(['whep', 'flv', 'hls'])
  await playFor(10_000)
  network = {}
  video.paused = true
  await pass(5 * MINUTE)
  expect(shown().map((c) => c.kind)).toEqual(['flv'])
})

it('waits longer before it returns to a WHEP that keeps breaking', async () => {
  network.whep = 'refused'
  await start(['whep', 'flv', 'hls'])
  network = {}
  await playFor(MINUTE + 5000)
  expect(current().kind).toBe('whep')
  current().fail()
  await playFor(1.5 * MINUTE)
  expect(shown().map((c) => c.kind)).toEqual(['flv'])
  await playFor(MINUTE)
  expect(shown().map((c) => c.kind)).toEqual(['whep'])
})

it('stays with the format while the service cannot be reached', async () => {
  await start(['whep', 'flv', 'hls'])
  await playFor(MINUTE)
  isOffline = true
  current().fail()
  await pass(20_000)
  isOffline = false
  await pass(8000)
  expect(opened.map((c) => c.kind)).toEqual(['whep', 'whep'])
})

it('closes an attempt in the background when stopped', async () => {
  network.whep = 'silent'
  await start(['whep', 'flv', 'hls'])
  await playFor(5500 + MINUTE)
  expect(opened.filter((c) => c.isOpen).map((c) => c.kind)).toEqual([
    'flv',
    'whep',
  ])
  player.stop()
  expect(opened.filter((c) => c.isOpen)).toEqual([])
  await pass(20 * MINUTE)
  expect(opened).toHaveLength(3)
})

it('tells a position that never jumps when the connection changes', async () => {
  frames = 5000
  await start(['whep', 'flv', 'hls'])
  expect(player.position()).toBe(0)
  await playFor(1000)
  const position = player.position()
  expect(position).toBeGreaterThan(0)
  current().fail()
  expect(player.position()).toBe(position)
  expect(player.isPaused()).toBe(false)
  await pass(0)
  expect(player.position()).toBe(position)
})

const urls = () => shown().map((c) => c.url)

it('changes the quality when it is ready, without an interruption', async () => {
  await start(['whep', 'flv', 'hls'])
  await playFor(5000)
  onPlaying.mockClear()
  player.setQuality(480)
  await playFor(1500)
  expect(urls()).toEqual(['whep1'])
  await playFor(1000)
  expect(urls()).toEqual(['whep-480'])
  expect(player.quality()).toBe(480)
  await playFor(10 * MINUTE)
  expect(asked).toEqual([480])
  player.setQuality('original')
  await playFor(1000)
  expect(urls()).toEqual(['whep2'])
  expect(onQuality.mock.calls.flat()).toEqual([480, 'original'])
  expect(onPlaying).not.toHaveBeenCalled()
  expect(onFailed).not.toHaveBeenCalled()
})

it('keeps the picture when a quality is refused, and asks only once', async () => {
  await start(['whep', 'flv', 'hls'])
  isRefused = true
  player.setQuality(480)
  await playFor(MINUTE)
  expect(urls()).toEqual(['whep1'])
  expect(asked).toEqual([480])
  expect(onFailed.mock.calls).toEqual([[new Error('quality_busy')]])
})

it('returns to the original at once when a quality ends', async () => {
  await start(['flv', 'hls'])
  await playFor(5000)
  player.setQuality(480)
  await playFor(3000)
  current().fail()
  await pass(0)
  expect(urls()).toEqual(['flv2'])
  expect(onFailed).not.toHaveBeenCalled()
  await playFor(MINUTE)
  expect(onFailed).toHaveBeenCalledTimes(1)
  expect(asked).toEqual([480])
  expect(player.quality()).toBe('original')
})

it('says nothing about a quality that ended with the broadcast', async () => {
  await start(['flv'])
  player.setQuality(480)
  await playFor(3000)
  network.flv = 'refused'
  current().fail()
  await pass(MINUTE)
  expect(onFailed).not.toHaveBeenCalled()
})

it('returns to the original when a quality freezes over WHEP', async () => {
  await start(['whep', 'flv'])
  player.setQuality(480)
  await playFor(5000)
  await pass(6000)
  expect(urls()).toEqual(['whep2'])
})

it('keeps the format when the quality changes', async () => {
  network.whep = 'silent'
  await start(['whep', 'flv', 'hls'])
  await playFor(10_000)
  player.setQuality(480)
  await playFor(3000)
  expect(urls()).toEqual(['flv-480'])
  expect(count('whep')).toBe(1)
  network = {}
  await playFor(MINUTE)
  expect(urls()).toEqual(['whep-480'])
})

it('uses the next format when a quality has no media over WHEP', async () => {
  hasWhep = false
  await start(['whep', 'flv', 'hls'])
  await playFor(5000)
  network.whep = 'silent'
  player.setQuality(720)
  await playFor(6000)
  expect(urls()).toEqual(['flv1'])
  await playFor(2000)
  expect(urls()).toEqual(['flv-720'])
  network = {}
  await playFor(MINUTE + 5000)
  expect(urls()).toEqual(['whep-720'])
  player.setQuality('original')
  await playFor(1000)
  expect(shown().map((c) => c.kind)).toEqual(['flv'])
})

it('follows the last choice', async () => {
  await start(['whep', 'flv'])
  player.setQuality(720)
  await playFor(1000)
  player.setQuality(480)
  await playFor(1000)
  player.setQuality(720)
  await playFor(3000)
  expect(urls()).toEqual(['whep-720'])
  player.setQuality(480)
  await playFor(1000)
  player.setQuality(720)
  await playFor(5000)
  expect(urls()).toEqual(['whep-720'])
  expect(onFailed).not.toHaveBeenCalled()
})

it('changes the quality only after a pause of the viewer', async () => {
  await start(['whep', 'flv'])
  await playFor(1000)
  video.paused = true
  player.setQuality(480)
  await pass(MINUTE)
  expect(asked).toEqual([])
  video.paused = false
  await playFor(3000)
  expect(urls()).toEqual(['whep-480'])
})
