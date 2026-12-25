import { Link } from '@tanstack/react-router'
import { Chat } from '@/features/chat/chat'
import { LivePlayer } from '@/features/player/live-player'
import { ReplayList } from '@/features/replay/replay-list'
import type { Room } from '@/features/rooms/api'
import { isActive, useRoomQuery } from '@/features/rooms/api'
import { StatusBadge } from '@/features/rooms/status-badge'
import { GuestStage } from '@/features/stage/guest-stage'
import { Notice } from '@/shared/components/notice'
import { buttonVariants } from '@/shared/components/ui/button'
import { explain } from '@/shared/lib/explain'
import { cn } from '@/shared/lib/utils'
import { PageHeader } from '@/shell/layout/page-header'

function waitingText({ status, end_reason }: Room) {
  switch (status) {
    case 'ready':
      return '主播正在准备，马上开始'
    case 'interrupted':
      return '主播暂时离开，恢复后会自动继续播放'
    case 'ended':
      return end_reason === 'never_started' ? '还没有开播' : '直播已结束'
    default:
      return '还没有开播'
  }
}

export function WatchRoom({ roomId }: { roomId: string }) {
  const { data, error } = useRoomQuery(roomId)
  if (!data && error) {
    return (
      <>
        <PageHeader title="直播间" />
        <Notice title="打不开这个房间" description={explain(error)}>
          <Link to="/" className={cn(buttonVariants({ variant: 'outline' }))}>
            返回房间列表
          </Link>
        </Notice>
      </>
    )
  }
  const room = data?.room
  const screen = <Screen roomId={roomId} room={room} />
  return (
    <>
      <PageHeader
        title={room?.name ?? '直播间'}
        tools={room && <StatusBadge status={room.status} />}
      />
      <div className="grid gap-4 pt-4 lg:grid-cols-[minmax(0,1fr)_20rem]">
        <div>
          {room?.mode === 'cohost' && isActive(room) ? (
            <GuestStage roomId={roomId}>{screen}</GuestStage>
          ) : (
            screen
          )}
        </div>
        {/* As high as the picture beside it */}
        <div className="relative h-80 lg:h-auto lg:min-h-80">
          <div className="absolute inset-0">{room && <Chat room={room} />}</div>
        </div>
      </div>
      <ReplayList roomId={roomId} />
    </>
  )
}

/** The live picture, or why there is none. Never taller than the window below the header. */
function Screen({ roomId, room }: { roomId: string; room?: Room }) {
  return (
    <div className="relative mx-auto aspect-video max-w-[calc((100dvh-6rem)*16/9)] overflow-hidden rounded-lg bg-stage text-stage-foreground">
      {room?.status === 'live' ? (
        <LivePlayer roomId={roomId} />
      ) : (
        <p
          role="status"
          className="grid size-full place-items-center px-6 text-center text-lg"
        >
          {room ? waitingText(room) : '正在加载…'}
        </p>
      )}
    </div>
  )
}
