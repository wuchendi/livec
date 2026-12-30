import { expect, it } from 'vitest'
import type { Pace, Step } from './pace'
import { createPace } from './pace'

const STEPS: Step[] = ['halfMasks', 'thirdMasks', 'coarseSkin', 'smallOutput']

/** Plays a camera on a device that needs `cost` ms for each picture and drops those that it misses. */
function play(pace: Pace, seconds: number, cost: number, rate = 30, from = 0) {
  const interval = 1000 / rate
  let now = from
  while (now < from + seconds * 1000) {
    now = Math.max(now, Math.ceil(now / interval) * interval - interval) + cost
    pace.add(now, cost)
    if (cost < interval) now = Math.ceil(now / interval) * interval
  }
  return now
}

it('changes nothing on a fast device', () => {
  const pace = createPace(STEPS)
  play(pace, 60, 30)
  expect(pace.taken.size).toBe(0)
})

it('takes one step after another while the device is slow', () => {
  const pace = createPace(STEPS)
  let now = play(pace, 3.5, 60)
  expect([...pace.taken]).toEqual([])
  now = play(pace, 1.5, 60, 30, now)
  expect([...pace.taken]).toEqual(['halfMasks'])
  now = play(pace, 4, 60, 30, now)
  expect([...pace.taken]).toEqual(['halfMasks', 'thirdMasks'])
  play(pace, 60, 60, 30, now)
  expect([...pace.taken]).toEqual(STEPS)
})

it('stays at a step that is fast enough, and never goes back', () => {
  const pace = createPace(STEPS)
  const now = play(pace, 5, 50)
  play(pace, 120, 10, 30, now)
  expect([...pace.taken]).toEqual(['halfMasks'])
})

it('does not blame the device for a slow camera', () => {
  const pace = createPace(STEPS)
  play(pace, 60, 50, 15)
  expect(pace.taken.size).toBe(0)
})

it('ignores a slow start, a single hiccup and a pause', () => {
  const pace = createPace(STEPS)
  pace.add(3000, 3000)
  let now = play(pace, 10, 10, 30, 3000)
  pace.add((now += 2500), 2500)
  now = play(pace, 10, 10, 30, now)
  play(pace, 10, 10, 30, now + 60_000)
  expect(pace.taken.size).toBe(0)
})

it('takes only the steps that help the chosen effects', () => {
  const pace = createPace(['smallOutput'])
  play(pace, 60, 60)
  expect([...pace.taken]).toEqual(['smallOutput'])
})
