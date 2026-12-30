import type { Connect, Kind } from './keep-playing'

const POLL_MS = 250

// iPhone lacks MediaSource and plays HLS itself
const hasMediaSource = () => 'MediaSource' in window

export const supportedKinds = (): Kind[] =>
  hasMediaSource() ? ['whep', 'flv', 'hls'] : ['whep', 'hls']

/** Is ready once the first picture arrived. */
const whep: Connect = async (url, signal, fail) => {
  const peer = new RTCPeerConnection()
  signal.addEventListener('abort', () => peer.close())
  peer.onconnectionstatechange = () =>
    peer.connectionState === 'failed' && fail()
  const stream = new MediaStream()
  peer.ontrack = ({ track }) => stream.addTrack(track)
  for (const kind of ['audio', 'video'])
    peer.addTransceiver(kind, { direction: 'recvonly' })
  await peer.setLocalDescription()
  const answer = await fetch(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/sdp' },
    body: peer.localDescription!.sdp,
    signal,
  })
  if (!answer.ok) throw new Error(`WHEP failed with status ${answer.status}`)
  await peer.setRemoteDescription({ type: 'answer', sdp: await answer.text() })

  // The time of the video element goes on without pictures, so they are counted
  let frames = 0
  let frameAt = 0
  let frameMs = 0
  let packets = { received: 0, lost: 0 }
  await new Promise<void>((resolve, reject) => {
    const timer = setInterval(async () => {
      for (const entry of (await peer.getStats()).values()) {
        if (entry.type !== 'inbound-rtp' || entry.kind !== 'video') continue
        packets = {
          received: entry.packetsReceived ?? 0,
          lost: entry.packetsLost ?? 0,
        }
        const decoded = entry.framesDecoded ?? 0
        if (decoded <= frames) continue
        const now = performance.now()
        frameMs = Math.min((now - frameAt) / (decoded - frames), 1000)
        frames = decoded
        frameAt = now
        resolve()
      }
    }, POLL_MS)
    const stop = () => {
      clearInterval(timer)
      reject(signal.reason)
    }
    if (signal.aborted) stop()
    else signal.addEventListener('abort', stop)
  })
  return {
    show: (video) => {
      video.srcObject = stream
      signal.addEventListener('abort', () => {
        video.srcObject = null
      })
    },
    // Goes on for three pictures, because a shared screen that stands still sends only one per second
    position: () => Math.min(performance.now(), frameAt + 3 * frameMs),
    packets: () => packets,
  }
}

/** Fails unless the address gives data. */
async function probe(url: string, signal: AbortSignal) {
  const response = await fetch(url, { signal })
  if (!response.ok) throw new Error(`FLV failed with status ${response.status}`)
  const reader = response.body!.getReader()
  const { done } = await reader.read()
  void reader.cancel()
  if (done) throw new Error('FLV gave no data')
}

const flv: Connect = async (url, signal, fail, isBackground) => {
  if (isBackground) await probe(url, signal)
  const { default: mpegts } = await import('mpegts.js')
  return {
    show: (video) => {
      const player = mpegts.createPlayer(
        { type: 'flv', isLive: true, url: new URL(url, location.href).href },
        { enableStashBuffer: false, liveBufferLatencyChasing: true },
      )
      player.on(mpegts.Events.ERROR, fail)
      player.on(mpegts.Events.LOADING_COMPLETE, fail)
      player.attachMediaElement(video)
      player.load()
      signal.addEventListener('abort', () => player.destroy())
    },
  }
}

/** A new stream has no playlist in its first seconds. */
async function waitForPlaylist(url: string, signal: AbortSignal) {
  for (;;) {
    const { ok, status } = await fetch(url, { signal })
    if (ok) return
    if (status !== 404) throw new Error(`HLS failed with status ${status}`)
    await new Promise((resolve) => setTimeout(resolve, 500))
  }
}

const hls: Connect = async (url, signal, fail) => {
  await waitForPlaylist(url, signal)
  if (!hasMediaSource()) {
    return {
      show: (video) => {
        video.addEventListener('error', fail, { signal })
        video.src = url
        signal.addEventListener('abort', () => {
          video.removeAttribute('src')
          video.load()
        })
      },
    }
  }
  const { default: Hls } = await import('hls.js')
  return {
    show: (video) => {
      const player = new Hls()
      player.on(Hls.Events.ERROR, (_, error) => error.fatal && fail())
      player.loadSource(url)
      player.attachMedia(video)
      signal.addEventListener('abort', () => player.destroy())
    },
  }
}

export const connections: Record<Kind, Connect> = { whep, flv, hls }
