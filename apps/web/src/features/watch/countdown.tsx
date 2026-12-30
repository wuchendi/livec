import { useEffect, useState } from 'react'
import type { Announcement } from '@/features/rooms/api'
import { serviceNow } from '@/shared/lib/clock'
import { formatCountdown, formatTime } from '@/shared/lib/format'

interface Props {
  announcement: Announcement
  /** Whether the streamer has started the broadcast, but has no picture yet. */
  isPreparing: boolean
}

/** Counts down to an announced broadcast, by the clock of the service. */
export function Countdown({
  announcement: { at_ms, text },
  isPreparing,
}: Props) {
  const [now, setNow] = useState(serviceNow)
  const left = at_ms - now
  useEffect(() => {
    if (left <= 0) return
    // Just after the next full second
    const timer = setTimeout(() => setNow(serviceNow()), (left % 1000) + 10)
    return () => clearTimeout(timer)
  }, [left])
  return (
    <div className="grid size-full content-center-safe justify-items-center gap-1 overflow-y-auto px-4 text-center sm:gap-2">
      {/* Screen readers hear only when this changes, not the seconds */}
      <p role="status" className="text-sm sm:text-lg">
        {isPreparing
          ? '主播正在准备，马上开始'
          : left > 0
            ? '距离开播还有'
            : '开播时间到了，直播即将开始'}
      </p>
      {left > 0 && (
        <p
          role="timer"
          aria-live="off"
          className="text-3xl font-semibold tabular-nums sm:text-5xl"
        >
          {formatCountdown(left)}
        </p>
      )}
      <time
        dateTime={new Date(at_ms).toISOString()}
        className="text-xs sm:text-sm"
      >
        {formatTime(at_ms)}
      </time>
      {text && (
        <p className="max-w-prose text-xs wrap-anywhere sm:text-base">{text}</p>
      )}
    </div>
  )
}
