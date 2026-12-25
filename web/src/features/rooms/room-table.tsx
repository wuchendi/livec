import type { ReactNode } from 'react'
import { useMe } from '@/features/auth/me'
import { Notice } from '@/shared/components/notice'
import { Button } from '@/shared/components/ui/button'
import { explain } from '@/shared/lib/explain'
import { CollectionTable } from '@/shell/collection/collection-table'
import type { ShellColumn } from '@/shell/collection/columns'
import { useShellNavigate } from '@/shell/router'
import type { Room } from './api'
import { useRoomsQuery } from './api'
import { StatusBadge } from './status-badge'

export const MODE_LABELS = { standard: '单人直播', cohost: '连麦直播' }

const COLUMNS: ShellColumn<Room>[] = [
  {
    key: 'name',
    header: '房间',
    width: 'minmax(6rem,1fr)',
    cell: (room) => room.name,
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
]

const OWNER: ShellColumn<Room> = {
  key: 'owner',
  header: '主播',
  width: '7rem',
  cell: (room) => room.owner ?? '—',
}

interface Props {
  /** Path of the area that opens a room, such as `/studio`. */
  base: string
  empty: string
  /** Shows only the rooms that the user manages, with these actions. */
  actions?: (room: Room) => ReactNode
}

/** Lists rooms; the service puts live ones first. */
export function RoomTable({ base, empty, actions }: Props) {
  const { data, error, refetch } = useRoomsQuery()
  const { role } = useMe()
  const rooms = actions ? data?.filter((room) => room.can_manage) : data
  const navigate = useShellNavigate()
  if (!rooms && error) {
    return (
      <Notice title="房间列表加载失败" description={explain(error)}>
        <Button variant="outline" onClick={() => refetch()}>
          重试
        </Button>
      </Notice>
    )
  }
  return (
    <CollectionTable
      label="房间"
      columns={actions && role === 'admin' ? [...COLUMNS, OWNER] : COLUMNS}
      rows={rooms ?? []}
      loading={!rooms}
      getRowId={(room) => room.id}
      onOpen={(room) => navigate(`${base}/${room.id}`)}
      rowActions={actions}
      empty={<Notice title="还没有房间" description={empty} />}
    />
  )
}
