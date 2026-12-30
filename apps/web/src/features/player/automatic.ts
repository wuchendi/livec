import type { Packets, Quality } from './keep-playing'

/** What the viewer sees at one moment. */
export interface Moment {
  /** Another object for every new connection. */
  connection: object
  quality: Quality
  /** Changes while the picture moves. */
  position: number
  packets?: Packets
}

export interface Automatic {
  /** Gives the quality to play, to be called about twice a second. There is no moment while nobody watches or nothing is connected. */
  update: (
    now: number,
    moment: Moment | undefined,
    offered: number[],
  ) => Quality
  /** The quality of the last update cannot be played, and this one plays instead. */
  failed: (now: number, playing: Quality) => void
}

/** Later than this, the browser slept. */
const LONGEST_STEP_MS = 2000
/** Every connection may stall at its start. */
const START_MS = 5000
/** This much stalled time within the window is too much. */
const STALLED_MS = 1000
const WINDOW_MS = 30_000
/** The part of so many packets that may get lost. */
const PACKETS = 600
const LOSS = 0.05
/** A step up that lasts shorter has failed. */
const SOON_MS = 120_000
const FIRST_PAUSE_MS = 60_000
const MAX_PAUSE_MS = 600_000

const longer = (pause: number) => Math.min(pause * 2, MAX_PAUSE_MS)
const lines = (quality: Quality) =>
  quality === 'original' ? Number.POSITIVE_INFINITY : quality

/** Chooses the quality: one step down when playback stalls or loses packets, one step up after a calm period. */
export function createAutomatic(): Automatic {
  let quality: Quality = 'original'
  let last: Moment | undefined
  let lastAt = 0
  let connectedAt = 0
  /** Not counted before the picture goes on, because the end of a broadcast looks the same at first. */
  let stall = 0
  let stalls: { at: number; ms: number }[] = []
  let counted: Packets | undefined
  /** Watched time without trouble, and how much of it a step up needs. */
  let calm = 0
  let calmPeriod = FIRST_PAUSE_MS
  /** Watched time since the last step up. */
  let sinceUp = Number.POSITIVE_INFINITY
  /** No step down before this time, after one failed. */
  let closedUntil = 0
  let closedPeriod = FIRST_PAUSE_MS

  function change(next: Quality) {
    quality = next
    last = undefined
    stall = calm = 0
    stalls = []
  }

  function losesPackets({ received, lost }: Packets) {
    counted ??= { received, lost }
    const newlyLost = lost - counted.lost
    const all = received - counted.received + newlyLost
    if (all < PACKETS) return false
    counted = { received, lost }
    return newlyLost / all >= LOSS
  }

  function goDown(now: number, offered: number[]) {
    const lower = offered.filter((other) => other < lines(quality))
    if (lower.length === 0 || now < closedUntil) return
    if (sinceUp < SOON_MS) calmPeriod = longer(calmPeriod)
    else if (sinceUp !== Number.POSITIVE_INFINITY) calmPeriod = FIRST_PAUSE_MS
    sinceUp = Number.POSITIVE_INFINITY
    change(Math.max(...lower))
  }

  function goUp(offered: number[]) {
    const higher = offered.filter((other) => other > lines(quality))
    sinceUp = 0
    change(higher.length > 0 ? Math.min(...higher) : 'original')
  }

  return {
    update(now, moment, offered) {
      const passed = now - lastAt
      const before = last
      lastAt = now
      // The last decision may not be visible yet
      last = moment?.quality === quality ? moment : undefined
      if (!last) return quality
      if (last.connection !== before?.connection || passed > LONGEST_STEP_MS) {
        connectedAt = now
        stall = 0
        counted = last.packets
        return quality
      }

      sinceUp += passed
      let hasTrouble = false
      if (last.position === before.position) {
        if (now - connectedAt > START_MS) stall += passed
      } else {
        calm += passed
        if (stall > 0) {
          stalls.push({ at: now, ms: stall })
          stall = 0
          calm = 0
          stalls = stalls.filter(({ at }) => now - at < WINDOW_MS)
          hasTrouble = stalls.reduce((sum, { ms }) => sum + ms, 0) >= STALLED_MS
        }
      }
      if (last.packets && losesPackets(last.packets)) {
        calm = 0
        hasTrouble = true
      }
      if (hasTrouble) goDown(now, offered)
      else if (quality !== 'original' && calm >= calmPeriod) goUp(offered)
      return quality
    },

    failed(now, playing) {
      if (lines(playing) < lines(quality)) {
        calmPeriod = longer(calmPeriod)
      } else {
        closedUntil = now + closedPeriod
        closedPeriod = longer(closedPeriod)
      }
      sinceUp = Number.POSITIVE_INFINITY
      change(playing)
    },
  }
}
