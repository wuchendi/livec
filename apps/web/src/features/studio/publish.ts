import { http } from '@/shared/lib/http'

const RETRY_MS = 2000
const VIDEO_BITRATE = 4_000_000

export interface Stats {
  width?: number
  height?: number
  fps?: number
  /** Sent over the current connection. */
  bytes: number
}

export interface Publication {
  /** Changes the picture without a new connection. */
  replaceVideo: (track: MediaStreamTrack) => Promise<void>
  stats: () => Promise<Stats | undefined>
}

interface Connection {
  peer: RTCPeerConnection
  video?: RTCRtpSender
}

/** Opens one WHIP connection. Each one needs a new address, because its credential works once. */
async function connect(
  roomId: string,
  stream: MediaStream,
  onState: (state: RTCPeerConnectionState) => void,
): Promise<Connection> {
  const connection = new RTCPeerConnection()
  let video: RTCRtpSender | undefined
  try {
    for (const track of stream.getTracks()) {
      const { sender } = connection.addTransceiver(track, {
        direction: 'sendonly',
      })
      if (track.kind !== 'video') continue
      video = sender
      const parameters = sender.getParameters()
      for (const encoding of parameters.encodings)
        encoding.maxBitrate = VIDEO_BITRATE
      parameters.degradationPreference = 'maintain-resolution'
      await sender.setParameters(parameters)
    }
    await connection.setLocalDescription()
    const { url } = await http<{ url: string }>('POST', `/rooms/${roomId}/whip`)
    const answer = await fetch(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/sdp' },
      body: connection.localDescription!.sdp,
    })
    if (!answer.ok) throw new Error(`WHIP failed with status ${answer.status}`)
    connection.onconnectionstatechange = () =>
      onState(connection.connectionState)
    await connection.setRemoteDescription({
      type: 'answer',
      sdp: await answer.text(),
    })
    return { peer: connection, video }
  } catch (error) {
    connection.close()
    throw error
  }
}

/**
 * Publishes a stream until the signal aborts, and reconnects when the connection breaks.
 * Rejects when the first connection cannot be opened.
 */
export async function publish(
  roomId: string,
  stream: MediaStream,
  signal: AbortSignal,
  onConnected: (isConnected: boolean) => void,
): Promise<Publication> {
  let connection: Connection | undefined

  async function open() {
    const opened = (connection = await connect(roomId, stream, (state) => {
      if (signal.aborted) return
      onConnected(state === 'connected')
      if (state === 'failed') {
        opened.peer.close()
        setTimeout(reopen, RETRY_MS)
      }
    }))
    if (signal.aborted) return opened.peer.close()
    // The camera may have changed while this connection opened
    const video = stream.getTracks().find((track) => track.kind === 'video')
    if (video && opened.video?.track !== video)
      await opened.video?.replaceTrack(video)
  }

  function reopen() {
    if (!signal.aborted) open().catch(() => setTimeout(reopen, RETRY_MS))
  }

  signal.addEventListener('abort', () => connection?.peer.close())
  await open()
  return {
    // A later connection takes the track from the stream
    replaceVideo: async (track) => connection?.video?.replaceTrack(track),
    stats: async () => {
      const report = await connection?.peer.getStats()
      for (const entry of report?.values() ?? [])
        if (entry.type === 'outbound-rtp' && entry.kind === 'video')
          return {
            width: entry.frameWidth,
            height: entry.frameHeight,
            fps: entry.framesPerSecond,
            bytes: entry.bytesSent,
          }
    },
  }
}
