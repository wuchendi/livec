import { beforeEach, expect, it, vi } from 'vitest'
import { serve } from '@/test/app'
import { publish } from './publish'

let connections: FakeConnection[]

class FakeConnection {
  connectionState = 'new'
  localDescription = { sdp: 'offer' }
  onconnectionstatechange?: () => void
  isClosed = false
  parameters = { encodings: [{}] as RTCRtpEncodingParameters[] }
  constructor() {
    connections.push(this)
  }

  sent: { kind: string }[] = []
  addTransceiver = (track: { kind: string }) => {
    const index = this.sent.push(track) - 1
    return {
      sender: {
        getParameters: () => this.parameters,
        setParameters: async () => {},
        replaceTrack: async (next: { kind: string }) => {
          this.sent[index] = next
        },
      },
    }
  }
  getStats = async () =>
    new Map([
      ['a', { type: 'outbound-rtp', kind: 'audio', bytesSent: 5 }],
      [
        'v',
        {
          type: 'outbound-rtp',
          kind: 'video',
          bytesSent: 1000,
          frameWidth: 1280,
          frameHeight: 720,
          framesPerSecond: 29.7,
        },
      ],
    ])
  setLocalDescription = async () => {}
  setRemoteDescription = async () => {}
  close = () => {
    this.isClosed = true
  }

  become(state: string) {
    this.connectionState = state
    this.onconnectionstatechange?.()
  }
}

const stream = {
  getTracks: () => [{ kind: 'video' }, { kind: 'audio' }],
} as unknown as MediaStream
const onConnected = vi.fn()

beforeEach(() => {
  vi.useFakeTimers()
  connections = []
  onConnected.mockClear()
  vi.stubGlobal('RTCPeerConnection', FakeConnection)
})

function service(whipStatus = 201) {
  let token = 0
  return serve((request) =>
    request === 'POST /api/rooms/r1/whip'
      ? [200, { url: `/whip?token=${++token}` }]
      : [whipStatus, 'answer'],
  )
}

it('reconnects with a new credential after the connection failed', async () => {
  const requests = service()
  const session = new AbortController()
  await publish('r1', stream, session.signal, onConnected)
  connections[0]!.become('connected')
  expect(onConnected).toHaveBeenLastCalledWith(true)
  expect(connections[0]!.parameters.encodings[0]!.maxBitrate).toBe(4_000_000)

  connections[0]!.become('failed')
  expect(onConnected).toHaveBeenLastCalledWith(false)
  await vi.advanceTimersByTimeAsync(2000)
  expect(connections).toHaveLength(2)
  expect(requests).toContain('POST /whip?token=2')

  session.abort()
  expect(connections.every((c) => c.isClosed)).toBe(true)
  connections[1]!.become('failed')
  await vi.advanceTimersByTimeAsync(10_000)
  expect(connections).toHaveLength(2)
})

it('rejects and closes when publishing is refused', async () => {
  service(403)
  await expect(
    publish('r1', stream, new AbortController().signal, onConnected),
  ).rejects.toThrow('403')
  expect(connections[0]!.isClosed).toBe(true)
})

it('replaces the video of the open connection and reads its statistics', async () => {
  service()
  const session = new AbortController()
  const { replaceVideo, stats } = await publish(
    'r1',
    stream,
    session.signal,
    onConnected,
  )
  const next = { kind: 'video' } as MediaStreamTrack
  await replaceVideo(next)
  expect(connections).toHaveLength(1)
  expect(connections[0]!.sent[0]).toBe(next)
  expect(await stats()).toEqual({
    width: 1280,
    height: 720,
    fps: 29.7,
    bytes: 1000,
  })
  session.abort()
})
