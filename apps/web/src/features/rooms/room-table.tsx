import type { ReactNode } from 'react'
import { LoadError } from '@/shared/components/load-error'
import { Notice } from '@/shared/components/notice'
import { CollectionTable } from '@/shared/components/shell/collection/collection-table'
import type { ShellColumn } from '@/shared/components/shell/collection/columns'
import { useShellNavigate } from '@/shared/components/shell/router'
import { formatDate, formatTime } from '@/shared/lib/format'
import { AccessIcon } from './access-icon'
import type { Room, Scope } from './api'
import { MODE_LABELS, useRoomsQuery } from './api'
import { StatusBadge } from './status-badge'

const COLUMNS: ShellColumn<Room>[] = [
  {
    key: 'name',
    header: '房间',
    width: 'minmax(6rem,1fr)',
    cell: (room) => (
      <span className="flex items-center gap-1.5">
        <span className="truncate">{room.name}</span>
        <AccessIcon access={room.access} />
      </span>
    ),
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
    key: 'announcement',
    header: '预告',
    width: '9rem',
    cell: (room) =>
      room.announcement ? formatTime(room.announcement.at_ms) : '—',
  },
  {
    key: 'online',
    header: '在线',
    width: '4.5rem',
    cell: (room) => room.online,
  },
]

const ADMIN_COLUMNS: ShellColumn<Room>[] = [
  ...COLUMNS,
  {
    key: 'owner',
    header: '主播',
    width: '7rem',
    cell: (room) => room.owner ?? '—',
  },
  {
    key: 'live',
    header: '最近开播',
    width: '11rem',
    cell: (room) => (room.live_ms === null ? '—' : formatDate(room.live_ms)),
  },
]

interface Props {
  scope: Exclude<Scope, 'watch'>
  /** Path of the area that opens a room, such as `/studio`. */
  base: string
  empty: string
  actions?: (room: Room) => ReactNode
}

/** Lists rooms; the service puts live ones first. */
export function RoomTable({ scope, base, empty, actions }: Props) {
  const { data: rooms, error, refetch } = useRoomsQuery(scope)
  const navigate = useShellNavigate()
  if (!rooms && error) {
    return (
      <LoadError title="房间列表加载失败" error={error} onRetry={refetch} />
    )
  }
  return (
    <CollectionTable
      label="房间"
      columns={scope === 'all' ? ADMIN_COLUMNS : COLUMNS}
      rows={rooms ?? []}
      loading={!rooms}
      getRowId={(room) => room.id}
      onOpen={(room) => navigate(`${base}/${room.id}`)}
      rowActions={actions}
      empty={<Notice title="还没有房间" description={empty} />}
    />
  )
}
