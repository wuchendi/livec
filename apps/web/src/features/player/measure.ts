const TICK_MS = 250
/** Ticks come this late when the tab is hidden or the computer slept; nobody watched then. */
const LONGEST_TICK_MS = 2000
const REPORT_MS = 30_000
const LONGEST_WAIT_MS = 60_000

/** What a viewer got since the last report. */
export interface Report {
  playing_ms: number
  stalled_ms: number
  /** Only in the first report after the picture appeared. */
  first_picture_ms?: number
}

/** Watches a live video and reports every 30 s and at the end, until the returned function is called. */
export function measurePlayback(
  video: HTMLVideoElement,
  send: (report: Report) => void,
): () => void {
  const startedAt = performance.now()
  let tickAt = startedAt
  let reportAt = startedAt
  let position = video.currentTime
  let hasPicture = false
  /** Not in the report yet, because the end of a broadcast looks the same at first. */
  let stall = 0
  let report: Report = { playing_ms: 0, stalled_ms: 0 }

  function flush() {
    if (report.playing_ms + report.stalled_ms > 0) send(report)
    report = { playing_ms: 0, stalled_ms: 0 }
    reportAt = performance.now()
  }

  const timer = setInterval(() => {
    const now = performance.now()
    const passed = Math.round(now - tickAt)
    const isMoving = video.currentTime !== position
    tickAt = now
    position = video.currentTime
    if (isMoving && !hasPicture) {
      hasPicture = true
      const waited = Math.round(now - startedAt)
      if (waited <= LONGEST_WAIT_MS) report.first_picture_ms = waited
    }
    if (hasPicture && passed <= LONGEST_TICK_MS) {
      if (isMoving) {
        report.playing_ms += passed
        report.stalled_ms += stall
        stall = 0
      }
      // Reconnecting counts too: the viewer sees nothing new
      else if (!video.paused) stall += passed
    }
    if (now - reportAt < REPORT_MS) return
    report.stalled_ms += stall
    stall = 0
    flush()
  }, TICK_MS)

  return () => {
    clearInterval(timer)
    flush()
  }
}
