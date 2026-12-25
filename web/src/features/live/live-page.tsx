import { CircleStopIcon } from 'lucide-react'
import type { Room } from '@/features/rooms/api'
import {
  isActive,
  useEndBroadcastMutation,
  useRoomsQuery,
} from '@/features/rooms/api'
import { MODE_LABELS } from '@/features/rooms/room-table'
import { StatusBadge } from '@/features/rooms/status-badge'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { Notice } from '@/shared/components/notice'
import { Button } from '@/shared/components/ui/button'
import { explain } from '@/shared/lib/explain'
import { CollectionTable } from '@/shell/collection/collection-table'
import type { ShellColumn } from '@/shell/collection/columns'
import { IconButton } from '@/shell/layout/icon-button'
import { PageHeader } from '@/shell/layout/page-header'
import { useShellNavigate } from '@/shell/router'

const COLUMNS: ShellColumn<Room>[] = [
  {
    key: 'name',
    header: '房间',
    width: 'minmax(6rem,1fr)',
    cell: (room) => room.name,
  },
  {
    key: 'owner',
    header: '主播',
    width: '7rem',
    cell: (room) => room.owner ?? '—',
  },
  {
    key: 'mode',
    header: '模式',
    width: '7rem',
    cell: (room) => MODE_LABELS[room.mode],
  },
  {
    key: 'status',
    header: '状态',
    width: '6.5rem',
    core: true,
    cell: (room) => <StatusBadge status={room.status} />,
  },
  {
    key: 'live',
    header: '开播时间',
    width: '11rem',
    cell: (room) =>
      room.live_ms === null
        ? '—'
        : new Date(room.live_ms).toLocaleString('zh-CN', { hour12: false }),
  },
]

/** Every active broadcast, for admins. */
export function LivePage() {
  const { data, error, refetch } = useRoomsQuery()
  const navigate = useShellNavigate()
  const end = useEndBroadcastMutation()
  return (
    <>
      <PageHeader title="直播管理" />
      {!data && error ? (
        <Notice title="直播列表加载失败" description={explain(error)}>
          <Button variant="outline" onClick={() => refetch()}>
            重试
          </Button>
        </Notice>
      ) : (
        <CollectionTable
          label="正在进行的直播"
          columns={COLUMNS}
          rows={data?.filter(isActive) ?? []}
          loading={!data}
          getRowId={(room) => room.id}
          onOpen={(room) => navigate(`/rooms/${room.id}`)}
          rowActions={(room) => (
            <ConfirmDialog
              trigger={
                <IconButton label={`停播 ${room.name}`} icon={CircleStopIcon} />
              }
              title={`停止“${room.name}”的直播？`}
              description="推流会立即断开，主播会看到是管理员停止的。主播之后仍然可以重新开播，要阻止的话请封禁账号。"
              action="停播"
              onConfirm={() => end.mutate(room.id)}
            />
          )}
          empty={
            <Notice
              title="现在没有直播"
              description="有人开播时会显示在这里。"
            />
          }
        />
      )}
    </>
  )
}
