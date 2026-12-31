import { Link } from '@tanstack/react-router'
import { ExternalLinkIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { RoomChat } from '@/features/chat/room-chat'
import { Figures } from '@/features/figures/figures'
import type { Room } from '@/features/rooms/api'
import {
  isActive,
  useEndBroadcastMutation,
  useRoomQuery,
  useStartBroadcastMutation,
} from '@/features/rooms/api'
import { Online } from '@/features/rooms/online'
import { StatusBadge } from '@/features/rooms/status-badge'
import { Guests, HostStage } from '@/features/stage/host-stage'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { Notice } from '@/shared/components/notice'
import { PageBody } from '@/shared/components/shell/layout/page-body'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { Button, buttonVariants } from '@/shared/components/ui/button'
import { explain } from '@/shared/lib/explain'
import { cn } from '@/shared/lib/utils'
import { AnnouncementEditor } from './announcement-editor'
import { BrowserPublisher } from './browser-publisher'
import { ObsAddress } from './obs-address'

const HINTS = {
  ready: '已准备好。30 分钟内开始推流，画面到达后自动开播。',
  live: '观众正在看你的直播。',
  interrupted: '推流断开了，30 秒内恢复会继续直播，否则自动结束。',
}

const COHOST_HINTS = {
  ready: '已准备好。30 分钟内上台，合成画面几秒后自动开播。',
  live: '观众正在看你们的直播。',
  interrupted: '直播画面断开了，30 秒内恢复会继续直播，否则自动结束。',
}

export function BroadcastConsole({ roomId }: { roomId: string }) {
  const { data, error } = useRoomQuery(roomId)
  if (!data?.room.can_manage) {
    return (
      <>
        <PageHeader title="主播台" />
        {(data || error) && (
          <Notice
            title="打不开这个房间"
            description={data ? '这是别人的房间' : explain(error)}
          >
            <Link
              to="/studio"
              className={cn(buttonVariants({ variant: 'outline' }))}
            >
              返回我的房间
            </Link>
          </Notice>
        )}
      </>
    )
  }
  const { room } = data
  return (
    <>
      <PageHeader
        title={room.name}
        tools={
          <>
            <StatusBadge status={room.status} />
            <Online online={room.online} />
          </>
        }
        actions={<Actions room={room} />}
      />
      <PageBody className="mx-auto max-w-3xl space-y-4 pt-4">
        {room.status && room.status !== 'ended' && (
          <p role="status" className="text-sm text-muted-foreground">
            {(room.mode === 'cohost' ? COHOST_HINTS : HINTS)[room.status]}
          </p>
        )}
        {room.end_reason === 'forced' && (
          <p role="status" className="text-sm text-destructive">
            上一场直播被管理员停止了。
          </p>
        )}
        {room.mode === 'cohost' ? (
          isActive(room) && (
            <>
              <Section title="台上">
                <HostStage roomId={roomId} />
              </Section>
              <Section title="嘉宾">
                <Guests roomId={roomId} />
              </Section>
            </>
          )
        ) : (
          <>
            {isActive(room) && (
              <Section title="用浏览器推流">
                <BrowserPublisher roomId={roomId} />
              </Section>
            )}
            <Section title="用 OBS 推流">
              {!isActive(room) && (
                <p className="text-sm">
                  每次直播都要先点右上角的“开始直播”，再到 OBS 里开始推流，否则
                  OBS 会提示连接失败。
                </p>
              )}
              <ObsAddress roomId={roomId} />
            </Section>
          </>
        )}
        <Section title="预告">
          <AnnouncementEditor room={room} />
        </Section>
        <div className="h-96">
          <RoomChat room={room} />
        </div>
        <Section title="数据">
          <Figures roomId={roomId} />
        </Section>
      </PageBody>
    </>
  )
}

function Actions({ room }: { room: Room }) {
  const start = useStartBroadcastMutation()
  const end = useEndBroadcastMutation()
  return (
    <>
      <Link
        to="/rooms/$roomId"
        params={{ roomId: room.id }}
        target="_blank"
        className={cn(buttonVariants({ variant: 'ghost', size: 'sm' }))}
      >
        <ExternalLinkIcon className="sm:hidden" />
        <span className="max-sm:sr-only">观众页面</span>
      </Link>
      {isActive(room) ? (
        <ConfirmDialog
          trigger={
            <Button variant="destructive" size="sm" disabled={end.isPending}>
              结束直播
            </Button>
          }
          title="结束直播？"
          description="观众会看到直播已结束。"
          action="结束直播"
          onConfirm={() => end.mutate(room.id)}
        />
      ) : (
        <Button
          size="sm"
          disabled={start.isPending}
          onClick={() => start.mutate(room.id)}
        >
          开始直播
        </Button>
      )}
    </>
  )
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="space-y-3 rounded-lg border p-4">
      <h2 className="text-sm font-medium">{title}</h2>
      {children}
    </section>
  )
}
