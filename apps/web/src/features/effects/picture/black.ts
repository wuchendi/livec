/** Frequent enough for players, which show a picture only when the next one is there. */
const INTERVAL_MS = 100

export interface BlackPicture {
  track: MediaStreamTrack
  stop: () => void
}

/** Never touches a camera. Its clock is in a worker, so it goes on in a background tab. */
export function openBlackPicture({
  width = 640,
  height = 360,
}: MediaTrackSettings): BlackPicture {
  const canvas = Object.assign(document.createElement('canvas'), {
    width,
    height,
  })
  const pen = canvas.getContext('2d')!
  const track = canvas.captureStream().getVideoTracks()[0]!
  const clock = new Worker(new URL('./clock.ts', import.meta.url), {
    type: 'module',
  })
  const draw = () => {
    pen.fillRect(0, 0, width, height)
    clock.postMessage(INTERVAL_MS)
  }
  clock.onmessage = draw
  draw()
  return {
    track,
    stop() {
      clock.terminate()
      track.stop()
    },
  }
}
