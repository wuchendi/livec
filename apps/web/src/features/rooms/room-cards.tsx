import { Link } from '@tanstack/react-router'
import { CalendarClockIcon, LockIcon, RadioIcon } from 'lucide-react'
import { useState } from 'react'
import { LoadError } from '@/shared/components/load-error'
import { Notice } from '@/shared/components/notice'
import { formatTime } from '@/shared/lib/format'
import { AccessIcon } from './access-icon'
import type { Room } from './api'
import { useRoomsQuery } from './api'
import { Online } from './online'
import { StatusBadge } from './status-badge'

/** Rooms to watch, in the order of the service, which puts live ones first. */
export function RoomCards() {
  const { data: rooms, error, refetch } = useRoomsQuery('watch')
  if (!rooms && error)
    return (
      <LoadError title="房间列表加载失败" error={error} onRetry={refetch} />
    )
  if (rooms?.length === 0)
    return (
      <Notice title="还没有房间" description="主播创建房间后会显示在这里" />
    )
  return (
    <ul
      aria-label="房间"
      aria-busy={!rooms}
      className="grid grid-cols-[repeat(auto-fill,minmax(min(16rem,100%),1fr))] gap-4 py-4"
    >
      {rooms?.map((room) => (
        <li key={room.id}>
          <RoomCard room={room} />
        </li>
      ))}
    </ul>
  )
}

function RoomCard({ room }: { room: Room }) {
  const { announcement } = room
  return (
    <Link
      to="/rooms/$roomId"
      params={{ roomId: room.id }}
      className="block h-full overflow-hidden rounded-lg border outline-none hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-ring"
    >
      <Picture room={room} />
      <div className="space-y-2 p-3">
        <h2 className="flex items-center gap-1.5 text-sm font-medium">
          <span className="truncate">{room.name}</span>
          <AccessIcon access={room.access} />
        </h2>
        <div className="flex items-center justify-between gap-2">
          <StatusBadge status={room.status} />
          <Online online={room.online} />
        </div>
        {announcement && (
          <div className="text-sm">
            <p className="flex items-center gap-1.5">
              <CalendarClockIcon
                role="img"
                aria-label="预告"
                className="size-3.5 shrink-0 text-muted-foreground"
              />
              {formatTime(announcement.at_ms)}
            </p>
            <p className="line-clamp-2 wrap-anywhere text-muted-foreground">
              {announcement.text}
            </p>
          </div>
        )}
      </div>
    </Link>
  )
}

function Picture({ room: { cover, access } }: { room: Room }) {
  // The picture of a broadcast may be gone before the list is read again
  const [failed, setFailed] = useState<string>()
  const Icon = access === 'password' ? LockIcon : RadioIcon
  return (
    <div className="grid aspect-video place-items-center bg-muted">
      {cover && cover !== failed ? (
        <img
          src={cover}
          alt=""
          loading="lazy"
          onError={() => setFailed(cover)}
          className="size-full min-h-0 object-cover"
        />
      ) : (
        <Icon aria-hidden className="size-8 text-muted-foreground/50" />
      )}
    </div>
  )
}
