export type Kind = 'whep' | 'flv' | 'hls'

export interface Connection {
  /** Puts the picture into the video, which no other connection may use any more. */
  show: (video: HTMLVideoElement) => void
  /** Changes while the picture moves, where the time of the video does not tell. */
  position?: () => number
}

/** Prepares one connection, which lasts until `signal` aborts. `fail` reports its end. In the background another one is playing meanwhile. */
export type Connect = (
  url: string,
  signal: AbortSignal,
  fail: () => void,
  isBackground?: boolean,
) => Promise<Connection>

type Urls = Record<Kind, string | null>

interface Options {
  /** Formats in order of preference. */
  kinds: Kind[]
  connect: Record<Kind, Connect>
  /** Gives freshly signed addresses, because SRS checks them whenever a player connects. A room may lack a format. */
  getUrls: () => Promise<Urls>
  onPlaying: (isPlaying: boolean) => void
}

export interface Player {
  /** Changes exactly while the picture moves, also across connections. */
  position: () => number
  /** Whether the viewer paused, not a missing connection. */
  isPaused: () => boolean
  stop: () => void
}

/** How long a format may go without a new picture, and how often it may fail before the next one gets its turn. */
const LIMITS: Record<Kind, { stallMs: number; failures: number }> = {
  whep: { stallMs: 5000, failures: 1 },
  flv: { stallMs: 10_000, failures: 2 },
  hls: { stallMs: 10_000, failures: 2 },
}
/** A connection that broke earlier counts as a failure. */
const STEADY_MS = 30_000
const MAX_DELAY_MS = 8000
const BACKGROUND_MS = 5000
const FIRST_PAUSE_MS = 60_000
const MAX_PAUSE_MS = 600_000

/** Keeps a live stream playing until it is stopped: reconnects after errors and stalls, changes to a slower format when one does not work, and returns to a faster one. */
export function keepPlaying(
  video: HTMLVideoElement,
  { kinds, connect, getUrls, onPlaying }: Options,
): Player {
  /** Those the room has. */
  let formats = kinds
  let kind = kinds[0]!
  let connection: Connection | undefined
  let foreground = new AbortController()
  let background = new AbortController()
  let reopening: ReturnType<typeof setTimeout> | undefined
  let returning: ReturnType<typeof setTimeout> | undefined
  /** Of the current format in a row. */
  let failures = 0
  let retries = 0
  let pause = FIRST_PAUSE_MS
  let hasPlayed = false
  let shownAt = Number.POSITIVE_INFINITY
  let progressAt = 0
  let lastPosition = 0
  /** Position before this connection, and what the connection told at its start. */
  let base = 0
  let origin = 0

  const read = () => connection?.position?.() ?? video.currentTime
  const position = () => (connection ? base + read() - origin : base)

  async function load() {
    const urls = await getUrls()
    formats = kinds.filter((format) => urls[format])
    return urls
  }

  function prepare(format: Kind, urls: Urls, attempt: AbortController) {
    const fail = () => {
      if (attempt.signal.aborted) return
      if (attempt === foreground) reconnect()
      else attempt.abort()
    }
    return connect[format](
      urls[format]!,
      attempt.signal,
      fail,
      attempt === background,
    )
  }

  function show(opened: Connection) {
    opened.show(video)
    connection = opened
    origin = read()
    shownAt = progressAt = Date.now()
    video.play().catch((error) => {
      // Sound is allowed only after a click on the page; the viewer can turn it on or press play
      if (error.name !== 'NotAllowedError' || video.muted) return
      video.muted = true
      video.play().catch(() => {})
    })
  }

  function close() {
    base = position()
    connection = undefined
    shownAt = Number.POSITIVE_INFINITY
    clearTimeout(reopening)
    foreground.abort()
  }

  async function open() {
    foreground = new AbortController()
    const attempt = foreground
    progressAt = Date.now()
    let urls: Urls
    try {
      urls = await load()
    } catch {
      // Says nothing about the format
      if (!attempt.signal.aborted) reopen()
      return
    }
    if (attempt.signal.aborted) return
    if (!formats.includes(kind)) kind = formats[0]!
    try {
      const opened = await prepare(kind, urls, attempt)
      if (!attempt.signal.aborted) show(opened)
    } catch {
      if (!attempt.signal.aborted) reconnect()
    }
  }

  function reopen() {
    close()
    retries++
    reopening = setTimeout(open, Math.min(1000 * 2 ** retries, MAX_DELAY_MS))
  }

  function reconnect() {
    const wasSteady = progressAt - shownAt >= STEADY_MS
    close()
    hasPlayed = false
    onPlaying(false)
    if (wasSteady) {
      failures = 0
      retries = -1
      if (kind === formats[0]) pause = FIRST_PAUSE_MS
      return reopen()
    }
    if (++failures < LIMITS[kind].failures) return reopen()
    const failed = kind
    kind = formats[(formats.indexOf(kind) + 1) % formats.length]!
    failures = 0
    returnLater()
    if (failed === 'whep') void open()
    else reopen()
  }

  function returnLater() {
    clearTimeout(returning)
    background.abort()
    returning = setTimeout(returnToFaster, pause)
    pause = Math.min(pause * 2, MAX_PAUSE_MS)
  }

  /** Tries the faster formats while the current one plays on. */
  async function returnToFaster() {
    clearTimeout(returning)
    background.abort()
    let attempt = new AbortController()
    background = attempt
    const isPaused = () => connection && video.paused
    const urls = await load().catch(() => undefined)
    if (attempt !== background || attempt.signal.aborted) return
    const faster =
      urls && !isPaused() ? formats.slice(0, formats.indexOf(kind)) : []
    for (const format of faster) {
      attempt = background = new AbortController()
      const current = attempt
      const timer = setTimeout(() => current.abort(), BACKGROUND_MS)
      const opened = await prepare(format, urls!, attempt).catch(() => {})
      clearTimeout(timer)
      // Stopped, or replaced by a newer attempt
      if (attempt !== background) return attempt.abort()
      if (!opened || attempt.signal.aborted || isPaused()) {
        attempt.abort()
        continue
      }
      close()
      foreground = attempt
      background = new AbortController()
      kind = format
      failures = retries = 0
      show(opened)
      break
    }
    if (kind !== formats[0]) returnLater()
  }

  function onOnline() {
    pause = FIRST_PAUSE_MS
    if (kind !== formats[0]) void returnToFaster()
  }

  const watchdog = setInterval(() => {
    // Waiting for the next attempt
    if (foreground.signal.aborted) return
    const now = Date.now()
    if (connection && video.paused) {
      progressAt = now
    } else if (position() !== lastPosition) {
      progressAt = now
      if (!hasPlayed) {
        hasPlayed = true
        onPlaying(true)
      }
    } else if (now - progressAt > LIMITS[kind].stallMs) {
      reconnect()
    }
    lastPosition = position()
  }, 250)

  window.addEventListener('online', onOnline)
  void open()
  return {
    position,
    isPaused: () => connection !== undefined && video.paused,
    stop: () => {
      clearInterval(watchdog)
      window.removeEventListener('online', onOnline)
      clearTimeout(returning)
      background.abort()
      background = new AbortController()
      close()
    },
  }
}
