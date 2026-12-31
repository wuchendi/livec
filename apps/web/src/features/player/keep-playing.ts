import { watchPictures } from './pictures'

export type Kind = 'whep' | 'flv' | 'hls'

/** The picture of the streamer, or the lines of a lower quality. */
export type Quality = 'original' | number

/** Since the start of a connection. */
export interface Packets {
  received: number
  lost: number
}

export interface Connection {
  /** Puts the picture into the video, which no other connection may use any more. */
  show: (video: HTMLVideoElement) => void
  /** Changes while the picture moves, where the video element does not tell. */
  position?: () => number
  /** Only where lost packets are not sent again. */
  packets?: () => Packets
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
  /** Gives freshly signed addresses, because SRS checks them whenever a player connects. A room may lack a format. For a lower quality it waits until that has a picture. */
  getUrls: (quality: Quality) => Promise<Urls>
  onPlaying: (isPlaying: boolean) => void
  /** Another quality is shown. */
  onQuality: (quality: Quality) => void
  /** The quality that was set cannot be played, so the player gave it up. */
  onFailed: (error?: unknown) => void
}

export interface Player {
  /** Changes exactly while the picture moves, also across connections. */
  position: () => number
  /** Whether the viewer paused, not a missing connection. */
  isPaused: () => boolean
  /** The one that is shown; undefined while there is none. */
  connection: () => Connection | undefined
  quality: () => Quality
  /** Changes to this quality while the current picture goes on. */
  setQuality: (quality: Quality) => void
  stop: () => void
}

/** How long a format may go without a new picture, how long when the time of the video goes on because no data is missing, and how often it may fail before the next one gets its turn. */
const LIMITS: Record<
  Kind,
  { stallMs: number; frozenMs: number; failures: number }
> = {
  whep: { stallMs: 5000, frozenMs: 5000, failures: 1 },
  flv: { stallMs: 10_000, frozenMs: 4000, failures: 2 },
  hls: { stallMs: 10_000, frozenMs: 4000, failures: 2 },
}
/** So much longer than the picture, the time of a frozen video went on. */
const FROZEN_SECONDS = 1
const SEEK_PAUSE_MS = 1000
/** A connection that broke earlier counts as a failure. */
const STEADY_MS = 30_000
const MAX_DELAY_MS = 8000
const BACKGROUND_MS = 5000
const FIRST_PAUSE_MS = 60_000
const MAX_PAUSE_MS = 600_000

