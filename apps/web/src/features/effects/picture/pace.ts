/** Cheaper ways to draw, in the order in which a slow device takes them. None removes a background, because that would show the room. */
export type Step = 'halfMasks' | 'thirdMasks' | 'coarseSkin' | 'smallOutput'

const MIN_RATE = 24
const WINDOW_MS = 2000
/** The first pictures are slow on every device, and so are single hiccups. */
const SLOW_WINDOWS = 2
/** Below this share of time spent on processing, the camera is what is slow. */
const BUSY = 0.85

export interface Pace {
  readonly taken: ReadonlySet<Step>
  /** Counts a picture that was finished at `now` after `cost` ms. */
  add: (now: number, cost: number) => void
}

/** Takes the next of the steps while the device cannot keep 24 pictures per second. It never goes back, because the usual cause is a warm device, which would soon be too slow again, and everybody would see the changes. */
export function createPace(steps: Step[]): Pace {
  const taken = new Set<Step>()
  let start: number | undefined
  let pictures = 0
  let spent = 0
  let slowWindows = 0

  return {
    taken,
    add(now, cost) {
      start ??= now - cost
      pictures++
      spent += cost
      const elapsed = now - start
      if (elapsed < WINDOW_MS) return
      const isSlow =
        (pictures * 1000) / elapsed < MIN_RATE && spent / elapsed > BUSY
      start = now
      pictures = spent = 0
      slowWindows = isSlow ? slowWindows + 1 : 0
      if (slowWindows < SLOW_WINDOWS) return
      slowWindows = 0
      const next = steps[taken.size]
      if (next) taken.add(next)
    },
  }
}
