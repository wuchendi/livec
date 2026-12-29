import type { Connect, Kind } from './keep-playing'

// iPhone lacks MediaSource and plays HLS itself
const hasMediaSource = () => 'MediaSource' in window

export const supportedKinds = (): Kind[] =>
  hasMediaSource() ? ['flv', 'hls'] : ['hls']

const flv: Connect = async (video, url, fail) => {
  const { default: mpegts } = await import('mpegts.js')
  const player = mpegts.createPlayer(
    { type: 'flv', isLive: true, url: new URL(url, location.href).href },
    { enableStashBuffer: false, liveBufferLatencyChasing: true },
  )
  player.on(mpegts.Events.ERROR, fail)
  player.on(mpegts.Events.LOADING_COMPLETE, fail)
  player.attachMediaElement(video)
  player.load()
  return () => player.destroy()
}

const hls: Connect = async (video, url, fail) => {
  if (!hasMediaSource()) {
    video.addEventListener('error', fail)
    video.src = url
    return () => {
      video.removeEventListener('error', fail)
      video.removeAttribute('src')
      video.load()
    }
  }
  const { default: Hls } = await import('hls.js')
  const player = new Hls()
  player.on(Hls.Events.ERROR, (_, error) => error.fatal && fail())
  player.loadSource(url)
  player.attachMedia(video)
  return () => player.destroy()
}

export const connections: Record<Kind, Connect> = { flv, hls }