/** Keeps a live stream playing until it is stopped: reconnects after errors and stalls, changes to a slower format when one does not work, and returns to a faster one. A lower quality that ends gives way to the original. */
export function keepPlaying(
  video: HTMLVideoElement,
  { kinds, connect, getUrls, onPlaying, onQuality, onFailed }: Options,
): Player {
  /** Those the room has. */
  let formats = kinds
  let kind = kinds[0]!
  let quality: Quality = 'original'
  /** The quality to change to when the picture is there. */
  let wanted: Quality = quality
  /** A lower quality ended, and the original has not played since. */
  let hasLost = false
  let connection: Connection | undefined
  let foreground = new AbortController()
  /** Prepares a connection of the quality `preparing`. */
  let background: AbortController | undefined
  let preparing: Quality | undefined
  let reopening: ReturnType<typeof setTimeout> | undefined
  let returning: ReturnType<typeof setTimeout> | undefined
  /** Of the current format in a row. */
  let failures = 0
  let retries = 0
  let pause = FIRST_PAUSE_MS
  let hasPlayed = false
  let shownAt = Number.POSITIVE_INFINITY
  let progressAt = 0
  /** Of the video at that moment. */
  let progressTime = 0
  let soughtAt = 0
  let lastPosition = 0
  let readVideo = () => 0
  /** Position before this connection, and what the connection told at its start. */
  let base = 0
  let origin = 0

  const isPaused = () => connection !== undefined && video.paused
  const read = () => connection?.position?.() ?? readVideo()
  const position = () => (connection ? base + read() - origin : base)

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
    readVideo = watchPictures(video)
    origin = read()
    shownAt = Date.now()
    noteProgress()
    video.play().catch((error) => {
      // Sound is allowed only after a click on the page; the viewer can turn it on or press play
      if (error.name !== 'NotAllowedError' || video.muted) return
      video.muted = true
      video.play().catch(() => {})
    })
  }

  function noteProgress() {
    progressAt = Date.now()
    progressTime = video.currentTime
  }

  /** A browser that hangs at a broken place in the buffer shows pictures again after it. Nothing to do while they are missing. */
  function seekToNow() {
    if (Date.now() - soughtAt < SEEK_PAUSE_MS) return
    const { buffered, currentTime } = video
    let isBuffered = false
    for (let i = 0; i < buffered.length; i++)
      isBuffered ||=
        buffered.start(i) <= currentTime && currentTime < buffered.end(i)
    if (!isBuffered) return
    soughtAt = Date.now()
    video.currentTime += 0.01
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
      urls = await getUrls(quality)
    } catch {
      // Says nothing about the format
      if (!attempt.signal.aborted) reopen()
      return
    }
    if (attempt.signal.aborted) return
    formats = kinds.filter((format) => urls[format])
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

  function reconnect(isFrozen = false) {
    // The server sends data, so the pause need not grow
    if (isFrozen) retries = -1
    const wasSteady = progressAt - shownAt >= STEADY_MS
    close()
    hasPlayed = false
    onPlaying(false)
    if (quality !== 'original') {
      if (preparing === quality) cancel()
      if (wanted === quality) wanted = 'original'
      quality = 'original'
      hasLost = true
      onQuality(quality)
      void open()
      return
    }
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
    if (preparing === quality) cancel()
    returning = setTimeout(returnToFaster, pause)
    pause = Math.min(pause * 2, MAX_PAUSE_MS)
  }

  function returnToFaster() {
    clearTimeout(returning)
    returning = undefined
    // A change of the quality goes first
    if (preparing === undefined || preparing === quality)
      void prepareNext(quality)
    else returning = setTimeout(returnToFaster, BACKGROUND_MS)
  }

  function cancel() {
    background?.abort()
    background = preparing = undefined
  }

  /** Prepares a faster format or another quality while the current one plays on. */
  async function prepareNext(target: Quality) {
    cancel()
    let attempt = new AbortController()
    background = attempt
    preparing = target
    let error: unknown
    const urls = await getUrls(target).catch((reason) => {
      error = reason
    })
    if (attempt !== background) return
    const offered = urls ? kinds.filter((format) => urls[format]) : []
    let candidates = offered
    if (target === quality) candidates = offered.slice(0, offered.indexOf(kind))
    // The faster ones do not work here
    else if (kind !== formats[0])
      candidates = offered.slice(offered.indexOf(kind))
    for (const format of candidates) {
      if (isPaused()) break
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
      background = undefined
      kind = format
      formats = offered
      failures = retries = 0
      if (target !== quality) {
        quality = target
        onQuality(quality)
      }
      show(opened)
      break
    }
    background = preparing = undefined
    if (target !== quality && !isPaused()) {
      wanted = quality
      onFailed(error)
    }
    planReturn()
  }

  function planReturn() {
    if (kind === formats[0]) {
      clearTimeout(returning)
      returning = undefined
    } else if (returning === undefined) returnLater()
  }

  function onOnline() {
    pause = FIRST_PAUSE_MS
    if (kind !== formats[0]) returnToFaster()
  }

  const watchdog = setInterval(() => {
    // Waiting for the next attempt
    if (foreground.signal.aborted) return
    const now = Date.now()
    const isFrozen = video.currentTime - progressTime > FROZEN_SECONDS
    const limit = LIMITS[kind][isFrozen ? 'frozenMs' : 'stallMs']
    if (isPaused()) {
      noteProgress()
    } else if (position() !== lastPosition) {
      noteProgress()
      if (!hasPlayed) {
        hasPlayed = true
        onPlaying(true)
        if (hasLost) onFailed()
        hasLost = false
      }
    } else if (now - progressAt > limit) {
      reconnect(isFrozen)
    } else if (isFrozen) seekToNow()
    lastPosition = position()
    if (wanted !== quality && preparing !== wanted && connection && !isPaused())
      void prepareNext(wanted)
  }, 250)

  window.addEventListener('online', onOnline)
  void open()
  return {
    position,
    isPaused,
    connection: () => connection,
    quality: () => quality,
    setQuality: (next) => {
      wanted = next
      hasLost = false
      if (preparing === undefined || preparing === next) return
      cancel()
      planReturn()
    },
    stop: () => {
      clearInterval(watchdog)
      window.removeEventListener('online', onOnline)
      clearTimeout(returning)
      cancel()
      close()
    },
  }
}
