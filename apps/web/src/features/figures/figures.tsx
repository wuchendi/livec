import { ChevronRightIcon } from 'lucide-react'
import { Fragment, useState } from 'react'
import { LoadError } from '@/shared/components/load-error'
import { Button } from '@/shared/components/ui/button'
import { formatDuration, formatSpan, formatTime } from '@/shared/lib/format'
import { cn } from '@/shared/lib/utils'
import type { BroadcastFigures } from './api'
import { useCourseQuery, useFiguresQuery } from './api'
import { CourseChart } from './course-chart'

const SHOWN = 10

/** Past broadcasts of a room; each opens to its course. */
export function Figures({ roomId }: { roomId: string }) {
  const { data: broadcasts, error, refetch } = useFiguresQuery(roomId)
  const [opened, setOpened] = useState<string>()
  const [isAll, setIsAll] = useState(false)
  if (!broadcasts)
    return (
      error && (
        <LoadError title="数据加载失败" error={error} onRetry={refetch} />
      )
    )
  if (broadcasts.length === 0)
    return (
      <p className="text-sm text-muted-foreground">
        每场直播结束后，这里会显示它的在线人数和观看时间。
      </p>
    )
  return (
    <>
      <table className="relative w-full text-xs tabular-nums sm:text-sm">
        <caption className="sr-only">以往的直播</caption>
        <thead className="border-b text-muted-foreground">
          <tr className="*:py-2 *:font-normal">
            <th className="text-left">开始</th>
            <th className="text-right">时长</th>
            <th className="text-right">最高在线</th>
            <th className="text-right">累计观看</th>
          </tr>
        </thead>
        <tbody>
          {broadcasts.slice(0, isAll ? undefined : SHOWN).map((broadcast) => {
            const { id } = broadcast
            const isOpen = id === opened
            return (
              <Fragment key={id}>
                <tr className="border-b *:py-1">
                  <td>
                    <Button
                      variant="ghost"
                      size="sm"
                      aria-expanded={isOpen}
                      className="-ml-1 px-1 text-xs sm:text-sm"
                      onClick={() => setOpened(isOpen ? undefined : id)}
                    >
                      <ChevronRightIcon className={cn(isOpen && 'rotate-90')} />
                      {formatTime(broadcast.started_ms)}
                    </Button>
                  </td>
                  <td className="text-right">
                    {formatDuration(broadcast.duration_ms)}
                  </td>
                  <td className="text-right">{broadcast.peak} 人</td>
                  <td className="text-right">
                    {formatSpan(broadcast.watched_ms)}
                  </td>
                </tr>
                {isOpen && (
                  <tr className="border-b">
                    <td colSpan={4} className="py-3">
                      <Course roomId={roomId} broadcast={broadcast} />
                    </td>
                  </tr>
                )}
              </Fragment>
            )
          })}
        </tbody>
      </table>
      {!isAll && broadcasts.length > SHOWN && (
        <Button variant="ghost" size="sm" onClick={() => setIsAll(true)}>
          显示全部 {broadcasts.length} 场
        </Button>
      )}
      <p className="text-xs text-muted-foreground">
        在线人数不含主播。累计观看是所有人开着直播页面的时间之和，不代表都在播放。
      </p>
    </>
  )
}

function Course({
  roomId,
  broadcast,
}: {
  roomId: string
  broadcast: BroadcastFigures
}) {
  const { data, error, refetch } = useCourseQuery(roomId, broadcast.id)
  if (data)
    return <CourseChart points={data.points} startedMs={broadcast.started_ms} />
  return (
    error && <LoadError title="数据加载失败" error={error} onRetry={refetch} />
  )
}
