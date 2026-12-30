import { UsersIcon } from 'lucide-react'
import type { Room } from './api'

/** How many people are in the room. */
export const Online = ({ online }: Pick<Room, 'online'>) => (
  <span
    className="relative flex shrink-0 items-center gap-1 text-sm whitespace-nowrap text-muted-foreground tabular-nums"
    title="房间里的人数，不含主播"
  >
    <UsersIcon className="size-3.5" />
    {online}
    {/* Phones show only the number */}
    <span className="max-sm:sr-only"> 人在线</span>
  </span>
)
