import { UsersIcon } from 'lucide-react'
import type { Room } from './api'

/** How many people are in the room. */
export const Online = ({ online }: Pick<Room, 'online'>) => (
  <span
    className="flex items-center gap-1 text-sm text-muted-foreground tabular-nums"
    title="房间里的人数，不含主播"
  >
    <UsersIcon className="size-3.5" />
    {online} 人在线
  </span>
)
