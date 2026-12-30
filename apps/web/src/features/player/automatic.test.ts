import { beforeEach, expect, it } from 'vitest'
import type { Automatic, Moment } from './automatic'
import { createAutomatic } from './automatic'
import type { Quality } from './keep-playing'

const MINUTE = 60_000

let automatic: Automatic
let now: number
let position: number
let offered: number[]
let connection: object
let packets: Moment['packets']
/** What the player shows, which follows the decision here at once. */
let quality: Quality
/** Every decision with its time in seconds. */
let changes: [at: number, quality: Quality][]

function step(moment?: Partial<Moment> | 'nobody') {
  now += 500
  const next = automatic.update(
    now,
    moment === 'nobody'
      ? undefined
      : { connection, quality, position, packets, ...moment },
    offered,
  )
  if (next === quality) return
  quality = next
  connection = {}
  changes.push([now / 1000, next])
}
function play(ms: number) {
  for (let i = 0; i < ms; i += 500) {
    position += 0.5
    step()
  }
}
function stall(ms: number) {
  for (let i = 0; i < ms; i += 500) step()
}
/** Plays with 100 packets per half second, some of which get lost. */
function receive(ms: number, lost: number) {
  for (let i = 0; i < ms; i += 500) {
    packets = {
      received: (packets?.received ?? 0) + 100 - lost,
      lost: (packets?.lost ?? 0) + lost,
    }
    play(500)
  }
}
/** Seconds of play until the next decision. */
function waitForChange() {
  const [count, start] = [changes.length, now]
  while (changes.length === count) play(500)
  return Math.round((now - start) / 1000)
}

beforeEach(() => {
  automatic = createAutomatic()
  now = 0
  position = 0
  offered = [720, 480]
  connection = {}
  packets = undefined
  quality = 'original'
  changes = []
  play(10_000)
})

it('stays with the original while it plays', () => {
  play(60 * MINUTE)
  expect(changes).toEqual([])
})

it('goes one step down after the first stall, before a second one', () => {
  stall(1500)
  expect(quality).toBe('original')
  play(500)
  expect(quality).toBe(720)
  play(10_000)
  stall(1500)
  play(500)
  expect(quality).toBe(480)
  play(10_000)
  stall(5000)
  play(500)
  expect(quality).toBe(480)
})

it('adds up short stalls, but only recent ones', () => {
  stall(500)
  play(40_000)
  stall(500)
  play(10_000)
  expect(quality).toBe('original')
  stall(500)
  play(500)
  expect(quality).toBe(720)
})

it('goes down when packets get lost', () => {
  receive(MINUTE, 2)
  expect(changes).toEqual([])
  receive(5000, 10)
  expect(quality).toBe(720)
})

it('stays when nothing lower is offered', () => {
  offered = []
  stall(5000)
  play(MINUTE)
  expect(changes).toEqual([])
})

it('goes one step up only after a calm minute', () => {
  for (let i = 0; i < 2; i++) {
    stall(1500)
    play(10_000)
  }
  expect(quality).toBe(480)
  play(40_000)
  stall(500)
  expect(waitForChange()).toBeGreaterThanOrEqual(60)
  expect(quality).toBe(720)
  expect(waitForChange()).toBeGreaterThanOrEqual(60)
  expect(quality).toBe('original')
})

it('doubles the calm period up to 10 min when a step up fails soon', () => {
  const waits = []
  for (let i = 0; i < 6; i++) {
    play(10_000)
    stall(1500)
    play(500)
    expect(quality).toBe(720)
    waits.push(Math.floor(waitForChange() / 60))
  }
  expect(waits).toEqual([1, 2, 4, 8, 10, 10])
})

it('forgets a failed step up when a later one lasts', () => {
  for (let i = 0; i < 2; i++) {
    play(10_000)
    stall(1500)
    waitForChange()
    waitForChange()
  }
  play(5 * MINUTE)
  stall(1500)
  play(500)
  expect(Math.floor(waitForChange() / 60)).toBe(1)
})

it('ignores an end, a pause and a hidden tab', () => {
  stall(3000)
  for (let i = 0; i < 20; i++) step('nobody')
  play(10_000)
  // The browser slept
  now += MINUTE
  play(10_000)
  expect(changes).toEqual([])
})

it('ignores a change of the connection and its start', () => {
  stall(4000)
  connection = {}
  stall(3000)
  play(MINUTE)
  expect(changes).toEqual([])
})

it('does not count a pause as calm', () => {
  stall(1500)
  play(30_000)
  for (let i = 0; i < 600; i++) step('nobody')
  play(20_000)
  expect(quality).toBe(720)
})

it('decides nothing before its last decision is shown', () => {
  stall(1500)
  play(500)
  for (let i = 0; i < 20; i++) {
    if (i % 4 === 0) position++
    step({ quality: 'original' })
  }
  expect(changes).toHaveLength(1)
})

it('leaves a quality alone that failed, and longer each time', () => {
  const pauses = []
  for (let i = 0; i < 3; i++) {
    const start = now
    while (quality === 'original') {
      stall(1500)
      play(6000)
    }
    pauses.push(Math.floor((now - start) / MINUTE))
    automatic.failed(now, 'original')
    quality = 'original'
  }
  expect(pauses).toEqual([0, 1, 2])
})

it('stays with what plays when a step up is refused', () => {
  stall(1500)
  play(10_000)
  stall(1500)
  waitForChange()
  waitForChange()
  expect(quality).toBe(720)
  automatic.failed(now, 480)
  quality = 480
  expect(Math.floor(waitForChange() / 60)).toBe(2)
})
