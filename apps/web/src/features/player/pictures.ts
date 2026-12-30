/** Calls come this late when the computer slept or the browser slowed the page down. */
const LONGEST_STEP_MS = 2000

/** Tells from their number whether pictures arrive. */
export function countPictures() {
  let count = 0
  let arrivedAt = 0
  let intervalMs = 0
  return {
    /** Whether there are new ones. */
    update(total: number) {
      // A new source starts again
      if (total < count) count = 0
      if (total === count) return false
      const now = performance.now()
      intervalMs = Math.min((now - arrivedAt) / (total - count), 1000)
      count = total
      arrivedAt = now
      return true
    },
    /** Waits for the next picture as if one per second came. */
    excuse() {
      arrivedAt = performance.now()
      intervalMs = 1000
    },
    /** Goes on for three pictures, because a shared screen that stands still sends only one per second. */
    movesUntil: () => arrivedAt + 3 * intervalMs,
  }
}

/** Gives the time of the video, but stops with its pictures: without them the time can go on with the sound. Has to be asked all the time. */
export function watchPictures(video: HTMLVideoElement): () => number {
  const pictures = countPictures()
  let position = video.currentTime
  let askedAt = performance.now()
  return () => {
    const now = performance.now()
    const total = video.getVideoPlaybackQuality?.().totalVideoFrames ?? 0
    // Browsers show no pictures in a hidden tab, and need a moment to go on
    if (document.hidden || video.paused || now - askedAt > LONGEST_STEP_MS)
      pictures.excuse()
    askedAt = now
    // Some browsers count nothing, and some broadcasts have only sound
    const isCounted = total > 0 && video.videoWidth > 0
    if (pictures.update(total) || !isCounted || now <= pictures.movesUntil())
      position = video.currentTime
    return position
  }
}
