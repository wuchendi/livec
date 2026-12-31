import { Link } from '@tanstack/react-router'
import { useState } from 'react'
import { useMeOrGuest } from '@/features/auth/me'
import { SignInLink } from '@/features/auth/sign-in-link'
import { RoomChat } from '@/features/chat/room-chat'
import { ReportPlace } from '@/features/moderation/report-dialog'
import { LivePlayer } from '@/features/player/live-player'
import type { Choice } from '@/features/player/quality-menu'
import { ReplayList } from '@/features/replay/replay-list'
import type { Room } from '@/features/rooms/api'
import { isActive, isRefusal, useRoomQuery } from '@/features/rooms/api'
import { Online } from '@/features/rooms/online'
import { RefusedRoom } from '@/features/rooms/refused-room'
import { StatusBadge } from '@/features/rooms/status-badge'
import { GuestStage } from '@/features/stage/guest-stage'
import { ModeToggle } from '@/shared/components/mode-toggle'
import { Notice } from '@/shared/components/notice'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { buttonVariants } from '@/shared/components/ui/button'
import { explain } from '@/shared/lib/explain'
import { cn } from '@/shared/lib/utils'
import { Countdown } from './countdown'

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
  const me = useMeOrGuest()
  const isGuest = !me
  // Users have them in the navigation
  const guestActions = isGuest && (
    <>
      <ModeToggle />
      <SignInLink>登录</SignInLink>
    </>
  )
  if (!data && error) {
    return (
      <>
        <PageHeader title="直播间" actions={guestActions} />
        {isRefusal(error) ? (
          <RefusedRoom roomId={roomId} refusal={error} />
        ) : (
          <Notice title="打不开这个房间" description={explain(error)}>
            {!isGuest && (
              <Link
                to="/"
                className={cn(buttonVariants({ variant: 'outline' }))}
              >
                返回房间列表
              </Link>
            )}
          </Notice>
        )}
      </>
    )
  }
  const room = data?.room
  const screen = (
    <Screen roomId={roomId} room={room} qualities={data?.qualities ?? []} />
  )
  return (
    <>
      <PageHeader
        title={room?.name ?? '直播间'}
        tools={
          room && (
            <>
              <StatusBadge status={room.status} />
              <Online online={room.online} />
            </>
          )
        }
        actions={
          me && room && room.owner !== me.username ? (
            <ReportPlace path={`/rooms/${roomId}`} place="房间" />
          ) : (
            guestActions
          )
        }
      />
      <div className="grid gap-4 pt-4 lg:grid-cols-[minmax(0,1fr)_20rem]">
        <div>
          {!isGuest && room?.mode === 'cohost' && isActive(room) ? (
            <GuestStage roomId={roomId}>{screen}</GuestStage>
          ) : (
            screen
          )}
        </div>
        {/* As high as the picture beside it */}
        <div className="relative h-80 lg:h-auto lg:min-h-80">
          <div className="absolute inset-0">
            {room && <RoomChat room={room} />}
          </div>
        </div>
      </div>
      {room?.description && (
        <section aria-label="简介" className="pt-4">
          <p className="max-w-prose text-sm wrap-anywhere whitespace-pre-wrap">
            {room.description}
          </p>
        </section>
      )}
      {!isGuest && <ReplayList roomId={roomId} />}
    </>
  )
}

/** The live picture, or why there is none. Never taller than the window below the header. */
function Screen({
  roomId,
  room,
  qualities,
}: {
  roomId: string
  room?: Room
  qualities: number[]
}) {
  // Kept here, because an interruption removes the player
  const [isMuted, setIsMuted] = useState(true)
  const [choice, setChoice] = useState<Choice>('auto')
  return (
    <div className="relative mx-auto aspect-video max-w-[calc((100dvh-6rem)*16/9)] overflow-hidden rounded-lg bg-stage text-stage-foreground">
      {room?.status === 'live' ? (
        <LivePlayer
          key={roomId}
          roomId={roomId}
          isMuted={isMuted}
          onMutedChange={setIsMuted}
          qualities={qualities}
          choice={choice}
          onChoiceChange={setChoice}
        />
      ) : room?.announcement && room.status !== 'interrupted' ? (
        <Countdown
          announcement={room.announcement}
          isPreparing={room.status === 'ready'}
        />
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
