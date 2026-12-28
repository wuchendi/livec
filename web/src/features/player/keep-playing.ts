export type Kind = 'flv' | 'hls'

/** Starts one connection. `fail` reports its end; the returned function closes it. */
export type Connect = (
  video: HTMLVideoElement,
  url: string,
  fail: () => void,
) => Promise<() => void>

interface Options {
  /** Formats in order of preference. */
  kinds: Kind[]
  connect: Record<Kind, Connect>
  /** Gives freshly signed addresses, because SRS checks them whenever a player connects. */
  getUrls: () => Promise<Record<Kind, string>>
  onPlaying: (isPlaying: boolean) => void
}

const STALL_MS = 10_000
const FAILURES_BEFORE_SWITCH = 2
const MAX_DELAY_MS = 8000

/** Keeps a live stream playing until the returned function is called: reconnects after errors and stalls, and changes the format when one never shows a picture. */
export function keepPlaying(
  video: HTMLVideoElement,
  { kinds, connect, getUrls, onPlaying }: Options,
): () => void {
  let attempt = 0
  let close: (() => void) | undefined
  let timer: ReturnType<typeof setTimeout> | undefined
  let kind = 0
  let failures = 0
  let position = 0
  let progressAt = 0
  let hasPlayed = false

  async function open() {
    const current = ++attempt
    const fail = () => {
      if (current === attempt) reconnect()
    }
    hasPlayed = false
    position = video.currentTime
    progressAt = Date.now()
    try {
      const format = kinds[kind]!
      const urls = await getUrls()
      if (current !== attempt) return
      const opened = await connect[format](video, urls[format], fail)
      if (current !== attempt) return opened()
      close = opened
      video.play().catch((error) => {
        // Sound is allowed only after a click on the page; the viewer can turn it on or press play
        if (error.name !== 'NotAllowedError' || video.muted) return
        video.muted = true
        video.play().catch(() => {})
      })
    } catch {
      fail()
    }
  }

  function stop() {
    attempt++
    clearTimeout(timer)
    close?.()
    close = undefined
  }

  function reconnect() {
    stop()
    onPlaying(false)
    if (!hasPlayed) failures++
    if (failures && failures % FAILURES_BEFORE_SWITCH === 0)
      kind = (kind + 1) % kinds.length
    timer = setTimeout(open, Math.min(1000 * 2 ** failures, MAX_DELAY_MS))
  }

  const watchdog = setInterval(() => {
    if (!close) return
    if (video.currentTime !== position) {
      position = video.currentTime
      progressAt = Date.now()
      if (!hasPlayed) {
        hasPlayed = true
        failures = 0
        onPlaying(true)
      }
    } else if (video.paused) {
      progressAt = Date.now()
    } else if (Date.now() - progressAt > STALL_MS) {
      reconnect()
    }
  }, 250)

  void open()
  return () => {
    clearInterval(watchdog)
    stop()
  }
}
