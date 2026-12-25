import { Badge } from '@/shared/components/ui/badge'
import type { Room } from './api'

const LABELS = {
  ready: '准备中',
  live: '直播中',
  interrupted: '主播暂时离开',
  ended: '未开播',
}

export function StatusBadge({ status }: Pick<Room, 'status'>) {
  return (
    <Badge
      variant={
        status === 'live'
          ? 'live'
          : status === 'interrupted'
            ? 'outline'
            : 'secondary'
      }
    >
      {status === 'live' && (
        <span className="size-1.5 rounded-full bg-current motion-safe:animate-pulse" />
      )}
      {LABELS[status ?? 'ended']}
    </Badge>
  )
}
