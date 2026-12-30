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
  /** Sends the current picture and sound of the stream without a new connection. */
  update: () => Promise<void>
  stats: () => Promise<Stats | undefined>
}

interface Connection {
  peer: RTCPeerConnection
  senders: Map<string, RTCRtpSender>
}

/** Opens one WHIP connection. Each one needs a new address, because its credential works once. */
async function connect(
  roomId: string,
  stream: MediaStream,
  onState: (state: RTCPeerConnectionState) => void,
): Promise<Connection> {
  const connection = new RTCPeerConnection()
  const senders = new Map<string, RTCRtpSender>()
  try {
    for (const track of stream.getTracks()) {
      const { sender } = connection.addTransceiver(track, {
        direction: 'sendonly',
      })
      senders.set(track.kind, sender)
      if (track.kind !== 'video') continue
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
    return { peer: connection, senders }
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
        connection = undefined
        setTimeout(reopen, RETRY_MS)
      }
    }))
    if (signal.aborted) return opened.peer.close()
    // The tracks may have changed while this connection opened
    await update()
  }

  async function update() {
    const { senders } = connection ?? {}
    await Promise.all(
      stream
        .getTracks()
        .map((track) => senders?.get(track.kind)?.replaceTrack(track)),
    )
  }

  function reopen() {
    if (!signal.aborted) open().catch(() => setTimeout(reopen, RETRY_MS))
  }

  signal.addEventListener('abort', () => connection?.peer.close())
  await open()
  return {
    update,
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
