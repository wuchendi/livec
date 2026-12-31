const FAST = 1.2
/** Seconds in the buffer. A jump of mpegts.js leaves 0.5. */
const TOO_MUCH = 0.6
const ENOUGH = 0.5
/** Longer than a shared screen that stands still goes without a picture. */
const WINDOW_MS = 2500

/** Plays a little faster while the buffer is never short, until the live edge is near. */
export function catchUp(video: HTMLVideoElement, signal: AbortSignal) {
  let seen: { at: number; ahead: number }[] = []
  video.addEventListener(
    'timeupdate',
    () => {
      const { buffered, currentTime } = video
      if (buffered.length === 0) return
      const at = performance.now()
      seen.push({ at, ahead: buffered.end(buffered.length - 1) - currentTime })
      // The oldest one covers the start of the window, also after a stall
      const first = seen.findLastIndex((s) => at - s.at >= WINDOW_MS)
      if (first < 0) return
      seen = seen.slice(first)
      const least = Math.min(...seen.map((s) => s.ahead))
      if (least > TOO_MUCH) video.playbackRate = FAST
      else if (least < ENOUGH) video.playbackRate = 1
    },
    { signal },
  )
}
