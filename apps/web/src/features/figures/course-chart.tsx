import { useState } from 'react'
import { formatClock } from '@/shared/lib/format'
import type { Points } from './api'

const MINUTE_MS = 60_000

/** A round number for the top of the axis, whose half is a whole number too. */
export function axisTop(peak: number): number {
  const power = 10 ** Math.floor(Math.log10(Math.max(peak, 1)))
  const tops = [2, 4, 10, 20].map((factor) => factor * power)
  return tops.find((top) => top >= peak)!
}

/** Outlines of the minutes with a value, one path for each run without a gap; a minute is 1 wide. */
export function outlines(points: Points): { line: string; area: string }[] {
  const runs: { start: number; values: number[] }[] = []
  points.forEach((value, i) => {
    if (value === null) return
    if (i === 0 || points[i - 1] === null) runs.push({ start: i, values: [] })
    runs.at(-1)!.values.push(value)
  })
  return runs.map(({ start, values }) => {
    const steps = values.map((value, i) => `V${-value}H${start + i + 1}`)
    return {
      line: `M${start} ${-values[0]!}${steps.join('')}`,
      area: `M${start} 0${steps.join('')}V0Z`,
    }
  })
}

interface Props {
  points: Points
  startedMs: number
}

/** People online by minute. The labels are outside of the drawing, which stretches to any width. */
export function CourseChart({ points, startedMs }: Props) {
  const [chosen, setChosen] = useState<number>()
  const [isTableOpen, setIsTableOpen] = useState(false)
  const at = (minute: number) => formatClock(startedMs + minute * MINUTE_MS)
  const peak = Math.max(0, ...points.map((value) => value ?? 0))
  const top = axisTop(peak)
  const isEmpty = points.every((value) => value === null)
  const peakText = isEmpty
    ? '没有数据'
    : `最高 ${peak} 人，${at(points.indexOf(peak))}`
  const valueText = (value: number | null | undefined) =>
    value == null ? '没有数据' : `${value} 人`
  const shapes = outlines(points)
  return (
    <div className="space-y-2 text-xs text-muted-foreground tabular-nums">
      <p className="text-foreground">
        {chosen === undefined
          ? peakText
          : `${at(chosen)}，${valueText(points[chosen])}`}
      </p>
      <div className="flex gap-2">
        <div
          aria-hidden
          className="flex h-36 flex-col justify-between text-right leading-none"
        >
          {[top, top / 2, 0].map((value) => (
            <span key={value}>{value}</span>
          ))}
        </div>
        <div className="min-w-0 flex-1">
          <svg
            role="img"
            aria-label={`每分钟的在线人数，${peakText}`}
            viewBox={`0 ${-top} ${points.length} ${top}`}
            preserveAspectRatio="none"
            className="my-1 h-34 w-full touch-pan-y overflow-visible text-chart-2 *:[vector-effect:non-scaling-stroke]"
            onPointerMove={({ clientX, currentTarget }) => {
              const { left, width } = currentTarget.getBoundingClientRect()
              const minute = ((clientX - left) / width) * points.length
              setChosen(
                Math.min(points.length - 1, Math.max(0, Math.floor(minute))),
              )
            }}
            onPointerLeave={() => setChosen(undefined)}
          >
            {/* Takes the pointer everywhere */}
            <rect
              y={-top}
              width={points.length}
              height={top}
              fill="none"
              pointerEvents="all"
            />
            <path
              d={[0, top / 2, top]
                .map((value) => `M0 ${-value}H${points.length}`)
                .join('')}
              className="stroke-border"
            />
            {shapes.map(({ area }) => (
              <path key={area} d={area} fill="currentColor" opacity={0.15} />
            ))}
            {shapes.map(({ line }) => (
              <path
                key={line}
                d={line}
                fill="none"
                stroke="currentColor"
                strokeWidth={2}
                strokeLinejoin="round"
              />
            ))}
            {chosen !== undefined && (
              <path
                d={`M${chosen + 0.5} 0V${-top}`}
                className="stroke-foreground"
              />
            )}
          </svg>
          <div aria-hidden className="flex justify-between">
            <span>{at(0)}</span>
            <span>{at(points.length)}</span>
          </div>
        </div>
      </div>
      {points.includes(null) && <p>空白的部分没有数据，那时服务没有运行。</p>}
      <details
        onToggle={({ currentTarget }) => setIsTableOpen(currentTarget.open)}
      >
        <summary className="w-fit cursor-pointer">每分钟的数字</summary>
        {isTableOpen && (
          <div className="relative mt-2 max-h-60 overflow-y-auto">
            <table className="w-full max-w-60">
              <caption className="sr-only">每分钟的最高在线人数</caption>
              <thead>
                <tr className="*:text-left *:font-normal">
                  <th>时间</th>
                  <th>最高在线</th>
                </tr>
              </thead>
              <tbody className="text-foreground">
                {points.map((value, minute) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: the index is the minute
                  <tr key={minute}>
                    <td>{at(minute)}</td>
                    <td>{valueText(value)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </details>
    </div>
  )
}
