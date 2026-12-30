import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { connections } from './connections'

let framesDecoded: number
let peer: FakePeer
let abort: AbortController

class FakePeer extends EventTarget {
  connectionState = 'new'
  localDescription = { sdp: 'offer' }
  onconnectionstatechange?: () => void
  addTransceiver = vi.fn()
  setLocalDescription = async () => {}
  setRemoteDescription = vi.fn()
  close = vi.fn()
  constructor() {
    super()
    peer = this
  }
  getStats = async () =>
    new Map([
      [
        'v',
        {
          type: 'inbound-rtp',
          kind: 'video',
          framesDecoded,
          packetsReceived: 90,
          packetsLost: 10,
        },
      ],
    ])
}

const fail = vi.fn()
const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms)
const open = () => connections.whep('/whep?sig=1', abort.signal, fail)

beforeEach(() => {
  vi.useFakeTimers()
  fail.mockClear()
  framesDecoded = 0
  abort = new AbortController()
  vi.stubGlobal('RTCPeerConnection', FakePeer)
  vi.stubGlobal('MediaStream', class {})
  vi.stubGlobal(
    'fetch',
    vi.fn(async () => new Response('answer')),
  )
})
afterEach(() => {
  abort.abort()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

it('is ready only when a picture arrived', async () => {
  const isReady = vi.fn()
  open().then(isReady)
  await pass(3000)
  expect(vi.mocked(fetch).mock.calls[0]![0]).toBe('/whep?sig=1')
  expect(peer.setRemoteDescription).toHaveBeenCalledWith({
    type: 'answer',
    sdp: 'answer',
  })
  expect(isReady).not.toHaveBeenCalled()
  framesDecoded = 1
  await pass(250)
  expect(isReady).toHaveBeenCalled()
})

it('fails when the server refuses', async () => {
  vi.mocked(fetch).mockResolvedValue(new Response('', { status: 500 }))
  await expect(open()).rejects.toThrow('500')
})

it('closes the connection and gives up when aborted', async () => {
  const opening = open()
  const isRefused = expect(opening).rejects.toThrow()
  await pass(1000)
  abort.abort()
  await isRefused
  expect(peer.close).toHaveBeenCalled()
  expect(vi.getTimerCount()).toBe(0)
})

it('reports a broken connection', async () => {
  framesDecoded = 1
  const opening = open()
  await pass(250)
  await opening
  peer.connectionState = 'disconnected'
  peer.onconnectionstatechange!()
  expect(fail).not.toHaveBeenCalled()
  peer.connectionState = 'failed'
  peer.onconnectionstatechange!()
  expect(fail).toHaveBeenCalled()
})

/** Counts the quarter seconds in which the position moved. */
async function moves(
  position: () => number,
  ms: number,
  framesPerSecond: number,
) {
  let moved = 0
  let last = position()
  let time = 0
  for (let i = 0; i < ms; i += 250) {
    time += 250
    if (
      Math.floor((time * framesPerSecond) / 1000) >
      Math.floor(((time - 250) * framesPerSecond) / 1000)
    )
      framesDecoded += Math.max(1, Math.round(framesPerSecond / 4))
    await pass(250)
    if (position() !== last) moved++
    last = position()
  }
  return moved
}

it('moves with the pictures and stops with them', async () => {
  framesDecoded = 1
  const opening = open()
  await pass(250)
  const { position } = await opening
  expect(await moves(position!, 5000, 30)).toBe(20)
  expect(await moves(position!, 5000, 0)).toBeLessThanOrEqual(1)
})

it('counts a shared screen with one picture per second as moving', async () => {
  framesDecoded = 1
  const opening = open()
  await pass(250)
  const { position } = await opening
  await moves(position!, 2000, 1)
  expect(await moves(position!, 8000, 1)).toBe(32)
  expect(await moves(position!, 20_000, 0)).toBeLessThanOrEqual(12)
})

it('tries FLV in the background only when data arrives', async () => {
  vi.mocked(fetch).mockResolvedValue(new Response('', { status: 502 }))
  await expect(
    connections.flv('/r1.flv?sig=1', abort.signal, fail, true),
  ).rejects.toThrow('502')
})

it('tells how many packets got lost', async () => {
  framesDecoded = 1
  const opening = open()
  await pass(250)
  expect((await opening).packets!()).toEqual({ received: 90, lost: 10 })
})

it('waits for the playlist of a new stream over HLS', async () => {
  vi.stubGlobal('MediaSource', class {})
  vi.mocked(fetch).mockResolvedValue(new Response('', { status: 404 }))
  const isReady = vi.fn()
  connections.hls('/r1/index.m3u8', abort.signal, fail).then(isReady)
  await pass(2000)
  expect(isReady).not.toHaveBeenCalled()
  vi.mocked(fetch).mockResolvedValue(new Response('#EXTM3U'))
  await pass(500)
  await vi.waitFor(() => expect(isReady).toHaveBeenCalled())
})

it('fails over HLS when the playlist is refused', async () => {
  vi.mocked(fetch).mockResolvedValue(new Response('', { status: 403 }))
  await expect(
    connections.hls('/r1/index.m3u8', abort.signal, fail),
  ).rejects.toThrow('403')
})
