import { http } from '@/shared/lib/http'

export type Source = 'camera' | 'screen'

const RETRY_MS = 2000
const VIDEO_BITRATE = 4_000_000

export function capture(source: Source): Promise<MediaStream> {
  return source === 'screen'
    ? navigator.mediaDevices.getDisplayMedia({ video: true, audio: true })
    : navigator.mediaDevices.getUserMedia({
        video: {
          width: { ideal: 1920 },
          height: { ideal: 1080 },
          frameRate: { ideal: 30 },
        },
        audio: true,
      })
}

/** Opens one WHIP connection. Each one needs a new address, because its credential works once. */
async function connect(
  roomId: string,
  stream: MediaStream,
  onState: (state: RTCPeerConnectionState) => void,
): Promise<RTCPeerConnection> {
  const connection = new RTCPeerConnection()
  try {
    for (const track of stream.getTracks()) {
      const { sender } = connection.addTransceiver(track, {
        direction: 'sendonly',
      })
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
    return connection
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
): Promise<void> {
  let connection: RTCPeerConnection | undefined

  async function open() {
    const opened = (connection = await connect(roomId, stream, (state) => {
      if (signal.aborted) return
      onConnected(state === 'connected')
      if (state === 'failed') {
        opened.close()
        setTimeout(reopen, RETRY_MS)
      }
    }))
    if (signal.aborted) opened.close()
  }

  function reopen() {
    if (!signal.aborted) open().catch(() => setTimeout(reopen, RETRY_MS))
  }

  signal.addEventListener('abort', () => connection?.close())
  await open()
}
