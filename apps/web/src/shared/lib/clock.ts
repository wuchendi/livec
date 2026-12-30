/** Time of the service when the clock of the page was 0. */
let start = Number.NEGATIVE_INFINITY

/** Takes the `Date` of an answer. It is cut to seconds and arrives late, so the largest result is the closest. */
export function noteServiceTime(date: string | null) {
  if (date) start = Math.max(start, Date.parse(date) - performance.now())
}

/** The time of the service, or of this device before the first answer. */
export const serviceNow = () =>
  Number.isFinite(start) ? performance.now() + start : Date.now()
